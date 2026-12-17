use super::{Cancel, Failure, Result};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::Duration;

const MAX_LINE: u64 = 8 * 1024 * 1024;
type SendTo = SyncSender<Value>;
#[derive(Default)]
struct Routes {
    stopped: bool,
    pending: HashMap<u64, SendTo>,
    subscriptions: HashMap<String, SendTo>,
}
impl Routes {
    fn stop(&mut self) {
        self.stopped = true;
        for (_, to) in self.pending.drain() {
            let _ = to.try_send(Value::Null);
        }
        for (_, to) in self.subscriptions.drain() {
            let _ = to.try_send(Value::Null);
        }
    }
    fn deliver(&mut self, v: Value, writer: &SendTo) {
        let method = v["method"].as_str();
        let server_request = method.is_some() && v.get("id").is_some();
        let thread = v["params"]["threadId"].as_str().unwrap_or("");
        let to = if method.is_none() {
            v["id"].as_u64().and_then(|i| self.pending.remove(&i))
        } else if !thread.is_empty() || method == Some("account/login/completed") {
            self.subscriptions.get(thread).cloned()
        } else {
            None
        };
        let rejected=server_request.then(||json!({"id":v["id"],"error":{"code":-32000,"message":"Handled by the client. No local execution."}}));
        if let Some(to) = to
            && let Err(mpsc::TrySendError::Full(_)) = to.try_send(v)
        {
            self.stop();
        }
        if let Some(msg) = rejected
            && writer.try_send(msg).is_err()
        {
            self.stop();
        }
    }
}

pub(super) struct Server {
    routes: Arc<Mutex<Routes>>,
    writer: SendTo,
    next: AtomicU64,
    child: Mutex<Option<Child>>,
    _home: Option<tempfile::TempDir>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.close();
    }
}

impl Server {
    fn new(home: Option<tempfile::TempDir>) -> (Self, Receiver<Value>) {
        let (writer, input) = mpsc::sync_channel(32);
        (
            Self {
                routes: Default::default(),
                writer,
                next: AtomicU64::new(1),
                child: Mutex::new(None),
                _home: home,
            },
            input,
        )
    }
    #[cfg(any(
        test,
        feature = "test-support",
        all(feature = "codex-fixture", not(feature = "prod"))
    ))]
    pub(super) fn mock() -> (Arc<Self>, Receiver<Value>) {
        let (server, rx) = Self::new(None);
        (Arc::new(server), rx)
    }
    #[cfg(any(
        test,
        feature = "test-support",
        all(feature = "codex-fixture", not(feature = "prod"))
    ))]
    pub(super) fn inject(&self, v: Value) {
        self.routes.lock().unwrap().deliver(v, &self.writer);
    }
    pub(super) fn close(&self) {
        self.routes.lock().unwrap().stop();
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = std::thread::Builder::new()
                .name("finish provider".into())
                .spawn(move || {
                    let _ = child.wait();
                });
        }
    }
    pub(super) fn start(
        mut cmd: std::process::Command,
        home: tempfile::TempDir,
    ) -> Result<Arc<Self>> {
        let (server, input) = Self::new(Some(home));
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Failure::Unreachable)?;
        let mut stdin = child.stdin.take().expect("piped input");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped output"));
        *server.child.lock().unwrap() = Some(child);
        let routes = server.routes.clone();
        std::thread::Builder::new()
            .name("model provider input".into())
            .spawn(move || {
                for msg in input {
                    if writeln!(stdin, "{msg}")
                        .and_then(|_| stdin.flush())
                        .is_err()
                    {
                        break;
                    }
                }
                routes.lock().unwrap().stop();
            })
            .map_err(|_| Failure::Unreachable)?;
        let routes = server.routes.clone();
        let writer = server.writer.clone();
        std::thread::Builder::new()
            .name("model provider events".into())
            .spawn(move || {
                loop {
                    let mut line = Vec::new();
                    if Read::by_ref(&mut stdout)
                        .take(MAX_LINE)
                        .read_until(b'\n', &mut line)
                        .is_err()
                        || !line.ends_with(b"\n")
                    {
                        break;
                    }
                    let Ok(msg) = serde_json::from_slice::<Value>(&line) else {
                        break;
                    };
                    if !msg.is_object() {
                        break;
                    }
                    let mut routes = routes.lock().unwrap();
                    if routes.stopped {
                        break;
                    }
                    routes.deliver(msg, &writer);
                }
                routes.lock().unwrap().stop();
            })
            .map_err(|_| Failure::Unreachable)?;
        Ok(Arc::new(server))
    }
    pub(super) fn send(&self, msg: Value) -> Result<()> {
        if self.routes.lock().unwrap().stopped {
            return Err(Failure::Unreachable);
        }
        self.writer.try_send(msg).map_err(|_| Failure::Unreachable)
    }
    pub(super) fn tell(&self, method: &str, params: Value) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.send(json!({"method":method,"params":params,"id":id}));
    }
    pub(super) fn call(&self, method: &str, params: Value, cancel: &Cancel) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(2);
        self.routes.lock().unwrap().pending.insert(id, tx.clone());
        let reply = (|| {
            if cancel.cancelled() {
                return Err(Failure::Unreachable);
            }
            self.send(json!({"method":method,"params":params,"id":id}))?;
            receive(&tx, &rx, cancel, Duration::from_secs(45))
        })();
        self.routes.lock().unwrap().pending.remove(&id);
        let mut reply = reply?;
        if let Some(error) = reply.get("error") {
            return Err(match error["code"].as_i64() {
                Some(401 | 403) => Failure::Refused,
                Some(429) => Failure::Limit(None),
                _ => super::unexpected(),
            });
        }
        reply
            .get_mut("result")
            .map(Value::take)
            .ok_or_else(super::unexpected)
    }
    pub(super) fn listen<'s>(&'s self, thread: &str) -> Result<Subscription<'s>> {
        let (to, events) = mpsc::sync_channel(256);
        let mut state = self.routes.lock().unwrap();
        if state.stopped
            || state.subscriptions.contains_key(thread)
            || state.subscriptions.len() >= 16
        {
            return Err(Failure::Busy);
        }
        state.subscriptions.insert(thread.into(), to.clone());
        Ok(Subscription {
            server: self,
            thread: thread.to_owned(),
            turn: None,
            to,
            events,
        })
    }
}
fn receive(
    to: &SendTo,
    events: &Receiver<Value>,
    cancel: &Cancel,
    limit: Duration,
) -> Result<Value> {
    let to = to.clone();
    if !cancel.on_cancel(move || {
        let _ = to.try_send(Value::Null);
    }) {
        return Err(Failure::Unreachable);
    }
    let next = events.recv_timeout(limit);
    cancel.clear_wakeup();
    if cancel.cancelled() {
        return Err(Failure::Unreachable);
    }
    next.ok()
        .filter(Value::is_object)
        .ok_or(Failure::Unreachable)
}
pub(super) struct Subscription<'s> {
    server: &'s Server,
    thread: String,
    pub(super) turn: Option<String>,
    to: SendTo,
    events: Receiver<Value>,
}
impl Subscription<'_> {
    pub(super) fn next(&self, cancel: &Cancel, limit: Duration) -> Result<Value> {
        receive(&self.to, &self.events, cancel, limit)
    }
}
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        self.server
            .routes
            .lock()
            .unwrap()
            .subscriptions
            .remove(&self.thread);
        if !self.thread.is_empty() {
            if let Some(turn) = &self.turn {
                self.server.tell(
                    "turn/interrupt",
                    json!({"threadId":self.thread,"turnId":turn}),
                );
            }
            self.server
                .tell("thread/unsubscribe", json!({"threadId":self.thread}));
        }
    }
}
