//! Single-use stdio MCP. Only a native, standalone executable can run. No
//! shell, inherited environment, network, child processes or writable roots.
use super::{
    Error, Server, Stop,
    protocol::{Session, decode},
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{ChildStdin, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

const INVALID: Error = "Choose a standalone executable on this Mac. Links, scripts, installers and shell commands aren’t supported.";
const CLOSED: Error =
    "The program stopped or couldn’t run under the local sandbox. No unrestricted fallback.";
const TIMED: Error = "The local connector didn’t finish within 30 seconds.";
const LIMIT: u64 = 4 * 1024 * 1024;

pub(super) struct Child {
    stop: Stop,
    input: ChildStdin,
    output: mpsc::Receiver<String>,
    deadline: Instant,
    guard: Option<mpsc::Sender<()>>,
}
fn start(server: &Server) -> Result<std::process::Child, Error> {
    let program = Path::new(&server.address);
    let meta = program.symlink_metadata().map_err(|_| INVALID)?;
    if !meta.is_file()
        || meta.permissions().mode() & 0o6002 != 0
        || meta.permissions().mode() & 0o111 == 0
        || program.canonicalize().map_err(|_| INVALID)? != program
    {
        return Err(INVALID);
    }
    let mut magic = [0u8; 4];
    std::fs::File::open(program)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|_| INVALID)?;
    if !matches!(
        u32::from_be_bytes(magic),
        0xcffaedfe | 0xcafebabe | 0xcafebabf
    ) {
        return Err(INVALID);
    }
    // The program path is a sandbox parameter rather than a source fragment.
    let rules = r#"(version 1)
        (deny default)
        (import "dyld-support.sb")
        (allow process-exec (literal (param "PROGRAM")))
        (allow file-read* (literal (param "PROGRAM")) (subpath "/System/Library") (subpath "/usr/lib") (literal "/dev/null"))
        (allow file-write-data (literal "/dev/null"))
        (allow sysctl-read (sysctl-name "hw.pagesize") (sysctl-name "kern.osrelease"))"#;
    crate::child::command("/usr/bin/sandbox-exec")
        .env_clear()
        .current_dir("/")
        .arg("-D")
        .arg(format!("PROGRAM={}", server.address))
        .arg("-p")
        .arg(rules)
        .arg(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CLOSED)
}
impl Child {
    pub(super) fn launch(server: &Server, stop: &Stop) -> Result<Self, Error> {
        let mut slot = stop.0.process.lock().map_err(|_| CLOSED)?;
        stop.check()?;
        let mut proc = start(server)?;
        let input = proc.stdin.take().expect("piped input");
        let output = proc.stdout.take().expect("piped output");
        *slot = Some(proc);
        drop(slot);
        let (writer, reader) = mpsc::sync_channel(4);
        let (guard, done) = mpsc::channel();
        let limit = Duration::from_secs(30);
        let child = Self {
            stop: stop.clone(),
            input,
            output: reader,
            deadline: Instant::now() + limit,
            guard: Some(guard),
        };
        let watch = stop.clone();
        std::thread::Builder::new()
            .name("connector limit".into())
            .spawn(move || {
                if done.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                    watch.cancel();
                }
            })
            .map_err(|_| CLOSED)?;
        std::thread::Builder::new()
            .name("connector reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(output.take(LIMIT));
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err()
                        || !line.ends_with('\n')
                        || line.len() > 1024 * 1024
                        || writer.send(line).is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| CLOSED)?;
        Ok(child)
    }
}
impl Session for Child {
    fn exchange(
        &mut self,
        _version: Option<&str>,
        id: Option<u32>,
        body: Value,
    ) -> Result<Value, Error> {
        self.stop.check()?;
        writeln!(self.input, "{body}")
            .and_then(|_| self.input.flush())
            .map_err(|_| CLOSED)?;
        let Some(id) = id else {
            return Ok(Value::Null);
        };
        for _ in 0..64 {
            let remaining = self
                .deadline
                .checked_duration_since(Instant::now())
                .ok_or(TIMED)?;
            let line = self
                .output
                .recv_timeout(remaining)
                .map_err(|err| match err {
                    mpsc::RecvTimeoutError::Timeout => TIMED,
                    _ => CLOSED,
                })?;
            if let Some(result) = decode(&line, id)? {
                return Ok(result);
            }
        }
        Err(CLOSED)
    }
}
impl Drop for Child {
    fn drop(&mut self) {
        self.guard.take();
        if let Ok(mut slot) = self.stop.0.process.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
