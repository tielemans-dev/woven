use super::picture::Picture;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::time::Instant;

use futures::channel::mpsc::UnboundedSender;
use serde_json::{Value, json};

use super::kept::Keep;
use super::wall::{Wall, WallRefused, leftovers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cli {
    Claude,
    Agy,
}

impl Cli {
    pub const ALL: [Cli; 2] = [Cli::Claude, Cli::Agy];

    pub fn id(self) -> &'static str {
        match self {
            Cli::Claude => "claude",
            Cli::Agy => "agy",
        }
    }

    pub fn from_id(id: &str) -> Option<Cli> {
        Cli::ALL.into_iter().find(|cli| cli.id() == id)
    }

    pub fn caps(self) -> &'static super::provider::Caps {
        super::provider::caps(self.id()).expect("every CLI is a provider")
    }

    pub fn efforts(self) -> &'static [&'static str] {
        self.caps().efforts
    }

    pub fn name(self) -> &'static str {
        match self {
            Cli::Claude => "Claude",
            Cli::Agy => "Antigravity",
        }
    }

    pub fn account_name(self) -> &'static str {
        self.caps().provider
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Cli::Claude => "icons/terminal.svg",
            Cli::Agy => "icons/sparkles.svg",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Cli::Claude => "claude",
            Cli::Agy => "agy",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Server {
    pub command: String,
    pub args: Vec<String>,
    pub token: String,
}

pub const SERVER: &str = env!("PRODUCT_NAME");

#[derive(Clone, Debug)]
pub struct Launch {
    pub cli: Cli,
    pub program: PathBuf,
    pub path: Option<String>,
    pub dir: PathBuf,
    pub config: PathBuf,
    pub server: Server,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub instructions: String,
    pub tools: Vec<String>,
    pub wall: Option<Arc<Wall>>,
    pub pictures: Vec<super::picture::Picture>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Said(String),
    Writing(String),
    Calling,
    Thought { text: String, took: Duration },
    Ended(Option<Failure>),
    Gone(String),
    Walled(Result<(), WallRefused>),
    Refused(String),
    Kept(Vec<super::model::Item>),
    UsageChanged,
    Swept(Result<leftovers::Swept, leftovers::SweepFailed>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Limit(Option<u64>),
    SignedOut,
    NotInstalled,
    NeedsUpdate,
    Other(String),
}

pub struct Event {
    pub agent: String,
    pub run: u32,
    pub out: Out,
}

pub enum Running {
    Program(Process),
    Loop(super::turns::run::Looped),
}

impl Running {
    pub fn say(&mut self, text: &str) -> std::io::Result<()> {
        match self {
            Running::Program(process) => process.say(text),
            Running::Loop(looped) => looped.say(text),
        }
    }

    pub fn say_with(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<()> {
        match self {
            Running::Program(process) => process.say_with(text, pictures),
            Running::Loop(looped) => looped.say_with(text, pictures),
        }
    }

    pub fn steer(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<bool> {
        match self {
            Running::Program(process) => process.steer(text, pictures),
            Running::Loop(looped) => looped.steer(text, pictures),
        }
    }

    pub fn interrupt(&mut self) {
        match self {
            Running::Program(process) => process.interrupt(),
            Running::Loop(looped) => looped.interrupt(),
        }
    }

    pub fn run(&self) -> u32 {
        match self {
            Running::Program(process) => process.run(),
            Running::Loop(looped) => looped.run(),
        }
    }

    pub fn effort(&self) -> Option<&str> {
        match self {
            Running::Program(process) => process.effort(),
            Running::Loop(looped) => looped.effort(),
        }
    }
}

pub struct Process {
    cli: Cli,
    child: Arc<Mutex<Option<Child>>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    id: u32,
    rising: Arc<AtomicBool>,
    walled: Option<Arc<Wall>>,
    group: bool,
    answer: Option<(String, UnboundedSender<Event>)>,
    effort: Option<String>,
}

impl Process {
    pub fn start(
        launch: &Launch,
        agent: &str,
        first: &str,
        events: UnboundedSender<Event>,
    ) -> std::io::Result<Process> {
        Self::start_kept(launch, &Keep::Nothing, agent, first, events)
    }

    pub fn start_kept(
        launch: &Launch,
        keep: &Keep,
        agent: &str,
        first: &str,
        events: UnboundedSender<Event>,
    ) -> std::io::Result<Process> {
        std::fs::create_dir_all(&launch.dir)?;
        if let Some(folder) = launch.config.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut command = match &launch.wall {
            Some(wall) => wall.command(&launch.program),
            None => crate::child::command(&launch.program),
        };
        match launch.cli {
            Cli::Claude => {
                super::clients::write_private(
                    &launch.config,
                    claude_config(&launch.server).as_bytes(),
                )?;
                super::clients::write_private(
                    &instructions_file(launch),
                    launch.instructions.as_bytes(),
                )?;
                command.args(super::kept::claude_args(claude_args(launch), keep));
            }
            Cli::Agy => {
                command.args(agy_args(launch));
            }
        }
        command
            .current_dir(&launch.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        environment(&mut command, launch);
        let (mut child, rising) = match &launch.wall {
            Some(wall) => wall.start(&mut command)?,
            None => (spawn(&mut command)?, None),
        };
        let walled = rising.is_some();
        let group = walled && !rising.as_ref().is_some_and(|rising| rising.reaped());
        let wall = launch.wall.clone().filter(|_| walled);
        let still_rising = Arc::new(AtomicBool::new(walled));
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let stdout = child.stdout.take().expect("piped");
        let stderr = child.stderr.take().expect("piped");
        let id = child.id();
        let child = Arc::new(Mutex::new(Some(child)));
        let process = Process {
            cli: launch.cli,
            child: child.clone(),
            id,
            stdin: stdin.clone(),
            rising: still_rising.clone(),
            walled: wall.clone(),
            group,
            answer: walled.then(|| (agent.to_string(), events.clone())),
            effort: launch.effort.clone(),
        };
        let said = Arc::new(Mutex::new(String::new()));
        let err = std::thread::Builder::new()
            .name("task-stderr".into())
            .spawn({
                let said = said.clone();
                move || keep_tail(stderr, &said)
            })?;
        let agent = agent.to_string();
        let mut turn = Turn::of(launch);
        let agy_first = (launch.cli == Cli::Agy).then(|| (stdin.clone(), agy_first(launch, first)));
        let agy_child = child.clone();
        std::thread::Builder::new()
            .name("task-output".into())
            .spawn(move || {
                if let Some(rising) = rising {
                    let risen = rising.risen();
                    let inside = |()| wall.as_ref().map_or(Ok(()), |wall| wall.control(id));
                    let out = Out::Walled(risen.and_then(inside));
                    still_rising.store(false, Ordering::Release);
                    let agent = agent.clone();
                    let event = Event {
                        agent,
                        run: id,
                        out,
                    };
                    if events.unbounded_send(event).is_err() {
                        return;
                    }
                }
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    let outs = match &agy_first {
                        Some((input, first)) => {
                            let (outs, verified) = agy_read(&message, &mut turn);
                            if verified && let Err(error) = write_line(input, first) {
                                log!("browser: agy wasn't given its task: {error}");
                                end(&agy_child, false, id);
                            }
                            outs
                        }
                        None => claude_read(&message, &mut turn),
                    };
                    if outs.iter().any(|out| matches!(out, Out::Refused(_))) {
                        end(&child, group, id);
                    }
                    for out in outs {
                        if events
                            .unbounded_send(Event {
                                agent: agent.clone(),
                                run: id,
                                out,
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                _ = err.join();
                let said = std::mem::take(&mut *said.lock().unwrap());
                _ = events.unbounded_send(Event {
                    agent,
                    run: id,
                    out: Out::Gone(said),
                });
            })?;
        let mut process = process;
        let began = match launch.cli {
            Cli::Claude => process.say_with(first, &launch.pictures),
            Cli::Agy => Ok(()),
        };
        if !walled {
            began?;
        }
        Ok(process)
    }

    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }

    pub fn say(&mut self, text: &str) -> std::io::Result<()> {
        self.say_with(text, &[])
    }

    pub fn say_with(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<()> {
        match self.cli {
            Cli::Agy => write_line(&self.stdin, &agy_said(text)),
            Cli::Claude => {
                let content = super::picture::claude_content(text, pictures);
                let message = json!({
                    "type": "user",
                    "message": { "role": "user", "content": content },
                });
                write_line(&self.stdin, &message)
            }
        }
    }

    pub fn steer(&mut self, text: &str, pictures: &[Picture]) -> std::io::Result<bool> {
        match self.cli {
            Cli::Agy => self.say_with(text, pictures).map(|_| true),
            Cli::Claude => {
                self.interrupt();
                self.say_with(text, pictures).map(|_| true)
            }
        }
    }

    pub fn run(&self) -> u32 {
        self.id
    }

    pub fn walled(&self) -> bool {
        self.answer.is_some()
    }

    pub fn place(&self) -> Option<String> {
        self.walled.as_deref().and_then(Wall::place_name)
    }

    pub fn interrupt(&mut self) {
        if self.rising.load(Ordering::Acquire) {
            if let Some(child) = self.child.lock().unwrap().as_mut() {
                _ = child.kill();
            }
            return;
        }
        if self.cli == Cli::Agy {
            end(&self.child, false, self.id);
            return;
        }
        let sent = write_line(
            &self.stdin,
            &json!({
                "type": "control_request",
                "request_id": format!("stop-{}", self.id),
                "request": { "subtype": "interrupt" },
            }),
        );
        if let Err(error) = sent {
            log!("browser: task couldn't be interrupted: {error}");
        }
    }
}

#[cfg(all(any(test, feature = "test-support"), unix, not(target_os = "macos")))]
impl Process {
    pub fn ends_group(&self) -> bool {
        self.group
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stdin.lock().unwrap().take();
        let child = self.child.lock().unwrap().take();
        if let Some(mut child) = child {
            let walled = self.walled.take();
            if walled.is_some() && self.group {
                leftovers::System::end_group(&leftovers::Os, self.id);
            }
            _ = child.kill();
            let (run, answer) = (self.id, self.answer.take());
            _ = std::thread::Builder::new()
                .name("task-reap".into())
                .spawn(move || {
                    _ = child.wait();
                    reaped(walled.as_deref(), run, answer);
                });
        }
    }
}

fn spawn(command: &mut std::process::Command) -> std::io::Result<Child> {
    #[cfg(any(test, feature = "test-support"))]
    for _ in 0..100 {
        match command.spawn() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            spawned => return spawned,
        }
    }
    command.spawn()
}

fn end(child: &Mutex<Option<Child>>, walled: bool, id: u32) {
    let mut child = child.lock().unwrap();
    let Some(child) = child.as_mut() else {
        return;
    };
    if walled {
        leftovers::System::end_group(&leftovers::Os, id);
    }
    _ = child.kill();
}

fn reaped(walled: Option<&Wall>, run: u32, answer: Option<(String, UnboundedSender<Event>)>) {
    let Some(swept) = walled.and_then(Wall::sweep_after) else {
        return;
    };
    if let Some((agent, events)) = answer {
        let out = Out::Swept(swept);
        _ = events.unbounded_send(Event { agent, run, out });
    }
}

pub fn write_line(stdin: &Mutex<Option<ChildStdin>>, message: &Value) -> std::io::Result<()> {
    let mut stdin = stdin.lock().unwrap();
    let Some(stdin) = stdin.as_mut() else {
        return Err(std::io::Error::other("the task has ended"));
    };
    let mut line = message.to_string();
    line.push('\n');
    stdin.write_all(line.as_bytes())?;
    stdin.flush()
}

fn keep_tail(mut from: impl Read, said: &Mutex<String>) {
    const KEEP: usize = 2000;
    let mut buffer = [0u8; 4096];
    while let Ok(read) = from.read(&mut buffer) {
        if read == 0 {
            break;
        }
        let mut said = said.lock().unwrap();
        said.push_str(&String::from_utf8_lossy(&buffer[..read]));
        if said.len() > KEEP {
            let mut cut = said.len() - KEEP;
            while !said.is_char_boundary(cut) {
                cut += 1;
            }
            said.drain(..cut);
        }
    }
}

fn environment(command: &mut std::process::Command, launch: &Launch) {
    if launch.wall.is_some() {
        for name in PROXY_CLEARED {
            command.env_remove(name);
        }
    }
    command.envs(sets(launch));
}

pub fn sets(launch: &Launch) -> Vec<(&'static str, OsString)> {
    let mut sets: Vec<(&'static str, OsString)> = Vec::new();
    if let Some(path) = &launch.path {
        sets.push((PATH, path.into()));
    }
    if let (Cli::Claude, Some(wall)) = (launch.cli, &launch.wall) {
        sets.extend(CLAUDE_WALLED.map(|name| (name, "1".into())));
        sets.extend(
            (super::wall::claude_sets().into_iter()).map(|(name, home)| (name, home.into())),
        );
        if let Some(tmp) = wall.tmp() {
            sets.push((CLAUDE_TMP, tmp.into()));
        }
    }
    if let Some(port) = (launch.wall.as_ref()).and_then(|wall| wall.port()) {
        let proxy = format!("http://127.0.0.1:{port}");
        sets.extend(PROXY.map(|name| (name, proxy.as_str().into())));
    }
    sets
}

const PATH: &str = "PATH";
pub const CLAUDE_WALLED: [&str; 5] = [
    "CLAUDE_CODE_SKIP_PROMPT_HISTORY",
    "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
    "CLAUDE_CODE_DISABLE_FILE_CHECKPOINTING",
    "DISABLE_UPDATES",
    "DISABLE_TELEMETRY",
];
pub const CLAUDE_TMP: &str = "CLAUDE_CODE_TMPDIR";
pub const CLAUDE_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";
pub const PROXY: [&str; 3] = ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"];
const PROXY_CLEARED: [&str; 5] = [
    "NO_PROXY",
    "no_proxy",
    "https_proxy",
    "http_proxy",
    "all_proxy",
];

pub fn kept(cli: Cli) -> Vec<&'static str> {
    match cli {
        Cli::Claude => [
            &[PATH, CLAUDE_TMP, CLAUDE_CONFIG_DIR][..],
            &CLAUDE_WALLED[..],
            &PROXY[..],
        ]
        .concat(),
        Cli::Agy => [&[PATH][..], &PROXY[..]].concat(),
    }
}

pub fn instructions_file(launch: &Launch) -> PathBuf {
    launch.config.with_extension("md")
}

pub fn claude_config(server: &Server) -> String {
    let mut env = serde_json::Map::new();
    env.insert(super::bridge::TOKEN.into(), json!(server.token));
    json!({
        "mcpServers": {
            SERVER: {
                "type": "stdio",
                "command": server.command,
                "args": server.args,
                "env": env,
            }
        }
    })
    .to_string()
}

pub fn claude_args(launch: &Launch) -> Vec<String> {
    let allowed: Vec<String> = Turn::of(launch).tools;
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
    ]
    .map(String::from)
    .into();
    args.extend(["--strict-mcp-config".into(), "--mcp-config".into()]);
    args.push(launch.config.to_string_lossy().into_owned());
    args.extend(
        [
            "--setting-sources",
            "",
            "--permission-mode",
            "dontAsk",
            "--permission-prompts",
            "none",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--allowedTools",
        ]
        .map(String::from),
    );
    args.push(allowed.join(","));
    if let Some(model) = launch.model.as_ref().filter(|model| !model.is_empty()) {
        args.extend(["--model".into(), model.clone()]);
    }
    if let Some(effort) = (launch.effort.as_deref()).filter(|e| Cli::Claude.efforts().contains(e)) {
        args.extend(["--effort".into(), effort.to_string()]);
    }
    args.extend([
        "--append-system-prompt-file".into(),
        instructions_file(launch).to_string_lossy().into_owned(),
    ]);
    if launch.wall.is_some() {
        args.extend(["--settings".into(), WALLED_SETTINGS.into()]);
    }
    args
}

const WALLED_SETTINGS: &str = r#"{"sandbox":{"enabled":false}}"#;

#[derive(Default)]
pub struct Turn {
    tools: Vec<String>,
    refused: bool,
    limit: Option<Option<u64>>,
    heard: Option<Instant>,
    writing: String,
}

impl Turn {
    pub fn of(launch: &Launch) -> Turn {
        let tools = (launch.tools.iter())
            .map(|tool| format!("mcp__{SERVER}__{tool}"))
            .collect();
        Turn {
            tools,
            ..Default::default()
        }
    }

    fn refuses_init(&self, message: &Value) -> Option<String> {
        let listed = |name| message.get(name).and_then(Value::as_array);
        let (Some(tools), Some(servers)) = (listed("tools"), listed("mcp_servers")) else {
            return Some("its init line lists no tools or servers".into());
        };
        let server = |each: &Value| each.get("name").and_then(Value::as_str) == Some(SERVER);
        if servers.len() != 1 || !servers.iter().all(server) {
            let count = servers.len();
            return Some(format!(
                "it started with {count} servers, not the browser's alone"
            ));
        }
        if tools.is_empty() {
            return Some("it started with no tools".into());
        }
        let ours = |name: &str| self.tools.iter().any(|tool| tool == name);
        match tools.iter().find(|tool| !tool.as_str().is_some_and(ours)) {
            Some(tool) => Some(format!("it started with the tool {tool}")),
            None => None,
        }
    }

    fn refuses_call(&self, block: &Value) -> Option<String> {
        let name = block
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let ours = self.tools.iter().any(|tool| tool == name);
        (!ours).then(|| format!("it called the tool {name:?}"))
    }

    fn refuse(&mut self, why: String) -> Vec<Out> {
        self.refused = true;
        vec![Out::Refused(why)]
    }
}

pub fn claude_read(message: &Value, turn: &mut Turn) -> Vec<Out> {
    if turn.refused {
        return Vec::new();
    }
    let kind = message
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let init = message.get("subtype").and_then(Value::as_str) == Some("init");
    if kind == "system" && init {
        return match turn.refuses_init(message) {
            Some(why) => turn.refuse(why),
            None => Vec::new(),
        };
    }
    if kind == "stream_event" {
        return claude_piece(message.get("event").unwrap_or(&Value::Null), turn);
    }
    let now = Instant::now();
    let took = turn
        .heard
        .replace(now)
        .map_or(Duration::ZERO, |heard| now - heard);
    match kind {
        "assistant" => {
            let content = message
                .pointer("/message/content")
                .and_then(Value::as_array);
            let call =
                |block: &&Value| block.get("type").and_then(Value::as_str) == Some("tool_use");
            let refused = (content.into_iter().flatten())
                .filter(call)
                .find_map(|block| turn.refuses_call(block));
            if let Some(why) = refused {
                return turn.refuse(why);
            }
            (content.into_iter().flatten())
                .filter_map(|block| {
                    let text = |name| block.get(name).and_then(Value::as_str).map(str::trim);
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => text("text")
                            .filter(|text| !text.is_empty())
                            .map(|text| Out::Said(text.into())),
                        Some("thinking") => {
                            (text("thinking").filter(|text| !text.is_empty())).map(|text| {
                                Out::Thought {
                                    text: text.into(),
                                    took,
                                }
                            })
                        }
                        Some("tool_use") => Some(Out::Calling),
                        _ => None,
                    }
                })
                .collect()
        }
        "rate_limit_event" => {
            let info = message.get("rate_limit_info").unwrap_or(&Value::Null);
            if info.get("status").and_then(Value::as_str) == Some("rejected") {
                turn.limit = Some(info.get("resetsAt").and_then(Value::as_u64));
            }
            Vec::new()
        }
        "result" => {
            let limit = turn.limit.take();
            let error = message
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let text = message
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let failure = match (limit, error) {
                (Some(resets), _) => Some(Failure::Limit(resets)),
                (None, false) => None,
                (None, true) => Some(claude_failure(text, message)),
            };
            vec![Out::Ended(failure)]
        }
        _ => Vec::new(),
    }
}

fn claude_piece(event: &Value, turn: &mut Turn) -> Vec<Out> {
    match event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "message_start" => {
            turn.writing.clear();
            vec![Out::Writing(String::new())]
        }
        "content_block_start" => match event.pointer("/content_block/type").and_then(Value::as_str)
        {
            Some("tool_use") => {
                let block = event.get("content_block").unwrap_or(&Value::Null);
                match turn.refuses_call(block) {
                    Some(why) => turn.refuse(why),
                    None => vec![Out::Calling],
                }
            }
            Some("text") => {
                turn.writing.clear();
                Vec::new()
            }
            _ => Vec::new(),
        },
        "content_block_delta"
            if event.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") =>
        {
            let piece = event
                .pointer("/delta/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            turn.writing.push_str(piece);
            match turn.writing.trim().is_empty() {
                true => Vec::new(),
                false => vec![Out::Writing(turn.writing.trim().to_string())],
            }
        }
        _ => Vec::new(),
    }
}

fn claude_failure(text: &str, message: &Value) -> Failure {
    let lower = text.to_lowercase();
    if lower.contains("/login")
        || lower.contains("not logged in")
        || lower.contains("invalid api key")
    {
        return Failure::SignedOut;
    }
    if lower.contains("limit") {
        let resets = text
            .rsplit_once('|')
            .and_then(|(_, at)| at.trim().parse().ok());
        return Failure::Limit(resets);
    }
    let subtype = message
        .get("subtype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Failure::Other(match (text.is_empty(), subtype) {
        (true, "error_max_turns") => "Claude hit its turn limit.".into(),
        (true, "error_max_budget_usd") => "Claude hit its budget.".into(),
        _ => plain_failure("Claude", text),
    })
}

pub fn plain_failure(name: &str, text: &str) -> String {
    let text = text.trim();
    let code =
        !text.contains(char::is_whitespace) || text.contains('{') || text.starts_with("API Error");
    match code {
        true => format!("{name} ran into an error."),
        false => text.to_string(),
    }
}

pub fn agy_args(launch: &Launch) -> Vec<String> {
    let mut args: Vec<String> = [
        "--print=",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--disable-slash-commands",
    ]
    .map(String::from)
    .into();
    if let Some(model) = launch.model.as_ref().filter(|model| !model.is_empty()) {
        args.extend(["--model".into(), model.clone()]);
    }
    if let Some(effort) = (launch.effort.as_deref()).filter(|e| Cli::Agy.efforts().contains(e)) {
        args.extend(["--effort".into(), effort.to_string()]);
    }
    args
}

pub fn agy_said(text: &str) -> Value {
    json!({
        "event": "user",
        "message": { "role": "user", "content": [{ "type": "text", "text": text }] },
    })
}

pub fn agy_first(launch: &Launch, first: &str) -> Value {
    agy_said(&format!("{}\n\n{first}", launch.instructions))
}

pub fn agy_read(message: &Value, turn: &mut Turn) -> (Vec<Out>, bool) {
    if turn.refused {
        return (Vec::new(), false);
    }
    let field = |name: &str| message.get(name).unwrap_or(&Value::Null);
    match message.get("event").and_then(Value::as_str) {
        Some("init") => match turn.refuses_agy_init(field("init")) {
            Some(why) => (turn.refuse(why), false),
            None => (Vec::new(), true),
        },
        Some("step_update") => (agy_step(field("step_update"), turn), false),
        Some("result") => (vec![Out::Ended(agy_failure(field("result")))], false),
        _ => (Vec::new(), false),
    }
}

impl Turn {
    fn refuses_agy_init(&self, init: &Value) -> Option<String> {
        let Some(tools) = init.get("tools").and_then(Value::as_array) else {
            return Some("its init line lists no tools".into());
        };
        if tools.is_empty() {
            return Some("it started with no tools".into());
        }
        let ours = |name: &str| self.tools.iter().any(|tool| tool == name);
        (tools.iter())
            .find(|tool| !tool.as_str().is_some_and(ours))
            .map(|tool| format!("it started with the tool {tool}"))
    }
}

fn agy_step(step: &Value, turn: &mut Turn) -> Vec<Out> {
    let text = |name: &str| step.get(name).and_then(Value::as_str);
    let done = text("state") == Some("DONE");
    match text("step_type") {
        Some("tool") => {
            let name = text("tool_name").unwrap_or_default();
            match turn.tools.iter().any(|tool| tool == name) {
                false => turn.refuse(format!("it called the tool {name:?}")),
                true if done => Vec::new(),
                true => vec![Out::Calling],
            }
        }
        Some("agent_response") => {
            turn.writing
                .push_str(text("text_delta").unwrap_or_default());
            let written = turn.writing.trim().to_string();
            if done {
                turn.writing.clear();
            }
            match (written.is_empty(), done) {
                (true, _) => Vec::new(),
                (false, true) => vec![Out::Said(written)],
                (false, false) => vec![Out::Writing(written)],
            }
        }
        _ => Vec::new(),
    }
}

fn agy_failure(result: &Value) -> Option<Failure> {
    if result.get("status").and_then(Value::as_str) == Some("SUCCESS") {
        return None;
    }
    let text = (result.get("error").and_then(Value::as_str)).unwrap_or_default();
    let lower = text.to_lowercase();
    Some(match () {
        _ if lower.contains("authentication") || lower.contains("sign in") => Failure::SignedOut,
        _ if lower.contains("quota") || lower.contains("rate limit") => Failure::Limit(None),
        _ => Failure::Other(plain_failure("Antigravity", text)),
    })
}

#[cfg(test)]
pub mod tests;
