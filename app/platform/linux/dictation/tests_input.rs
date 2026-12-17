use super::*;
use futures::StreamExt;

fn fixture(code: &str) -> Command {
    let mut command = program("/usr/bin/python3");
    command.args(["-I", "-c", code]);
    command
}

#[test]
fn short_or_silent_captures_never_advance_to_transcription() {
    let mut short = vec![255; HEADER + 6398];
    assert_eq!(pack(&mut short), Err(NO_WORDS));
    let mut silent = vec![0; HEADER + 32_000];
    assert_eq!(pack(&mut silent), Err(NO_WORDS));
    silent[HEADER + 1] = 128;
    silent.push(7);
    pack(&mut silent).unwrap();
    assert_eq!(silent.len(), HEADER + 32_000);
    assert_eq!(&silent[40..44], &32_000u32.to_le_bytes());
}

#[test]
fn stop_accepts_only_the_samples_received_so_far() {
    async_io::block_on(async {
        let recorder =
            fixture("import os, time; os.write(1, b'\\x11\\x01' * 4000); time.sleep(20)");
        let (stop, done) = oneshot::channel();
        let (events, mut incoming) = futures::channel::mpsc::unbounded();
        let wait = async {
            assert!(matches!(incoming.next().await, Some(Event::Listening)));
            stop.send(()).unwrap();
        };
        let (recorded, ()) = futures::join!(
            record(recorder, done, &events, Duration::from_secs(5)),
            wait
        );
        let wav = recorded.unwrap();
        assert_eq!(wav.len(), HEADER + 8000);
        assert_eq!(&wav[40..44], &8000u32.to_le_bytes());
    });
}

#[test]
fn bounds_pcm_and_passes_only_mono_wav_to_local_recognition() {
    async_io::block_on(async {
        let recorder = fixture("import sys; sys.stdout.buffer.write(b'\\x11\\x01' * 900000)");
        let (_finish, done) = oneshot::channel();
        let (events, mut incoming) = futures::channel::mpsc::unbounded();
        let wav = record(recorder, done, &events, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(wav.len(), HEADER + PCM_LIMIT as usize);
        assert!(matches!(incoming.next().await, Some(Event::Listening)));
        let recognizer = fixture(
            r#"
import io, os, sys, wave
assert 'HOME' not in os.environ and 'BROWSER_PROFILE_DIR' not in os.environ
assert 'XDG_RUNTIME_DIR' not in os.environ and os.getcwd() == '/'
with wave.open(io.BytesIO(sys.stdin.buffer.read()), 'rb') as f:
    assert f.getframerate() == 16000 and f.getsampwidth() == 2 and f.getnchannels() == 1
    assert f.getnframes() == 55 * 16000 and f.readframes(1) == b'\x11\x01'
print('  Two apple trees.  ')
"#,
        );
        let text = transcribe(recognizer, wav, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(text, "Two apple trees.");
    });
}

#[test]
fn early_exit_oversize_errors_and_timeout_do_not_offer_an_insert() {
    async_io::block_on(async {
        let (_finish, done) = oneshot::channel();
        let (events, _incoming) = futures::channel::mpsc::unbounded();
        let no_mic = fixture("import sys; sys.exit(1)");
        assert_eq!(
            record(no_mic, done, &events, LIMIT).await.unwrap_err(),
            NO_INPUT
        );
        for code in [
            "print('[BLANK_AUDIO]')",
            "print('x' * 16385)",
            "print('bad\\0result')",
            "import sys; sys.stdout.buffer.write(bytes([255]))",
            "import sys; print('unstable'); sys.exit(2)",
        ] {
            let cmd = fixture(&format!("import sys; sys.stdin.buffer.read(); {code}"));
            assert!(
                transcribe(cmd, Audio::new(vec![0; 1024]), Duration::from_secs(5))
                    .await
                    .is_err()
            );
        }
        let stuck = fixture("import time; time.sleep(20)");
        let result = transcribe(
            stuck,
            Audio::new(vec![0; 100000]),
            Duration::from_millis(100),
        )
        .await;
        assert!(matches!(result, Err(problem) if problem.contains("timed out")));
    });
}
