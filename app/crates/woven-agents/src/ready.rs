use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::child::command;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;

use super::runner::Cli;
use super::wall::{self, Runs};

mod trust;
pub use trust::{Candidate, Trust};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Ready {
    #[default]
    Unknown,
    NotFound,
    NeedsUpdate,
    SignedOut,
    SignedIn,
}

impl Ready {
    fn id(self) -> &'static str {
        match self {
            Ready::Unknown => "unknown",
            Ready::NotFound => "not-found",
            Ready::NeedsUpdate => "needs-update",
            Ready::SignedOut => "signed-out",
            Ready::SignedIn => "signed-in",
        }
    }

    fn from_id(id: &str) -> Ready {
        match id {
            "not-found" => Ready::NotFound,
            "needs-update" => Ready::NeedsUpdate,
            "signed-out" => Ready::SignedOut,
            "signed-in" => Ready::SignedIn,
            _ => Ready::Unknown,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub ready: Ready,
    pub program: Option<PathBuf>,
    pub path: Option<String>,
    pub models: Option<Models>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Models {
    pub listed: Vec<(String, String)>,
    pub default: Option<String>,
    pub default_id: Option<String>,
    pub more: Vec<(String, String)>,
}

impl Found {
    pub fn saved(&self) -> Value {
        serde_json::json!({
            "ready": self.ready.id(),
            "program": self.program.as_ref().map(|program| program.to_string_lossy()),
            "path": self.path,
            "listed": self.models.as_ref().map(|models| serde_json::json!({
                "models": models.listed.iter().map(|(id, name)| [id, name]).collect::<Vec<_>>(),
                "default": models.default,
                "default_id": models.default_id,
                "more": models.more.iter().map(|(id, name)| [id, name]).collect::<Vec<_>>(),
            })),
        })
    }

    pub fn from_saved(saved: &Value) -> Found {
        Found {
            ready: Ready::from_id(
                saved
                    .get("ready")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
            program: saved
                .get("program")
                .and_then(Value::as_str)
                .map(PathBuf::from),
            path: saved.get("path").and_then(Value::as_str).map(String::from),
            models: Models::from_saved(saved),
        }
    }
}

impl Models {
    fn from_saved(saved: &Value) -> Option<Models> {
        let pairs = |list: &Value| -> Vec<(String, String)> {
            (list.as_array().into_iter().flatten())
                .filter_map(|model| {
                    let id = model.get(0)?.as_str()?;
                    let name = model.get(1)?.as_str()?;
                    Some((id.to_string(), name.to_string()))
                })
                .collect()
        };
        if let Some(listed) = saved.get("listed").filter(|listed| listed.is_object()) {
            return Some(Models {
                listed: pairs(listed.get("models").unwrap_or(&Value::Null)),
                default: (listed.get("default").and_then(Value::as_str)).map(String::from),
                default_id: (listed.get("default_id").and_then(Value::as_str)).map(String::from),
                more: pairs(listed.get("more").unwrap_or(&Value::Null)),
            });
        }
        let listed = pairs(saved.get("models")?);
        (!listed.is_empty()).then_some(Models {
            listed,
            ..Models::default()
        })
    }
}

pub fn look(cli: Cli) -> Found {
    look_with_consent(cli, None)
}

pub fn look_with_consent(cli: Cli, trust: Option<&Trust>) -> Found {
    let (found, path) = locate(cli);
    let Some(program) = found else {
        return Found {
            ready: Ready::NotFound,
            path,
            ..Found::default()
        };
    };
    probe(
        cli,
        program,
        path,
        wall::runs(cli, wall::available()),
        trust,
    )
}

fn probe(
    cli: Cli,
    program: PathBuf,
    path: Option<String>,
    runs: Runs,
    trust: Option<&Trust>,
) -> Found {
    let mut found = Found {
        program: Some(program.clone()),
        path,
        ..Found::default()
    };
    let allowed = || match runs {
        Runs::Not => false,
        Runs::Boxed => cli == Cli::Claude,
        Runs::Unboxed => trust.is_some_and(|trust| trust.allows(cli, &program)),
    };
    if !allowed() {
        return found;
    }
    let path = found.path.as_deref();
    let (ready, models) = match cli {
        Cli::Claude => {
            let ready = match runs {
                Runs::Boxed => in_box(&program, |wall, folder| {
                    check_status(
                        &program,
                        path,
                        super::sign_in::box_file(cli).as_deref(),
                        std::env::vars_os(),
                        Some((wall, folder)),
                    )
                    .map_err(|_| "status unavailable")
                }),
                Runs::Unboxed => check_status(&program, path, None, std::env::vars_os(), None)
                    .map_err(|_| "status unavailable"),
                Runs::Not => unreachable!(),
            }
            .unwrap_or(Ready::Unknown);
            let models = if ready != Ready::SignedIn || !allowed() {
                None
            } else {
                match runs {
                    Runs::Boxed => in_box(&program, |wall, folder| {
                        claude_models(&program, path, Some((wall, folder)))
                    })
                    .ok(),
                    Runs::Unboxed => claude_models(&program, path, None).ok(),
                    Runs::Not => None,
                }
            };
            (ready, models)
        }
        Cli::Agy => agy_look(&program, path),
    };
    if allowed() {
        found.ready = ready;
        found.models = models;
        log!("browser: task agent {} is {ready:?}", cli.id());
    }
    found
}

#[cfg(not(windows))]
fn locate(cli: Cli) -> (Option<PathBuf>, Option<String>) {
    #[cfg(not(feature = "prod"))]
    if ["BROWSER_DRIVE", "BROWSER_CHECK", "HEADLESS_STAGE_DISPLAY"]
        .iter()
        .any(|key| std::env::var_os(key).is_some())
    {
        let path = std::env::var("PATH").unwrap_or_default();
        return (find(cli.program(), &path), Some(path));
    }
    let path = login_path().clone();
    let search = path
        .clone()
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    let installed = || installed_at(cli, &super::clients::home());
    (find(cli.program(), &search).or_else(installed), path)
}

#[cfg(not(windows))]
fn installed_at(cli: Cli, home: &Path) -> Option<PathBuf> {
    let program = (cli.installs()).then(|| home.join(".local/bin").join(cli.program()))?;
    is_executable(&program).then_some(program)
}

#[cfg(windows)]
fn locate(cli: Cli) -> (Option<PathBuf>, Option<String>) {
    match super::clients::windows_find(cli.program()) {
        Some((program, path)) => (Some(program), Some(path)),
        None => (None, None),
    }
}

const LIST_WAIT: Duration = Duration::from_secs(10);

const CLAUDE_ASK: [&str; 13] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--tools",
    "",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--disable-slash-commands",
    "--no-session-persistence",
];

fn in_box<T>(
    program: &Path,
    run: impl FnOnce(&wall::Wall, &Path) -> Result<T, &'static str>,
) -> Result<T, &'static str> {
    static ASKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let at = ASKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("ilo-models-{}-{at}", std::process::id()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&folder)
        .map_err(|_| "its folder wasn't made")?;
    let result = wall::without_tools(Cli::Claude, program, &folder)
        .map_err(|_| "its box was refused")
        .and_then(|wall| run(&wall, &folder));
    _ = std::fs::remove_dir_all(&folder);
    result
}

fn claude_models(
    program: &Path,
    path: Option<&str>,
    boxed: Option<(&super::wall::Wall, &Path)>,
) -> Result<Models, &'static str> {
    let wall = boxed.map(|(wall, _)| wall);
    let mut command = match boxed {
        Some((wall, folder)) => {
            let mut command = wall.command(program);
            command.current_dir(folder);
            command
        }
        None => command(program),
    };
    if let Some(wall) = wall {
        if let Some(tmp) = wall.tmp() {
            command.env(super::runner::CLAUDE_TMP, tmp);
        }
        if let Some(port) = wall.port() {
            let proxy = format!("http://127.0.0.1:{port}");
            command.envs(super::runner::PROXY.map(|name| (name, proxy.as_str())));
        }
        command.envs(super::runner::CLAUDE_WALLED.map(|name| (name, "1")));
        command.envs(super::wall::claude_sets());
    }
    command
        .args(CLAUDE_ASK)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let (mut child, rising) = match wall {
        Some(wall) => wall
            .start(&mut command)
            .map_err(|_| "it didn't start in its box")?,
        None => (command.spawn().map_err(|_| "it didn't start")?, None),
    };
    if let Some(rising) = rising {
        let id = child.id();
        let inside = |()| wall.map_or(Ok(()), |wall| wall.control(id));
        if rising.risen().and_then(inside).is_err() {
            _ = child.kill();
            _ = child.wait();
            return Err("it ended before its box held it");
        }
    }
    let mut stdin = child.stdin.take().expect("piped");
    let lines = lines_of(child.stdout.take().expect("piped"));
    let ask = serde_json::json!({
        "type": "control_request",
        "request_id": "models",
        "request": { "subtype": "initialize" },
    });
    let asked = writeln!(stdin, "{ask}").is_ok();
    drop(stdin);
    let deadline = Instant::now() + LIST_WAIT;
    let models = match asked {
        false => Err("it ended before it was asked"),
        true => loop {
            let line = match lines.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => break Err("it didn't answer in time"),
                Err(RecvTimeoutError::Disconnected) => break Err("it ended without answering"),
            };
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message
                .pointer("/response/request_id")
                .and_then(Value::as_str)
                == Some("models")
            {
                break claude_listed(&message).ok_or("its answer has no models");
            }
        },
    };
    _ = child.kill();
    _ = child.wait();
    models
}

pub fn claude_listed(answer: &Value) -> Option<Models> {
    fn id(model: &Value) -> Option<&str> {
        model.get("value").and_then(Value::as_str)
    }
    fn resolved(model: &Value) -> Option<&str> {
        model.get("resolvedModel").and_then(Value::as_str)
    }
    fn name(model: &Value) -> Option<String> {
        (resolved(model).and_then(claude_version_name))
            .or_else(|| model.get("displayName")?.as_str().map(String::from))
            .or_else(|| id(model).map(String::from))
    }
    let models = answer.pointer("/response/response/models")?.as_array()?;
    let (defaults, listed): (Vec<&Value>, Vec<&Value>) = models
        .iter()
        .partition(|model| id(model) == Some("default"));
    let default = (defaults.first().and_then(|model| resolved(model)))
        .and_then(|model| listed.iter().find(|each| resolved(each) == Some(model)));
    let default_id = default.and_then(|model| id(model)).map(String::from);
    let default = default.and_then(|model| name(model));
    let listed = (listed.into_iter())
        .filter_map(|model| Some((id(model)?.to_string(), name(model)?)))
        .collect();
    Some(Models {
        listed,
        default,
        default_id,
        more: Vec::new(),
    })
}

pub fn claude_version_name(resolved: &str) -> Option<String> {
    let mut parts = resolved.strip_prefix("claude-")?.split('-');
    let family = parts
        .next()
        .filter(|family| !family.is_empty() && family.chars().all(|c| c.is_ascii_lowercase()))?;
    let mut version: Vec<&str> = parts.collect();
    if version.last().is_some_and(|last| last.len() == 8) {
        version.pop();
    }
    let numbers =
        |part: &&str| (1..=2).contains(&part.len()) && part.chars().all(|c| c.is_ascii_digit());
    if version.is_empty() || !version.iter().all(numbers) {
        return None;
    }
    let mut name = family.to_string();
    name[..1].make_ascii_uppercase();
    Some(format!("{name} {}", version.join(".")))
}

fn lines_of(output: impl std::io::Read + Send + 'static) -> mpsc::Receiver<String> {
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    lines
}

fn agy_look(program: &Path, path: Option<&str>) -> (Ready, Option<Models>) {
    let mut models = command(program);
    models.arg("models");
    if let Some(path) = path {
        models.env("PATH", path);
    }
    let child = models
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            log!("browser: agy couldn't run: {error}");
            return (Ready::NotFound, None);
        }
    };
    let lines = lines_of(child.stdout.take().expect("piped"));
    let deadline = Instant::now() + LIST_WAIT;
    let mut said = String::new();
    let ended = loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => said.push_str(&format!("{line}\n")),
            Err(RecvTimeoutError::Disconnected) => break true,
            Err(RecvTimeoutError::Timeout) => break false,
        }
    };
    if !ended {
        _ = child.kill();
    }
    let status = child.wait();
    match status {
        Ok(status) if ended && status.success() => {
            let models = agy_listed(&said);
            (
                Ready::SignedIn,
                (!models.listed.is_empty()).then_some(models),
            )
        }
        _ => (Ready::SignedOut, None),
    }
}

const AGY_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub fn agy_listed(said: &str) -> Models {
    let mut models = Models::default();
    for line in said.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        let (id, name) = (id.trim(), name.trim());
        let effort = AGY_EFFORTS
            .iter()
            .find_map(|effort| id.strip_suffix(&format!("-{effort}")));
        let (Some(id), Some((name, _))) = (effort, name.rsplit_once(" (")) else {
            continue;
        };
        let listed = match id.starts_with("gemini-") {
            true => &mut models.listed,
            false => &mut models.more,
        };
        if !listed.iter().any(|(each, _)| each == id) {
            listed.push((id.to_string(), name.to_string()));
        }
    }
    let default = (models.listed.iter()).find(|(id, _)| id == AGY_DEFAULT);
    models.default_id = default.map(|(id, _)| id.clone());
    models.default = default.map(|(_, name)| name.clone());
    models
}

const AGY_DEFAULT: &str = "gemini-4-neon";

#[cfg(test)]
pub fn claude_status(
    program: &Path,
    path: Option<&str>,
    kept: Option<&Path>,
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> std::io::Result<Ready> {
    check_status(program, path, kept, inherited, None)
}

fn check_status(
    program: &Path,
    path: Option<&str>,
    kept: Option<&Path>,
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    boxed: Option<(&wall::Wall, &Path)>,
) -> std::io::Result<Ready> {
    let mut command = match boxed {
        Some((wall, folder)) => {
            let mut command = wall.command(program);
            command.current_dir(folder);
            command
        }
        None => command(program),
    };
    command.args(["auth", "status", "--json"]);
    if kept.is_some() || boxed.is_some() {
        command
            .env_clear()
            .envs(boxed_env(Cli::Claude, inherited))
            .envs(wall::claude_sets());
    }
    if let Some(path) = path {
        command.env("PATH", path);
    }
    if let Some((wall, _)) = boxed {
        if let Some(tmp) = wall.tmp() {
            command.env(super::runner::CLAUDE_TMP, tmp);
        }
        if let Some(port) = wall.port() {
            let proxy = format!("http://127.0.0.1:{port}");
            command.envs(super::runner::PROXY.map(|name| (name, proxy.as_str())));
        }
        command.envs(super::runner::CLAUDE_WALLED.map(|name| (name, "1")));
    }
    command
        .stdin(if boxed.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = if let Some((wall, _)) = boxed {
        let (mut child, rising) = wall.start(&mut command)?;
        if let Some(rising) = rising
            && rising
                .risen()
                .and_then(|()| wall.control(child.id()))
                .is_err()
        {
            _ = child.kill();
            _ = child.wait();
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        child
    } else {
        command.spawn()?
    };
    drop(child.stdin.take());
    let out = child.stdout.take().expect("piped");
    let (send, received) = mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        let _ = send.send(out.take(64 * 1024).read_to_end(&mut bytes).map(|_| bytes));
    });
    let answer = received.recv_timeout(LIST_WAIT);
    _ = child.kill();
    _ = child.wait();
    let bytes = answer.map_err(|_| std::io::ErrorKind::TimedOut)??;
    let status = serde_json::from_slice::<Value>(&bytes).ok();
    Ok(
        match status
            .as_ref()
            .and_then(|value| value.get("loggedIn")?.as_bool())
        {
            Some(true) => claude_signed_in_here(kept),
            Some(false) => Ready::SignedOut,
            None => Ready::Unknown,
        },
    )
}

pub fn boxed_env(
    cli: Cli,
    inherited: impl IntoIterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let kept = super::runner::kept(cli);
    (inherited.into_iter())
        .filter(|(name, _)| kept.iter().any(|kept| name == kept))
        .collect()
}

pub fn claude_signed_in_here(kept: Option<&Path>) -> Ready {
    let there = |file: &Path| std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file());
    match kept {
        Some(file) if !there(file) => Ready::SignedOut,
        _ => Ready::SignedIn,
    }
}

pub fn claude_signed_in(said: &str) -> bool {
    let status: Value = serde_json::from_str(said.trim()).unwrap_or_default();
    status
        .get("loggedIn")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn find(program: &str, path: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(program))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

#[cfg(not(windows))]
fn login_path() -> &'static Option<String> {
    static PATH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let output = command(shell)
            .args(["-l", "-c", r#"printf "%s" "$PATH""#])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!path.is_empty()).then_some(path)
    })
}
