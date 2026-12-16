use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;
use std::time::Instant;

use futures::channel::mpsc::UnboundedSender;
use serde_json::{Value, json};

use super::tools::Kind;
use super::{Call, Event, ToolResult, tools};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

#[cfg(windows)]
use super::pipe;

#[cfg(unix)]
pub type Stream = UnixStream;
#[cfg(windows)]
pub type Stream = pipe::Pipe;

pub const END: &str = r#"{"end":true}"#;

pub const CONVERSATIONS: u64 = 1 << 32;

static TALKED: std::sync::LazyLock<Mutex<HashMap<String, u64>>> =
    std::sync::LazyLock::new(Mutex::default);

fn conversation(key: &str) -> u64 {
    let mut talked = TALKED.lock().unwrap();
    let next = CONVERSATIONS + talked.len() as u64;
    *talked.entry(key.into()).or_insert(next)
}

const MAX_KEY: usize = 256;

pub type Tokens = Arc<Mutex<HashMap<String, String>>>;

#[derive(Clone)]
pub struct Switches {
    pub threads: Arc<AtomicBool>,
    pub others: Arc<AtomicBool>,
    pub local: Arc<AtomicBool>,
    pub(crate) peer: Option<Arc<Mutex<crate::peer::Role>>>,
    pub your_tabs: Arc<AtomicBool>,
    pub page_tools: Arc<AtomicBool>,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            threads: Arc::default(),
            others: Arc::default(),
            local: Arc::default(),
            peer: None,
            your_tabs: Arc::new(AtomicBool::new(true)),
            page_tools: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl Switches {
    pub fn shown(&self) -> tools::Shown {
        tools::Shown {
            your_tabs: self.your_tabs.load(Ordering::SeqCst),
            offered: self.page_tools.load(Ordering::SeqCst),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Inside,
    Outside,
    Local,
}

pub const UNKNOWN_TOKEN: &str =
    "The token isn't one the browser gave. Connect the client again in Settings › Providers.";

fn log_name(agent: &str) -> &str {
    if side(agent) == Some(Side::Local) {
        "local-client"
    } else {
        agent
    }
}

pub fn side(agent: &str) -> Option<Side> {
    if super::local::Scope::from_id(agent).is_some() {
        return Some(Side::Local);
    }
    match (
        super::is_task_id(agent),
        super::clients::Client::from_id(agent),
    ) {
        (true, _) => Some(Side::Inside),
        (false, Some(_)) => Some(Side::Outside),
        (false, None) => None,
    }
}

pub const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 32;
const TOKEN_WAIT: Duration = Duration::from_secs(5);
const FULL: &str = concat!(
    env!("PRODUCT_NAME"),
    " is at its limit for connected clients. Quit another client session, then reconnect or restart this one."
);

pub struct Server {
    shared: Arc<Shared>,
    #[cfg(windows)]
    accepting: Option<thread::JoinHandle<()>>,
}

struct Shared {
    path: PathBuf,
    stopped: AtomicBool,
    tokens: Tokens,
    switches: Switches,
    token_wait: Duration,
    connections: Mutex<HashMap<u64, Connection>>,
    next_connection: AtomicU64,
    events: UnboundedSender<Event>,
}

struct Connection {
    stream: Stream,
    agent: String,
    initialized: bool,
    conversation: Option<u64>,
    answering: usize,
    stopping: bool,
}

impl Server {
    pub fn start(
        path: &Path,
        tokens: Tokens,
        switches: Switches,
        events: UnboundedSender<Event>,
    ) -> io::Result<Server> {
        Server::listen(path, tokens, switches, events, TOKEN_WAIT)
    }

    #[cfg(unix)]
    fn listen(
        path: &Path,
        tokens: Tokens,
        switches: Switches,
        events: UnboundedSender<Event>,
        token_wait: Duration,
    ) -> io::Result<Server> {
        use std::os::unix::fs::PermissionsExt;
        let made = PathBuf::from(format!("{}.new", path.display()));
        _ = std::fs::remove_file(&made);
        let listener = UnixListener::bind(&made)?;
        let placed = std::fs::set_permissions(&made, std::fs::Permissions::from_mode(0o600))
            .and_then(|()| std::fs::rename(&made, path));
        if let Err(error) = placed {
            _ = std::fs::remove_file(&made);
            return Err(error);
        }
        let shared = Arc::new(Shared {
            path: path.into(),
            stopped: AtomicBool::new(false),
            tokens,
            switches,
            token_wait,
            connections: Mutex::default(),
            next_connection: AtomicU64::new(1),
            events,
        });
        let accepting = shared.clone();
        thread::Builder::new()
            .name("agents-server".into())
            .spawn(move || accept(listener, accepting))?;
        Ok(Server { shared })
    }

    #[cfg(windows)]
    fn listen(
        path: &Path,
        tokens: Tokens,
        switches: Switches,
        events: UnboundedSender<Event>,
        token_wait: Duration,
    ) -> io::Result<Server> {
        let listener = pipe::Listener::bind(path)?;
        let shared = Arc::new(Shared {
            path: path.into(),
            stopped: AtomicBool::new(false),
            tokens,
            switches,
            token_wait,
            connections: Mutex::default(),
            next_connection: AtomicU64::new(1),
            events,
        });
        let accepting = shared.clone();
        let accepting = thread::Builder::new()
            .name("agents-server".into())
            .spawn(move || accept(listener, accepting))?;
        Ok(Server {
            shared,
            accepting: Some(accepting),
        })
    }

    pub fn path(&self) -> &Path {
        &self.shared.path
    }

    pub fn disconnect(&self, agent: &str) {
        let connections = self.shared.connections.lock().unwrap();
        for connection in connections.values().filter(|each| each.agent == agent) {
            connection.close();
        }
    }

    pub fn stop(&self, agent: &str) {
        let mut connections = self.shared.connections.lock().unwrap();
        for (number, connection) in connections
            .iter_mut()
            .filter(|(_, each)| each.agent == agent)
        {
            connection.stopping = true;
            if connection.answering == 0 {
                connection.close_stopped(*number);
            }
        }
    }
}

impl Connection {
    fn close_stopped(&self, number: u64) {
        log!(
            "browser: agent {} connection {number} closed, as the user stopped it",
            log_name(&self.agent)
        );
        self.close();
    }

    fn close(&self) {
        #[cfg(unix)]
        {
            _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
        #[cfg(windows)]
        self.stream.close();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        self.shared.events.close_channel();
        let _wake = connect(&self.shared.path);
        #[cfg(windows)]
        if let Some(accepting) = self.accepting.take() {
            pipe::wait_for(accepting);
        }
        for (_, connection) in self.shared.connections.lock().unwrap().drain() {
            connection.close();
        }
        #[cfg(unix)]
        {
            _ = std::fs::remove_file(&self.shared.path);
        }
    }
}

#[cfg(unix)]
pub fn address(folder: &Path) -> PathBuf {
    folder.join("Agents.sock")
}
#[cfg(windows)]
pub use pipe::address;

#[cfg(unix)]
pub fn connect(path: &Path) -> io::Result<Stream> {
    UnixStream::connect(path)
}
#[cfg(windows)]
pub fn connect(path: &Path) -> io::Result<Stream> {
    pipe::Pipe::connect(path)
}

#[cfg(unix)]
pub fn close_write(stream: &mut Stream) -> io::Result<()> {
    stream.shutdown(std::net::Shutdown::Write)
}
#[cfg(windows)]
pub fn close_write(stream: &mut Stream) -> io::Result<()> {
    write!(stream, "\n{END}\n")
}

#[cfg(unix)]
fn accept(listener: UnixListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(stream) = stream {
            welcome(stream, &shared);
        }
    }
}

#[cfg(windows)]
fn accept(mut listener: pipe::Listener, shared: Arc<Shared>) {
    while let Ok(stream) = listener.accept() {
        if shared.stopped.load(Ordering::SeqCst) {
            return;
        }
        welcome(stream, &shared);
    }
}

fn welcome(mut stream: Stream, shared: &Arc<Shared>) {
    let number = shared.next_connection.fetch_add(1, Ordering::SeqCst);
    {
        let mut connections = shared.connections.lock().unwrap();
        if connections.len() >= MAX_CONNECTIONS {
            _ = writeln!(stream, "{}", json!({ "error": FULL }));
            return;
        }
        let Ok(kept) = stream.try_clone() else {
            return;
        };
        let connection = Connection {
            stream: kept,
            agent: String::new(),
            initialized: false,
            conversation: None,
            answering: 0,
            stopping: false,
        };
        connections.insert(number, connection);
    }
    let serving = shared.clone();
    let spawned = thread::Builder::new()
        .name("agents-connection".into())
        .spawn(move || {
            serve(stream, number, &serving);
            end(&serving, number);
        });
    if spawned.is_err() {
        shared.connections.lock().unwrap().remove(&number);
    }
}

fn serve(stream: Stream, number: u64, shared: &Shared) {
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(Incoming {
        stream,
        token_by: Some(Instant::now() + shared.token_wait),
    });
    let Some(first) = read_line(&mut reader) else {
        return;
    };
    let token = serde_json::from_str::<Value>(&first)
        .ok()
        .and_then(|first| Some(first.get("token")?.as_str()?.to_string()))
        .unwrap_or_default();
    let Some(agent) = shared.agent(&token) else {
        let refused = UNKNOWN_TOKEN;
        _ = writeln!(writer, "{}", json!({ "error": refused })).and_then(|()| writer.flush());
        return;
    };
    if shared.refused(&agent) {
        let off = super::bridge::off();
        _ = writeln!(writer, "{}", json!({ "error": off })).and_then(|()| writer.flush());
        return;
    }
    if reader.get_mut().token_taken().is_err() {
        return;
    }
    if let Some(connection) = shared.connections.lock().unwrap().get_mut(&number) {
        connection.agent = agent.clone();
    }
    if writeln!(writer, "{}", json!({ "ok": true })).is_err() {
        return;
    }
    let answering = Answering {
        shared,
        number,
        agent: agent.clone(),
        writer: Mutex::new(writer),
        queue: Mutex::default(),
        changed: Condvar::new(),
    };
    thread::scope(|scope| {
        while let Some(line) = read_line(&mut reader) {
            if shared.stopped.load(Ordering::SeqCst)
                || shared.agent(&token).as_ref() != Some(&agent)
                || shared.refused(&agent)
            {
                break;
            }
            if line == END {
                break;
            }
            if !line.trim().is_empty() && !answering.queue_up(line, scope) {
                break;
            }
        }
        answering.close();
        end(shared, number);
    });
}

struct Incoming {
    stream: Stream,
    token_by: Option<Instant>,
}

impl Incoming {
    fn token_taken(&mut self) -> io::Result<()> {
        self.token_by = None;
        self.stream.set_read_timeout(None)
    }
}

impl Read for Incoming {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(token_by) = self.token_by {
            let left = token_by.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.stream.set_read_timeout(Some(left))?;
        }
        self.stream.read(buffer)
    }
}

const MAX_AT_ONCE: usize = 16;

const MAX_WAITING: usize = 64;
const MAX_WAITING_BYTES: usize = 4 * MAX_LINE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Lane {
    InOrder,
    Tab(u64),
    Asks,
    Wait,
}

impl Lane {
    fn meets(self, other: Lane) -> bool {
        self == other
            || matches!(
                (self, other),
                (Lane::InOrder, Lane::Tab(_)) | (Lane::Tab(_), Lane::InOrder)
            )
    }
}

struct Waiting {
    line: String,
    lanes: Vec<Lane>,
}

#[derive(Default)]
struct Queue {
    waiting: std::collections::VecDeque<Waiting>,
    busy: HashSet<Lane>,
    answering: usize,
    most: usize,
    threads: usize,
    idle: usize,
    closed: bool,
}

impl Queue {
    fn take(&mut self) -> Option<Waiting> {
        let mut held: Vec<Lane> = self.busy.iter().copied().collect();
        let at = self.waiting.iter().position(|waiting| {
            let meets = |lane: &Lane| held.iter().any(|each| lane.meets(*each));
            let free = !waiting.lanes.iter().any(meets);
            held.extend(waiting.lanes.iter().copied());
            free
        })?;
        let taken = self.waiting.remove(at)?;
        self.busy.extend(taken.lanes.iter().copied());
        self.answering += 1;
        self.most = self.most.max(self.answering);
        Some(taken)
    }
}

struct Answering<'a> {
    shared: &'a Shared,
    number: u64,
    agent: String,
    writer: Mutex<Stream>,
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl<'a> Answering<'a> {
    fn queue_up<'scope, 'env>(
        &'scope self,
        line: String,
        scope: &'scope thread::Scope<'scope, 'env>,
    ) -> bool {
        let mut queue = self.queue.lock().unwrap();
        let bytes: usize = queue.waiting.iter().map(|waiting| waiting.line.len()).sum();
        if queue.waiting.len() >= MAX_WAITING || bytes + line.len() > MAX_WAITING_BYTES {
            log!(
                "browser: agent {} sent more than it waits for",
                log_name(&self.agent)
            );
            return false;
        }
        queue.waiting.push_back(Waiting {
            lanes: lanes_for(&self.agent, &line),
            line,
        });
        if queue.waiting.len() > queue.idle && queue.threads < MAX_AT_ONCE {
            let spawned = thread::Builder::new()
                .name("agents-answers".into())
                .spawn_scoped(scope, || self.answer());
            match spawned {
                Ok(_) => queue.threads += 1,
                Err(_) if queue.threads == 0 => return false,
                Err(_) => {}
            }
        }
        self.changed.notify_all();
        true
    }

    fn answer(&self) {
        let mut queue = self.queue.lock().unwrap();
        loop {
            if let Some(taken) = queue.take() {
                drop(queue);
                self.shared.answering(self.number, true);
                if let Some(answer) = message(self.shared, self.number, &self.agent, &taken.line) {
                    let mut writer = self.writer.lock().unwrap();
                    _ = writeln!(writer, "{answer}").and_then(|()| writer.flush());
                }
                self.shared.answering(self.number, false);
                queue = self.queue.lock().unwrap();
                for lane in &taken.lanes {
                    queue.busy.remove(lane);
                }
                queue.answering -= 1;
                if queue.answering == 0 {
                    if queue.most > 1 {
                        let (agent, most) = (log_name(&self.agent), queue.most);
                        log!("browser: agent {agent} answered {most} calls at once");
                    }
                    queue.most = 0;
                }
                self.changed.notify_all();
                continue;
            }
            if queue.closed && queue.waiting.is_empty() {
                return;
            }
            queue.idle += 1;
            queue = self.changed.wait(queue).unwrap();
            queue.idle -= 1;
        }
    }

    fn close(&self) {
        self.queue.lock().unwrap().closed = true;
        self.changed.notify_all();
    }
}

const ONE_AT_A_TIME: [&str; 2] = ["ask", "ask_for_tab"];

fn lanes_for(agent: &str, line: &str) -> Vec<Lane> {
    use super::local::Scope;
    let Some(scope) = Scope::from_id(agent) else {
        return lanes(line);
    };
    if scope == Scope::Tasks
        && let Ok(m) = serde_json::from_str::<Value>(line)
    {
        if m["method"] == "initialize" {
            return vec![Lane::InOrder, Lane::Wait];
        }
        if m["method"] == "tools/call" && m["params"]["name"] == "task_wait" {
            return vec![Lane::Wait];
        }
    }
    vec![Lane::InOrder]
}

fn lanes(line: &str) -> Vec<Lane> {
    let message = serde_json::from_str::<Value>(line).unwrap_or_default();
    if message.get("method").and_then(Value::as_str) != Some("tools/call") {
        return vec![Lane::InOrder];
    }
    let tool = (message.pointer("/params/name").and_then(Value::as_str)).unwrap_or_default();
    let tab = (message
        .pointer("/params/arguments/tab")
        .and_then(Value::as_u64))
    .filter(|tab| *tab != 0);
    let own = match (tool, tab) {
        ("open_tab", _) | (super::tools::SEARCHED, None) | (super::tools::STRAND, _) => None,
        (_, Some(tab)) => Some(Lane::Tab(tab)),
        (_, None) => Some(Lane::InOrder),
    };
    let asks = ONE_AT_A_TIME.contains(&tool).then_some(Lane::Asks);
    own.into_iter().chain(asks).collect()
}

impl Shared {
    fn agent(&self, token: &str) -> Option<String> {
        self.tokens.lock().unwrap().get(token).cloned()
    }

    fn refused(&self, agent: &str) -> bool {
        match side(agent) {
            Some(Side::Inside) => !self.switches.threads.load(Ordering::SeqCst),
            Some(Side::Outside) => !self.switches.others.load(Ordering::SeqCst),
            Some(Side::Local) => !self.switches.local.load(Ordering::SeqCst),
            None => true,
        }
    }

    fn answering(&self, number: u64, began: bool) {
        let mut connections = self.connections.lock().unwrap();
        let Some(connection) = connections.get_mut(&number) else {
            return;
        };
        match began {
            true => connection.answering += 1,
            false => connection.answering -= 1,
        }
        if !began && connection.stopping && connection.answering == 0 {
            connection.close_stopped(number);
        }
    }
}

pub fn read_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = reader
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut line)
        .ok()?;
    if read == 0 || (line.len() > MAX_LINE && line.last() != Some(&b'\n')) {
        return None;
    }
    while matches!(line.last(), Some(b'\n' | b'\r')) {
        line.pop();
    }
    Some(String::from_utf8_lossy(&line).into_owned())
}

fn message(shared: &Shared, number: u64, agent: &str, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "The message isn't JSON."));
    };
    if message.is_array() {
        return Some(error(Value::Null, -32600, "Send one message at a time."));
    }
    let method = message.get("method").and_then(Value::as_str)?;
    let id = message.get("id").cloned()?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => initialize(shared, number, agent, &params),
        "ping" => json!({}),
        "tools/list" => {
            let mut list = tools::listed(agent, shared.switches.shown());
            if let Some(access) = &shared.switches.peer
                && let Some(entries) = list.as_array_mut()
            {
                let role = *access.lock().unwrap();
                entries
                    .retain(|entry| entry["name"].as_str().is_some_and(|name| role.allows(name)));
                if role.allows(super::peer::message::TOOL) {
                    entries.push(super::peer::message::tool());
                }
            }
            json!({ "tools": list })
        }
        "tools/call" if !initialized(shared, number) => {
            return Some(error(id, -32002, "Send initialize first."));
        }
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            call(shared, number, agent, name, arguments).to_json()
        }
        _ => return Some(error(id, -32601, "There's no such method.")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn initialized(shared: &Shared, number: u64) -> bool {
    let connections = shared.connections.lock().unwrap();
    connections
        .get(&number)
        .is_some_and(|connection| connection.initialized)
}

fn initialize(shared: &Shared, number: u64, agent: &str, params: &Value) -> Value {
    let asked = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let version = VERSIONS
        .iter()
        .find(|each| **each == asked)
        .unwrap_or(&VERSIONS[0]);
    let named = |pointer: &str| {
        (params.pointer(pointer).and_then(Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty())
    };
    let client = named("/clientInfo/title")
        .or_else(|| named("/clientInfo/name"))
        .unwrap_or_default();
    let conversation = super::clients::Client::from_id(agent)
        .and_then(|_| named("/conversation"))
        .filter(|key| key.len() <= MAX_KEY)
        .map(conversation);
    if let Some(connection) = shared.connections.lock().unwrap().get_mut(&number) {
        connection.initialized = true;
        connection.conversation = conversation;
    }
    _ = shared.events.unbounded_send(Event::Hello {
        agent: agent.into(),
        client: client.into(),
        connection: conversation.unwrap_or(number),
    });
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": crate::PRODUCT, "version": env!("CARGO_PKG_VERSION") },
        "instructions": shared.switches.peer.as_ref().map(|role|role.lock().unwrap().guide()).unwrap_or_else(||super::local::Scope::from_id(agent).map_or(tools::INSTRUCTIONS,super::local::Scope::guide)),
    })
}

static NEXT_CALL: AtomicU64 = AtomicU64::new(1);

pub fn next_call() -> u64 {
    NEXT_CALL.fetch_add(1, Ordering::Relaxed)
}

fn call(shared: &Shared, number: u64, agent: &str, tool: &str, arguments: Value) -> ToolResult {
    let (reply, answer) = mpsc::channel();
    let id = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
    {
        let connections = shared.connections.lock().unwrap();
        let session = match connections.get(&number) {
            None => return ToolResult::failed(Kind::Stopped, "The connection closed."),
            Some(connection) if connection.stopping => {
                return ToolResult::failed(Kind::Stopped, super::STOPPED);
            }
            Some(connection) => connection.conversation.unwrap_or(number),
        };
        let call = Call {
            id,
            agent: agent.into(),
            connection: session,
            tool: tool.into(),
            arguments,
            reply,
            at: Instant::now(),
        };
        if shared.events.unbounded_send(Event::Call(call)).is_err() {
            return ToolResult::failed(Kind::Stopped, OFF);
        }
    }
    let result = answer
        .recv()
        .unwrap_or_else(|_| ToolResult::failed(Kind::Stopped, OFF));
    _ = shared.events.unbounded_send(Event::Answered {
        agent: agent.into(),
        id,
        at: Instant::now(),
        error: result.error.then(|| result.text.clone()),
        kind: result.kind,
        image: result.image.clone(),
        notes: result.notes.map(|note| note.name),
    });
    result
}

const OFF: &str = "The browser has turned agents off.";

fn end(shared: &Shared, number: u64) {
    let mut connections = shared.connections.lock().unwrap();
    let Some(ended) = connections.remove(&number) else {
        return;
    };
    if !ended.initialized {
        return;
    }
    _ = shared.events.unbounded_send(Event::Closed {
        agent: ended.agent.clone(),
        connection: number,
    });
    let others = connections
        .values()
        .any(|each| each.agent == ended.agent && each.initialized);
    if !others {
        _ = shared
            .events
            .unbounded_send(Event::Bye { agent: ended.agent });
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
mod tests;
