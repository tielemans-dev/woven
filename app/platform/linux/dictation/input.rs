use super::{Event, LIMIT};
use async_io::Timer;
use async_process::{Child, Command};
use futures::channel::{mpsc::UnboundedSender, oneshot};
use futures::{AsyncReadExt, AsyncWriteExt, FutureExt, select_biased};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use zeroize::Zeroizing;

const RECORDER: &str = "/usr/bin/pw-record";
const RECOGNIZER: &str = "/usr/bin/whisper-cli";
const SAMPLE_RATE: u32 = 16_000;
const BYTE_RATE: u32 = SAMPLE_RATE * 2;
const PCM_LIMIT: u64 = BYTE_RATE as u64 * LIMIT.as_secs();
const HEADER: usize = 44;
const TEXT_LIMIT: u64 = 16_384;
const NO_INPUT: &str = "Check your microphone and PipeWire permissions, then try again.";
const NO_WORDS: &str = "No speech detected. Your draft is unchanged.";
const FAILED: &str = "Local recognition failed. Check whisper.cpp and the English model.";

pub(super) struct Tools {
    runtime: PathBuf,
    model: PathBuf,
}

impl Tools {
    pub fn installed() -> Result<Self, &'static str> {
        if !Path::new(RECORDER).is_file() || !Path::new(RECOGNIZER).is_file() {
            return Err(
                "Local dictation needs pw-record and whisper-cli in /usr/bin. No audio was recorded.",
            );
        }
        let model = [
            "/usr/share/whisper.cpp/models/ggml-base.en.bin",
            "/usr/share/whisper.cpp/ggml-base.en.bin",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .ok_or(
            "Install ggml-base.en.bin in /usr/share/whisper.cpp/models. No audio was recorded.",
        )?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute() && dir.join("pipewire-0").exists())
            .ok_or(NO_INPUT)?;
        Ok(Self { runtime, model })
    }

    pub async fn run(
        self,
        finish: oneshot::Receiver<()>,
        events: &UnboundedSender<Event>,
    ) -> Result<String, &'static str> {
        let mut recorder = program(RECORDER);
        recorder
            .env("XDG_RUNTIME_DIR", self.runtime)
            .env("PIPEWIRE_REMOTE", "pipewire-0")
            .args(["--raw", "--channels=1", "--rate=16000", "--format=s16", "-"]);
        let wav = record(recorder, finish, events, LIMIT).await?;
        events
            .unbounded_send(Event::Transcribing)
            .map_err(|_| FAILED)?;
        let mut recognizer = program(RECOGNIZER);
        recognizer
            .env("OMP_NUM_THREADS", "2")
            .args(["-nt", "-np", "-ng", "-t", "2", "-l", "en", "-m"])
            .arg(self.model)
            .args(["-f", "-"]);
        transcribe(recognizer, wav, Duration::from_secs(60)).await
    }
}

fn program(file: &str) -> Command {
    let mut command = crate::child::command(file);
    command.env_clear().current_dir("/");
    let parent = std::process::id();
    // SAFETY: Only async-signal-safe syscalls run between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ECANCELED));
            }
            Ok(())
        });
    }
    Command::from(command)
}

fn spawn(mut command: Command, stdin: Stdio) -> io::Result<Child> {
    command
        .kill_on_drop(true)
        .stdin(stdin)
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
}

type Audio = Zeroizing<Vec<u8>>;

async fn record(
    recorder: Command,
    finish: oneshot::Receiver<()>,
    events: &UnboundedSender<Event>,
    duration: Duration,
) -> Result<Audio, &'static str> {
    let mut child = spawn(recorder, Stdio::null()).map_err(|_| NO_INPUT)?;
    let mut output = child.stdout.take().ok_or(NO_INPUT)?.take(PCM_LIMIT);
    let mut wav = Zeroizing::new(Vec::with_capacity(HEADER + PCM_LIMIT as usize));
    wav.resize(HEADER, 0);
    let collect = async {
        let mut block = Zeroizing::new([0u8; 8192]);
        while wav.len() < HEADER + PCM_LIMIT as usize {
            let count = output.read(&mut block[..]).await.map_err(|_| NO_INPUT)?;
            if count == 0 {
                return Err(NO_INPUT);
            }
            if wav.len() == HEADER {
                events
                    .unbounded_send(Event::Listening)
                    .map_err(|_| NO_INPUT)?;
            }
            wav.extend_from_slice(&block[..count]);
        }
        Ok(())
    };
    select_biased! {
        result = finish.fuse() => result.map_err(|_| NO_INPUT)?,
        _ = Timer::after(duration).fuse() => (),
        result = collect.fuse() => result?,
    }
    drop(child);
    pack(&mut wav)?;
    Ok(wav)
}

fn pack(wav: &mut Vec<u8>) -> Result<(), &'static str> {
    wav.truncate(wav.len() & !1);
    let bytes = (wav.len() - HEADER) as u32;
    if bytes < BYTE_RATE / 5
        || !wav[HEADER..]
            .chunks_exact(2)
            .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 96)
    {
        return Err(NO_WORDS);
    }
    let h = &mut wav[..HEADER];
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..24].copy_from_slice(&[16, 0, 0, 0, 1, 0, 1, 0]);
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&BYTE_RATE.to_le_bytes());
    h[32..40].copy_from_slice(&[2, 0, 16, 0, b'd', b'a', b't', b'a']);
    h[40..44].copy_from_slice(&bytes.to_le_bytes());
    Ok(())
}

async fn transcribe(
    recognizer: Command,
    wav: Audio,
    duration: Duration,
) -> Result<String, &'static str> {
    let mut child = spawn(recognizer, Stdio::piped()).map_err(|_| FAILED)?;
    let mut input = child.stdin.take().ok_or(FAILED)?;
    let mut output = child.stdout.take().ok_or(FAILED)?.take(TEXT_LIMIT + 1);
    let send = async move {
        input.write_all(&wav).await.map_err(|_| FAILED)?;
        drop(input);
        Ok(())
    };
    let receive = async move {
        let mut bytes = Zeroizing::new(Vec::new());
        let len = output.read_to_end(&mut bytes).await.map_err(|_| FAILED)?;
        if len as u64 > TEXT_LIMIT || !child.status().await.is_ok_and(|s| s.success()) {
            return Err(FAILED);
        }
        let words = std::str::from_utf8(&bytes).map_err(|_| FAILED)?.trim();
        if words.is_empty() || words == "[BLANK_AUDIO]" {
            return Err(NO_WORDS);
        }
        if words.chars().any(|c| c.is_control() && !c.is_whitespace()) {
            return Err(FAILED);
        }
        Ok(words.to_owned())
    };
    select_biased! {
        _ = Timer::after(duration).fuse() => Err("Local recognition timed out. Your draft is unchanged."),
        result = futures::future::try_join(send, receive).fuse() => result.map(|(_, text)| text),
    }
}

#[cfg(test)]
#[path = "tests_input.rs"]
mod tests;
