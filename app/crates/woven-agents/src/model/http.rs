use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::channel::mpsc::UnboundedSender;
use serde_json::Value;

use super::meter::{Attempt, Meter};
use super::sse::Sse;
use super::{Caps, Delta, Failure, Listed, Model, Request, Wire};

pub trait Fresh: Send + Sync {
    fn token(&self, stale: bool) -> Option<String>;
}

#[derive(Clone)]
pub enum Key {
    Fixed(String),
    Fresh(Arc<dyn Fresh>),
    Codex(Arc<super::codex::Session>),
    Worker(Arc<crate::peer::Permit>),
}

impl Key {
    pub fn new(key: String) -> Self {
        Self::Fixed(key)
    }

    pub fn last4(&self) -> String {
        let Self::Fixed(key) = self else {
            return String::new();
        };
        let chars: Vec<char> = key.chars().collect();
        chars[chars.len().saturating_sub(4)..].iter().collect()
    }

    fn token(&self, stale: bool) -> Option<String> {
        match self {
            Self::Fixed(key) => Some(key.clone()),
            Self::Fresh(fresh) => fresh.token(stale),
            Self::Codex(_) | Self::Worker(_) => None,
        }
    }

    fn renews(&self) -> bool {
        matches!(self, Self::Fresh(_))
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub base: String,
    pub key: Option<Key>,
    pub patience: Duration,
}

const PAUSES: [Duration; 2] = if cfg!(test) {
    [Duration::ZERO, Duration::ZERO]
} else {
    [Duration::from_secs(1), Duration::from_secs(4)]
};

const SILENCE: Duration = Duration::from_secs(300);

pub fn local(base: &str) -> bool {
    url::Url::parse(base)
        .ok()
        .is_some_and(|url| match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        })
}

pub fn offline(base: &str) -> String {
    let place = url::Url::parse(base).ok().and_then(|url| {
        let host = url.host_str()?.to_owned();
        Some(
            url.port()
                .map_or(host.clone(), |port| format!("{host}:{port}")),
        )
    });
    let place = place.unwrap_or_else(|| "this device".into());
    format!(
        "The local model server at {place} didn’t respond. Check the server before retrying. Nothing was sent to another provider."
    )
}

fn agent(patience: Duration, base: &str) -> ureq::Agent {
    let config = ureq::Agent::config_builder();
    let config = if local(base) {
        config.proxy(None)
    } else {
        config
    };
    config
        .http_status_as_error(false)
        .timeout_connect(Some(patience))
        .timeout_recv_response(Some(patience))
        .timeout_per_read(Some(SILENCE.max(patience)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .build()
        .into()
}

fn auth(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    stale: bool,
) -> Result<(Vec<(&'static str, String)>, String), Failure> {
    match &endpoint.key {
        None => Ok((Vec::new(), String::new())),
        Some(key) => {
            let token = key.token(stale).ok_or(Failure::Refused)?;
            Ok((wire.auth(&token), token))
        }
    }
}

fn renews(endpoint: &Endpoint) -> bool {
    endpoint.key.as_ref().is_some_and(Key::renews)
}

pub fn list(wire: &dyn Wire, endpoint: &Endpoint) -> Result<Vec<Listed>, Failure> {
    match listed(wire, endpoint, false) {
        Err(Failure::Refused) if renews(endpoint) => listed(wire, endpoint, true),
        listed => listed,
    }
}

pub fn contains_key(value: &str, key: &str) -> bool {
    !key.is_empty() && (value == key || key.len() >= 8 && value.contains(key))
}

fn listed(wire: &dyn Wire, endpoint: &Endpoint, stale: bool) -> Result<Vec<Listed>, Failure> {
    let (headers, token) = auth(wire, endpoint, stale)?;
    let mut request = agent(endpoint.patience, &endpoint.base).get(format!(
        "{}{}",
        endpoint.base,
        wire.listing()
    ));
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request.call().map_err(|_| Failure::Unreachable)?;
    let status = response.status().as_u16();
    let after = retry_after(&response);
    let body = response
        .into_body()
        .read_to_string()
        .map_err(|_| Failure::Unreachable)?;
    if !(200..300).contains(&status) {
        return Err(failure(status, after, &body, &token));
    }
    let listing: Value =
        serde_json::from_str(&body).map_err(|_| Failure::Other("not a listing".into()))?;
    let mut models = wire.models(&listing);
    if !token.is_empty() {
        models.retain(|model| {
            !contains_key(&model.id, &token)
                && !contains_key(&model.name, &token)
                && !model
                    .caps
                    .efforts
                    .iter()
                    .chain(&model.caps.effort)
                    .any(|value| contains_key(value, &token))
        });
    }
    Ok(models)
}

#[derive(Default)]
struct Cancellation {
    stopped: bool,
    wake: Option<Box<dyn FnOnce() + Send>>,
}

pub struct Cancel {
    agent: ureq::Agent,
    state: Mutex<Cancellation>,
    woken: Condvar,
}

impl Cancel {
    pub fn new(patience: Duration) -> Self {
        Self::for_server(patience, "")
    }

    pub fn for_server(patience: Duration, base: &str) -> Self {
        Self {
            agent: agent(patience, base),
            state: Mutex::default(),
            woken: Condvar::new(),
        }
    }

    pub fn cancel(&self) {
        let mut state = self.state.lock().unwrap();
        if state.stopped {
            return;
        }
        state.stopped = true;
        if let Some(wake) = state.wake.take() {
            wake();
        }
        drop(state);
        self.woken.notify_all();
        self.agent.clone().shutdown();
    }

    pub(crate) fn direct(&self) -> bool {
        let config = self.agent.config();
        config.proxy().is_none() && config.max_redirects() == 0
    }

    pub fn cancelled(&self) -> bool {
        self.state.lock().unwrap().stopped
    }

    pub(crate) fn on_cancel(&self, wake: impl FnOnce() + Send + 'static) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.stopped || state.wake.is_some() {
            return false;
        }
        state.wake = Some(Box::new(wake));
        true
    }

    pub(crate) fn clear_wakeup(&self) {
        self.state.lock().unwrap().wake.take();
    }

    fn pause(&self, pause: Duration) -> bool {
        let state = self.state.lock().unwrap();
        let (state, _) = self
            .woken
            .wait_timeout_while(state, pause, |s| !s.stopped)
            .unwrap();
        state.stopped
    }
}

pub fn image(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    model: &str,
    prompt: &str,
    source: Option<&crate::picture::Picture>,
    cancel: &Cancel,
) -> Result<(Vec<u8>, Option<(u32, u32)>), Failure> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let prefix = match wire.id() {
        "openai" => "/v1",
        "compat" => "",
        _ => return Err(Failure::Withdrawn),
    };
    if cancel.cancelled() {
        return Err(Failure::Unreachable);
    }
    let path = if source.is_some() {
        "edits"
    } else {
        "generations"
    };
    let mut body = serde_json::json!({"model":model,"prompt":prompt,"n":1,"output_format":"png"});
    if let Some(pic) = source {
        body["images"] = serde_json::json!([{"image_url":format!("data:{};base64,{}",pic.kind.mime(),pic.data())}]);
    }
    let (headers, _) = auth(wire, endpoint, false)?;
    let mut request = cancel
        .agent
        .post(format!("{}{prefix}/images/{path}", endpoint.base))
        .header("content-type", "application/json")
        .header("accept", "application/json");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request
        .send(body.to_string())
        .map_err(|_| Failure::Unreachable)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(Failure::of_status(
            status,
            retry_after(&response),
            0,
            String::new(),
        ));
    }
    let invalid = || Failure::Other("Expected a base64 PNG from the image endpoint.".into());
    let bytes = response
        .into_body()
        .into_with_config()
        .limit(32 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| invalid())?;
    if cancel.cancelled() {
        return Err(Failure::Unreachable);
    }
    let result: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let encoded = result["data"][0]["b64_json"].as_str().ok_or_else(invalid)?;
    let png = STANDARD.decode(encoded).map_err(|_| invalid())?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(invalid());
    }
    let tokens = |name: &str| {
        result["usage"][name]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
    };
    Ok((png, tokens("input_tokens").zip(tokens("output_tokens"))))
}

pub fn stream(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    model: &str,
    request: &Request,
    cancel: &Cancel,
    out: &mut dyn FnMut(Delta),
) {
    _ = stream_metered(wire, endpoint, model, request, cancel, None, out);
}

pub fn stream_metered(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    model: &str,
    request: &Request,
    cancel: &Cancel,
    meter: Option<&Meter>,
    out: &mut dyn FnMut(Delta),
) -> Result<(), &'static str> {
    if cancel.cancelled() {
        return Ok(());
    }
    if let Some(Key::Worker(permit)) = &endpoint.key {
        let mut bill = Attempt::start(meter)?;
        match permit.request(model, request, cancel) {
            Ok(text) if !cancel.cancelled() => {
                out(Delta::Text(text));
                out(Delta::Ended(super::Stop::Done));
            }
            Err(failure) if !cancel.cancelled() => {
                bill.failure(&failure);
                out(Delta::Failed(failure));
            }
            _ => {}
        }
        return Ok(());
    }
    if wire.id() == super::codex::ID {
        let mut bill = Attempt::start(meter)?;
        let mut out = |delta| {
            bill.observe(&delta);
            out(delta);
        };
        if let Some(Key::Codex(session)) = &endpoint.key {
            if let Err(failure) = session.request(model, request, cancel, &mut out)
                && !cancel.cancelled()
            {
                out(Delta::Failed(failure));
            }
        } else {
            out(Delta::Failed(Failure::Refused));
        }
        return Ok(());
    }
    let (path, body) = wire.call(model, request);
    let body = body.to_string();
    let mut pauses = PAUSES.iter();
    let mut stale = false;
    loop {
        let mut bill = Attempt::start(meter)?;
        let failure = match attempt(
            wire,
            endpoint,
            (&path, &body, stale),
            cancel,
            u64::MAX,
            &mut |delta| {
                bill.observe(&delta);
                out(delta);
            },
        ) {
            Ok(()) => return Ok(()),
            Err(failure) => failure,
        };
        bill.failure(&failure);
        if cancel.cancelled() {
            return Ok(());
        }
        if failure == Failure::Refused && !stale && renews(endpoint) {
            stale = true;
            continue;
        }
        if failure == Failure::Unreachable && local(&endpoint.base) {
            out(Delta::Failed(Failure::Other(offline(&endpoint.base))));
            return Ok(());
        }
        let quiet = matches!(failure, Failure::Busy | Failure::Unreachable);
        match pauses.next() {
            Some(pause) if quiet => {
                if cancel.pause(*pause) {
                    return Ok(());
                }
            }
            _ => {
                out(Delta::Failed(failure));
                return Ok(());
            }
        }
    }
}

pub(crate) fn once_local(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    model: &str,
    request: &Request,
    cancel: &Cancel,
    out: &mut dyn FnMut(Delta),
) -> Result<(), Failure> {
    if endpoint.key.is_some() || !local(&endpoint.base) || !cancel.direct() {
        return Err(Failure::Refused);
    }
    if cancel.cancelled() {
        return Err(Failure::Unreachable);
    }
    let (path, body) = wire.call(model, request);
    attempt(
        wire,
        endpoint,
        (&path, &body.to_string(), false),
        cancel,
        4 * 1024 * 1024,
        out,
    )
}

fn attempt(
    wire: &dyn Wire,
    endpoint: &Endpoint,
    (path, body, stale): (&str, &str, bool),
    cancel: &Cancel,
    response_limit: u64,
    out: &mut dyn FnMut(Delta),
) -> Result<(), Failure> {
    let (headers, token) = auth(wire, endpoint, stale)?;
    let mut request = (cancel.agent)
        .post(format!("{}{path}", endpoint.base))
        .header("content-type", "application/json")
        .header("accept", "text/event-stream");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let response = request.send(body).map_err(|_| Failure::Unreachable)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let after = retry_after(&response);
        let body = response.into_body().read_to_string().unwrap_or_default();
        return Err(failure(status, after, &body, &token));
    }
    let mut lines = BufReader::new(
        response
            .into_body()
            .into_with_config()
            .limit(response_limit)
            .reader(),
    );
    let mut reader = wire.reader();
    let mut sse = Sse::default();
    let (mut streamed, mut ended) = (false, false);
    let mut line = String::new();
    loop {
        line.clear();
        let read = lines.read_line(&mut line);
        if cancel.cancelled() {
            return Ok(());
        }
        let event = match read {
            Ok(0) => None,
            Ok(_) => match sse.line(&line) {
                Some(event) => Some(event),
                None => continue,
            },
            Err(_) if streamed => return Ok(out(Delta::Failed(Failure::Unreachable))),
            Err(_) => return Err(Failure::Unreachable),
        };
        let closed = event.is_none();
        let deltas = match event.or_else(|| sse.finish()) {
            Some((name, data)) => {
                let mut deltas = reader.event(name.as_deref(), &data);
                if closed {
                    deltas.extend(reader.end());
                }
                deltas
            }
            None => reader.end(),
        };
        for delta in deltas {
            if let Delta::Failed(failure @ (Failure::Busy | Failure::Unreachable)) = &delta
                && !streamed
            {
                return Err(failure.clone());
            }
            ended |= matches!(delta, Delta::Ended(_) | Delta::Failed(_));
            streamed = true;
            out(delta);
            if ended {
                return Ok(());
            }
        }
        if closed {
            return match streamed {
                true => Ok(out(Delta::Failed(Failure::Unreachable))),
                false => Err(Failure::Unreachable),
            };
        }
    }
}

fn retry_after(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    let header = |name: &str| response.headers().get(name)?.to_str().ok().map(str::trim);
    let seconds = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s >= 0.0)
    };
    let date = |text| {
        let until = chrono::DateTime::parse_from_rfc2822(text).ok()?.timestamp();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        Some(u64::try_from(until).ok()?.saturating_sub(now) as f64)
    };
    (header("retry-after").and_then(|v| seconds(v).or_else(|| date(v))))
        .or_else(|| {
            header("retry-after-ms")
                .and_then(seconds)
                .map(|ms| ms / 1000.0)
        })
        .or_else(|| {
            ["requests", "tokens"]
                .into_iter()
                .filter_map(|kind| {
                    if header(&format!("x-ratelimit-remaining-{kind}"))? != "0" {
                        return None;
                    }
                    reset_seconds(header(&format!("x-ratelimit-reset-{kind}"))?)
                })
                .reduce(f64::max)
        })
        .map(|s| s.ceil().min(7.0 * 86_400.0) as u64)
}

fn reset_seconds(mut value: &str) -> Option<f64> {
    if value.is_empty() || value.len() > 64 {
        return None;
    }
    let mut total = 0.0;
    while !value.is_empty() {
        let split = value.find(|c: char| !c.is_ascii_digit() && c != '.')?;
        let amount = value[..split].parse::<f64>().ok()?;
        let (unit, seconds) = [
            ("ms", 0.001),
            ("s", 1.0),
            ("m", 60.0),
            ("h", 3600.0),
            ("d", 86400.0),
        ]
        .into_iter()
        .find(|(unit, _)| value[split..].starts_with(unit))?;
        total += amount * seconds;
        value = &value[split + unit.len()..];
    }
    total.is_finite().then_some(total)
}

fn body_retry(body: &Value) -> Option<u64> {
    let error = body.get("error").or_else(|| body.pointer("/0/error"))?;
    let delay = (error.get("details")?.as_array()?.iter())
        .find(|detail| (detail["@type"].as_str()).is_some_and(|kind| kind.ends_with("RetryInfo")))?
        .get("retryDelay")?
        .as_str()?;
    let seconds = delay.strip_suffix('s')?.parse::<f64>().ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| seconds.ceil().min(7.0 * 86_400.0) as u64)
}

fn failure(status: u16, after: Option<u64>, body: &str, token: &str) -> Failure {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let message = ["/error/message", "/0/error/message", "/message"]
        .iter()
        .find_map(|pointer| body.pointer(pointer).and_then(Value::as_str))
        .unwrap_or_default();
    let message = match token.is_empty() {
        false => message.replace(token, "…"),
        true => message.to_string(),
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let code = ["/error/code", "/0/error/code"]
        .iter()
        .find_map(|pointer| body.pointer(pointer).and_then(Value::as_str));
    if matches!(status, 400 | 404) && code == Some("model_not_found") {
        return Failure::Withdrawn;
    }
    let after = after.or_else(|| (status == 429).then(|| body_retry(&body)).flatten());
    Failure::of_status(status, after, now, message)
}

pub struct Remote {
    pub(crate) meter: Option<Meter>,
    wire: &'static dyn Wire,
    endpoint: Arc<Endpoint>,
    model: String,
    caps: Caps,
    going: RefCell<Option<Going>>,
}

struct Going {
    turn: u32,
    cancel: Arc<Cancel>,
    out: Arc<Mutex<Option<UnboundedSender<(u32, Delta)>>>>,
}

impl Going {
    fn stop(&self) {
        self.cancel.cancel();
        self.out.lock().unwrap().take();
    }
}

impl Remote {
    pub fn new(wire: &'static dyn Wire, endpoint: Arc<Endpoint>, listed: Listed) -> Self {
        Self {
            wire,
            endpoint,
            model: listed.id,
            meter: None,
            caps: listed.caps,
            going: RefCell::new(None),
        }
    }
}

impl Model for Remote {
    fn caps(&self) -> &Caps {
        &self.caps
    }

    fn turn(&self, turn: u32, request: Request, out: UnboundedSender<(u32, Delta)>) {
        let cancel = Arc::new(Cancel::for_server(
            self.endpoint.patience,
            &self.endpoint.base,
        ));
        let failed = out.clone();
        let out = Arc::new(Mutex::new(Some(out)));
        let going = Going {
            turn,
            cancel: cancel.clone(),
            out: out.clone(),
        };
        if let Some(before) = self.going.replace(Some(going)) {
            before.stop();
        }
        let (wire, endpoint, model) = (self.wire, self.endpoint.clone(), self.model.clone());
        let meter = self.meter.clone();
        let started = std::thread::Builder::new()
            .name("model turn".into())
            .spawn(move || {
                let mut send = |delta| {
                    if let Some(out) = &*out.lock().unwrap() {
                        let _ = out.unbounded_send((turn, delta));
                    }
                };
                if let Err(message) = stream_metered(
                    wire,
                    &endpoint,
                    &model,
                    &request,
                    &cancel,
                    meter.as_ref(),
                    &mut send,
                ) {
                    send(Delta::Failed(Failure::Other(message.into())));
                }
            });
        if started.is_err() {
            let _ = failed.unbounded_send((turn, Delta::Failed(Failure::Other(String::new()))));
        }
    }

    fn cancel(&self, turn: u32) {
        if let Some(going) = &*self.going.borrow()
            && going.turn == turn
        {
            going.stop();
        }
    }
}
