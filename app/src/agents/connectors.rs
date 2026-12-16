#[cfg(target_os = "macos")]
#[path = "../../platform/mac/mcp.rs"]
mod command;
pub(crate) mod protocol;
mod schema;

use super::{Agents, accounts, clients, profiles};
use gpui::Context;
pub use protocol::{Action, Response, Tool};
use serde::{Deserialize, Serialize};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;
type Error = &'static str;
type Header = Option<(String, Zeroizing<String>)>;
const LOST: Error = "This connector changed. Reopen it to review the current settings.";
const CORRUPT: Error = "Couldn’t open the list of connectors. The original file is untouched.";
const SAVE: Error = "Couldn’t save this connector on this device.";
const GRANT: Error = "Allow tasks in this profile to use a connector.";
const DISABLED: Error = "This connector is disabled. Enable it before connecting.";
const PAUSED: Error = "Stopped. If a call already reached the server, check its result there.";

#[derive(Eq, PartialEq, Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Transport {
    Http,
    Command,
}
#[derive(Eq, PartialEq, Debug, Clone, Serialize, Deserialize)]
pub enum Auth {
    None,
    Bearer,
    ApiKey,
    Custom(String),
}
impl Auth {
    pub fn label(&self) -> &str {
        match self {
            Self::None => "None",
            Self::Bearer => "Bearer token",
            Self::ApiKey => "X-API-Key",
            Self::Custom(name) => name,
        }
    }
    fn validate(&self) -> Result<(), Error> {
        let Self::Custom(name) = self else {
            return Ok(());
        };
        const BAD: Error = "Use a credential header such as X-Service-Token, up to 64 characters. Enter its value only when connecting.";
        if name.len() > 64
            || !name
                .split('-')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(BAD);
        }
        let key = name.to_ascii_lowercase();
        if matches!(key.as_str(), "api-key" | "api-token" | "private-token") {
            return Ok(());
        }
        if !key.starts_with("x-")
            || !(key.ends_with("-key") || key.ends_with("-token"))
            || key.split('-').any(|p| {
                matches!(
                    p,
                    "cookie"
                        | "forwarded"
                        | "proxy"
                        | "mcp"
                        | "http"
                        | "connection"
                        | "host"
                        | "sec"
                        | "origin"
                )
            })
        {
            return Err(BAD);
        }
        Ok(())
    }
    fn header(&self, token: Zeroizing<String>) -> Result<Header, Error> {
        self.validate()?;
        if *self == Self::None {
            return Ok(None);
        }
        if token.len() > 4096 || token.len() < 4 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Supply a valid credential. It’s only used for this connection.");
        }
        Ok(Some(match self {
            Self::None => unreachable!(),
            Self::ApiKey => ("X-API-Key".into(), token),
            Self::Custom(name) => (name.clone(), token),
            Self::Bearer => (
                "Authorization".into(),
                Zeroizing::new(format!("Bearer {}", token.as_str())),
            ),
        }))
    }
}

fn safe(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{feff}')
}
fn clean(s: &str) -> bool {
    s.chars().all(safe)
}

pub(super) fn remote_address(raw: &str) -> Result<String, Error> {
    const BAD: Error =
        "Use an HTTPS address without credentials, query or fragment. HTTP is for loopback only.";
    if raw.len() > 1024
        || !clean(raw)
        || raw.contains(['\\', '@'])
        || raw.chars().any(char::is_whitespace)
    {
        return Err(BAD);
    }
    let mut url = url::Url::parse(raw).map_err(|_| BAD)?;
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return Err(BAD);
    }
    if url.scheme() == "http" && url.host_str() == Some("localhost") {
        url.set_host(Some("127.0.0.1")).map_err(|_| BAD)?;
    }
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        return Err(BAD);
    }
    Ok(url.into())
}

#[derive(Eq, PartialEq, Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub transport: Transport,
    pub address: String,
    pub auth: Auth,
    pub enabled: bool,
    pub drafts: bool,
}
impl Server {
    pub fn new(name: &str, transport: Transport, address: &str, auth: Auth) -> Result<Self, Error> {
        auth.validate()?;
        let name = name.trim();
        if name.is_empty() || !clean(name) || name.chars().count() > 64 {
            return Err("Choose a connector name up to 64 characters.");
        }
        let address = address.trim();
        let address = match transport {
            Transport::Http => remote_address(address)?,
            Transport::Command => {
                if auth != Auth::None
                    || address.len() > 1024
                    || !Path::new(address).is_absolute()
                    || !clean(address)
                    || address.contains(['\\', '"'])
                {
                    return Err(
                        "Choose the absolute path to one local executable. No shell, arguments or environment variables.",
                    );
                }
                address.into()
            }
        };
        Ok(Self {
            name: name.into(),
            transport,
            address,
            auth,
            enabled: true,
            drafts: false,
        })
    }
    fn valid(&self) -> bool {
        Self::new(&self.name, self.transport, &self.address, self.auth.clone())
            .is_ok_and(|s| s.name == self.name && s.address == self.address)
    }
}

#[derive(Default)]
struct Control {
    cancelled: AtomicBool,
    #[cfg(target_os = "macos")]
    process: std::sync::Mutex<Option<std::process::Child>>,
}
#[derive(Clone, Default)]
pub struct Stop(Arc<Control>);
impl Stop {
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
        #[cfg(target_os = "macos")]
        if let Ok(mut child) = self.0.process.lock()
            && let Some(proc) = child.as_mut()
        {
            let _ = proc.kill();
        }
    }
    fn check(&self) -> Result<(), Error> {
        if self.0.cancelled.load(Ordering::Acquire) {
            Err(PAUSED)
        } else {
            Ok(())
        }
    }
}
pub struct Job {
    pub stop: Stop,
    pub reply: futures::channel::oneshot::Receiver<Result<Response, Error>>,
}
type Saved = BTreeMap<String, Vec<Server>>;
pub(super) struct Store {
    file: Option<PathBuf>,
    servers: OnceCell<Result<Saved, Error>>,
    pending: HashMap<(String, String), Weak<Control>>,
}
impl Store {
    pub(super) fn new(dir: Option<&Path>) -> Self {
        Self {
            file: dir.map(|d| d.join("DeviceConnectors")),
            servers: OnceCell::new(),
            pending: HashMap::new(),
        }
    }
    fn data(&self) -> Result<&Saved, Error> {
        self.servers
            .get_or_init(|| {
                let Some(file) = &self.file else {
                    return Ok(Saved::new());
                };
                match file.symlink_metadata() {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::new()),
                    Ok(m) if m.is_file() && m.len() <= 1024 * 1024 => {}
                    _ => return Err(CORRUPT),
                }
                let data: Saved =
                    serde_json::from_slice(&std::fs::read(file).map_err(|_| CORRUPT)?)
                        .map_err(|_| CORRUPT)?;
                for list in data.values() {
                    if list.len() > 32
                        || list.iter().enumerate().any(|(i, s)| {
                            !s.valid()
                                || list[..i]
                                    .iter()
                                    .any(|x| x.name.eq_ignore_ascii_case(&s.name))
                        })
                    {
                        return Err(CORRUPT);
                    }
                }
                Ok(data)
            })
            .as_ref()
            .map_err(|e| *e)
    }
    fn save(&mut self, data: Saved) -> Result<(), Error> {
        if let Some(file) = &self.file {
            let bytes = serde_json::to_vec(&data).map_err(|_| SAVE)?;
            if bytes.len() > 1024 * 1024 {
                return Err(SAVE);
            }
            clients::write_private(file, &bytes).map_err(|_| SAVE)?;
        }
        self.servers = OnceCell::from(Ok(data));
        Ok(())
    }
    fn replace(
        &mut self,
        profile: &str,
        old: Option<&Server>,
        new: Option<Server>,
    ) -> Result<(), Error> {
        let mut data = self.data()?.clone();
        let list = data.entry(profile.into()).or_default();
        let index = if let Some(old) = old {
            let i = list.iter().position(|s| s == old).ok_or(LOST)?;
            list.remove(i);
            i
        } else {
            list.len()
        };
        if let Some(server) = new {
            if !server.valid() || list.len() >= 32 {
                return Err("Check the connector details. Each profile may have up to 32.");
            }
            if list
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(&server.name))
            {
                return Err("Use a unique connector name.");
            }
            list.insert(index, server);
        }
        self.save(data)?;
        if let Some(server) = old
            && let Some(pending) = self
                .pending
                .remove(&(profile.into(), server.name.clone()))
                .and_then(|w| w.upgrade())
        {
            Stop(pending).cancel();
        }
        Ok(())
    }
    pub(super) fn stop(&mut self, profile: Option<&str>) {
        self.pending.retain(|(owner, _), weak| {
            let Some(job) = weak.upgrade() else {
                return false;
            };
            if profile.is_some_and(|p| p != owner) {
                return true;
            }
            Stop(job).cancel();
            false
        });
    }
    pub(super) fn forget(&mut self, gone: &[String]) {
        for profile in gone {
            self.stop(Some(profile));
        }
        let Ok(current) = self.data() else { return };
        if gone.iter().any(|p| current.contains_key(p)) {
            let mut next = current.clone();
            next.retain(|k, _| !gone.contains(k));
            if self.save(next).is_err() {
                log!("browser: could not remove old connector settings");
            }
        }
    }
}

impl Agents {
    pub fn connectors(&self, space: u64, owner: &str) -> Result<&[Server], Error> {
        if self.library_profile(space)? != owner {
            return Err(LOST);
        }
        Ok(self
            .connectors
            .data()?
            .get(owner)
            .map_or(&[], Vec::as_slice))
    }
    pub fn change_connector(
        &mut self,
        space: u64,
        owner: &str,
        old: Option<&Server>,
        new: Option<Server>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner {
            return Err(LOST);
        }
        let action = match (&old, &new) {
            (_, None) => "Removed connector",
            (_, Some(s)) if !s.enabled => "Disabled connector",
            (None, _) => "Added connector",
            _ => "Updated connector",
        };
        self.connectors.replace(owner, old, new)?;
        self.note("user", 0, action, "", "");
        cx.notify();
        Ok(())
    }
    pub fn connector_allowed(&self, space: u64, owner: &str, server: &Server) -> Result<(), Error> {
        if self.rules().1 {
            return Err(super::tool_policy::BLOCK);
        }
        if !server.enabled {
            return Err(DISABLED);
        }
        if !self.connectors(space, owner)?.contains(server) {
            return Err(LOST);
        }
        if !self.threads()
            || !self
                .allowed_profiles(profiles::THREADS)
                .iter()
                .any(|p| p.folder == owner)
        {
            return Err(GRANT);
        }
        Ok(())
    }
    pub fn request_connector(
        &mut self,
        space: u64,
        owner: &str,
        server: Server,
        token: Zeroizing<String>,
        action: Action,
        cx: &mut Context<Self>,
    ) -> Result<Job, Error> {
        self.connector_allowed(space, owner, &server)?;
        let header = server.auth.header(token)?;
        if let Action::Call(tool, args) = &action {
            schema::validate(&tool.name, &tool.schema, args)?;
            self.connector_rule(&tool.name, cx)?;
        }
        let key = (owner.to_owned(), server.name.clone());
        self.connectors.pending.retain(|_, w| w.strong_count() > 0);
        if self.connectors.pending.contains_key(&key) {
            return Err("Wait for this connector or stop its earlier request.");
        }
        let stop = Stop::default();
        self.connectors.pending.insert(key, Arc::downgrade(&stop.0));
        self.note(
            "user",
            0,
            if matches!(action, Action::Discover) {
                "Requested connector tools"
            } else {
                "Approved a connector call"
            },
            "",
            "",
        );
        cx.notify();
        let cancel = stop.clone();
        let reply = accounts::on_a_thread(move || protocol::run(&server, header, action, cancel));
        Ok(Job { stop, reply })
    }
    pub fn finish_connector(
        &mut self,
        space: u64,
        owner: &str,
        server: &Server,
        stop: Stop,
        reply: Result<Response, Error>,
        cx: &mut Context<Self>,
    ) -> Result<Response, Error> {
        let key = (owner.to_owned(), server.name.clone());
        if self
            .connectors
            .pending
            .get(&key)
            .is_some_and(|w| w.ptr_eq(&Arc::downgrade(&stop.0)))
        {
            self.connectors.pending.remove(&key);
        }
        let result = stop
            .check()
            .and_then(|_| self.connector_allowed(space, owner, server))
            .and(reply);
        self.note(
            "user",
            0,
            "Connector response",
            "",
            if result.is_err() {
                "Stopped or failed"
            } else {
                ""
            },
        );
        cx.notify();
        result
    }
    pub fn stop_connectors(&mut self, cx: &mut Context<Self>) {
        self.connectors.stop(None);
        self.clear_store_sessions(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_auth_saves_a_header_name_but_no_credential() {
        let address = "https://tools.example.test/mcp";
        for name in [
            "Api-Key",
            "Private-Token",
            "X-Service-Token",
            "X-Team-API-Key",
        ] {
            let auth = Auth::Custom(name.into());
            let saved = Server::new("Studio", Transport::Http, address, auth.clone()).unwrap();
            let (field, value) = auth
                .header(Zeroizing::new("synthetic-value".into()))
                .unwrap()
                .unwrap();
            assert_eq!(field, name);
            assert_eq!(value.as_str(), "synthetic-value");
            let text = serde_json::to_string(&saved).unwrap();
            assert!(!text.contains("synthetic-value"));
            let read = serde_json::from_str::<Server>(&text).unwrap();
            assert!(read.valid());
            assert_eq!(saved, read);
            assert!(
                auth.header(Zeroizing::new("fake\r\nSecond: value".into()))
                    .is_err()
            );
            assert!(Server::new("Local", Transport::Command, "/tools/mcp", auth).is_err());
        }
        for name in [
            "",
            "Cookie",
            "Authorization",
            "Host",
            "X-Forwarded-Token",
            "X-Proxy-Key",
            "X-Mcp-Token",
            "X-Token: value",
            "X--Key",
            "X-Test\r\n-Token",
            "X-Test-Key ",
            "X-🗝-Key",
        ] {
            let auth = Auth::Custom(name.into());
            assert!(
                auth.header(Zeroizing::new("synthetic-value".into()))
                    .is_err(),
                "{name}"
            );
            assert!(Server::new("Studio", Transport::Http, address, auth).is_err());
        }
        assert_eq!(
            serde_json::from_str::<Auth>("\"ApiKey\"").unwrap(),
            Auth::ApiKey
        );
    }
    #[test]
    fn connector_address_rejects_embedded_keys_and_remote_plaintext() {
        for raw in [
            "https://foo@bar.example/mcp",
            "http://lan.example/mcp",
            "https://one.example/mcp?a=b",
            "https://one.example/mcp#fragment",
            "http://127.0.0.1:0",
            "file:///tmp/x",
        ] {
            assert!(remote_address(raw).is_err());
        }
        assert_eq!(
            remote_address("http://localhost:5547/mcp").unwrap(),
            "http://127.0.0.1:5547/mcp"
        );
        assert!(
            Auth::ApiKey
                .header(Zeroizing::new("x\r\nNext: value".into()))
                .is_err()
        );
    }
    #[test]
    fn endpoints_belong_to_one_profile_and_revocation_invalidates_pending_work() {
        let mut store = Store::new(None);
        let item = Server::new(
            "Local",
            Transport::Http,
            "http://127.0.0.1:4222/mcp",
            Auth::Bearer,
        )
        .unwrap();
        store.replace("a", None, Some(item.clone())).unwrap();
        assert!(store.replace("a", None, Some(item.clone())).is_err());
        assert!(store.replace("b", Some(&item), None).is_err());
        let stop = Stop::default();
        store
            .pending
            .insert(("a".into(), item.name.clone()), Arc::downgrade(&stop.0));
        let mut disabled = item.clone();
        disabled.enabled = false;
        store.replace("a", Some(&item), Some(disabled)).unwrap();
        assert!(stop.check().is_err());
        assert!(store.replace("a", Some(&item), None).is_err());
        store.forget(&["a".into()]);
        assert!(store.data().unwrap().is_empty());
    }
}
