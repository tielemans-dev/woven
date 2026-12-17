use std::{sync::Arc, time::Duration};

use gpui::Context;
use serde_json::{Value, json};
use url::Url;
use zeroize::Zeroizing;

use super::{
    Agents,
    model::{
        self, Listed, Wire,
        http::{self, Endpoint, Key},
    },
    turns::run::Account,
};

pub(crate) fn private_test() -> bool {
    cfg!(test)
        || ["HEADLESS_STAGE_DISPLAY", "BROWSER_DRIVE", "BROWSER_CHECK"]
            .iter()
            .any(|key| std::env::var_os(key).is_some())
}

#[cfg(target_os = "macos")]
#[path = "../../platform/mac/codex.rs"]
mod installed;
use model::codex;
pub mod portable;

const MAX_SOURCES: usize = 32;
const MAX_MODELS: usize = 256;

pub const PRESETS: &[(&str, &str, &str)] = &[
    ("Ollama", "compat", "http://127.0.0.1:11434/v1"),
    ("LM Studio", "compat", "http://127.0.0.1:1234/v1"),
    ("Custom", "compat", ""),
    ("OpenAI", "openai", "https://api.openai.com"),
    ("Anthropic", "anthropic", "https://api.anthropic.com"),
    (
        "Gemini",
        "gemini",
        "https://generativelanguage.googleapis.com",
    ),
    ("OpenRouter", "compat", "https://openrouter.ai/api/v1"),
    ("Groq", "compat", "https://api.groq.com/openai/v1"),
    ("Mistral", "compat", "https://api.mistral.ai/v1"),
    ("DeepSeek", "compat", "https://api.deepseek.com/v1"),
    ("xAI", "compat", "https://api.x.ai/v1"),
];

fn protocol(kind: &str) -> Option<&'static dyn Wire> {
    if kind == "compat" {
        Some(&model::compat::Compat)
    } else {
        model::MAKERS.iter().copied().find(|wire| wire.id() == kind)
    }
}

fn clean(s: &str, limit: usize) -> bool {
    !s.trim().is_empty()
        && s.len() <= limit
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn base_url(raw: &str, wire: &dyn Wire) -> Result<String, &'static str> {
    const BAD: &str = "Use an HTTPS base URL without a login, query or fragment. HTTP is allowed on loopback only.";
    if !clean(raw, 1024) || raw.contains(['\\', '@']) || raw.chars().any(char::is_whitespace) {
        return Err(BAD);
    }
    let mut url = Url::parse(raw).map_err(|_| BAD)?;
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
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return Err(BAD);
    }
    let base = url.as_str().trim_end_matches('/').to_owned();
    if wire.home().is_some_and(|home| home != base) {
        return Err(
            "Use this provider’s official address or choose Custom for a compatible server.",
        );
    }
    Ok(base)
}

fn safe_models(models: Vec<Listed>) -> Vec<Listed> {
    let mut seen = std::collections::HashSet::new();
    models
        .into_iter()
        .filter(|m| {
            clean(&m.id, 200)
                && !m.id.contains(char::is_whitespace)
                && clean(&m.name, 250)
                && seen.insert(m.id.clone())
        })
        .map(|mut m| {
            m.caps.context = m.caps.context.clamp(512, 4_000_000);
            m
        })
        .take(MAX_MODELS)
        .collect()
}

fn restore_models(wire: &dyn Wire, data: &[Value]) -> Vec<Listed> {
    let rows = data.iter().take(MAX_MODELS).filter_map(|m| {
        let id = m["id"].as_str()?;
        let name = m["name"]
            .as_str()
            .filter(|name| clean(name, 250))
            .unwrap_or(id);
        let context = m["context_length"]
            .as_u64()
            .map(|n| n.clamp(512, 4_000_000));
        let thinking = m["thinking"] == true;
        let images = m["images"] == true;
        let levels = m["efforts"].as_array();
        let row = match wire.id() {
            "gemini" => json!({"models":[{
                "name":format!("models/{id}"),"displayName":name,
                "supportedGenerationMethods":["generateContent"],"inputTokenLimit":context,
                "thinking":thinking || levels.is_some_and(|levels|!levels.is_empty())
            }]}),
            "anthropic" => {
                let mut supported = json!({});
                for level in levels
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .take(16)
                {
                    if matches!(level, "low" | "medium" | "high" | "xhigh" | "max") {
                        supported[level] = json!({"supported":true});
                    }
                }
                json!({"data":[{"id":id,"display_name":name,"max_input_tokens":context,
                    "capabilities":{
                        "image_input":{"supported":images},
                        "structured_outputs":{"supported":m["structured"]==true},
                        "thinking":{"types":{"adaptive":{"supported":thinking}}},
                        "effort":supported
                    }
                }]})
            }
            _ => {
                let mut item = json!({"id":id,"name":name,"context_length":context});
                if images {
                    item["architecture"] = json!({"input_modalities":["text","image"]});
                }
                if wire.id() == "compat" && levels.is_some() {
                    item["supported_parameters"] = if m["tools"] == false {
                        json!(["reasoning_effort"])
                    } else {
                        json!(["tools", "reasoning_effort"])
                    };
                    item["supported_reasoning_efforts"] = m["efforts"].clone();
                } else if m["tools"] == false {
                    item["supported_parameters"] = json!([]);
                }
                json!({"data":[item]})
            }
        };
        let mut model = wire.models(&row).into_iter().next()?;
        if wire.id() != "compat" {
            model
                .caps
                .efforts
                .retain(|level| levels.is_some_and(|values| values.iter().any(|v| v == level)));
        }
        Some(model)
    });
    safe_models(rows.collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    None,
    Session,
    Device,
    Disconnected,
}

#[derive(Clone)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub base: String,
    pub wire: &'static dyn Wire,
    pub models: Vec<Listed>,
    pub storage: Storage,
}
impl Source {
    fn identifier(&self) -> String {
        format!("{}-model-{}", crate::product::PRODUCT, self.id)
    }
    fn binding(&self) -> String {
        format!("{} {}", self.wire.id(), self.base)
    }
    fn endpoint(&self, key: Option<Key>) -> Arc<Endpoint> {
        Arc::new(Endpoint {
            base: self.base.clone(),
            key,
            patience: Duration::from_secs(30),
        })
    }
    fn account(&self, endpoint: Arc<Endpoint>) -> Account {
        Account {
            id: self.id.clone(),
            maker: self.name.clone().into(),
            wire: self.wire,
            endpoint,
            models: self.models.clone(),
        }
    }
    fn saved(&self) -> Value {
        let models=self.models.iter().map(|m|json!({"id":m.id,"name":m.name,"context_length":m.caps.context,"images":m.caps.images_in,"tools":m.caps.tools,"efforts":m.caps.efforts,"thinking":m.caps.thinking!=model::Thinking::None,"structured":m.caps.structured})).collect::<Vec<_>>();
        json!({"id":self.id,"name":self.name,"base":self.base,"protocol":self.wire.id(),"models":models,
            "authentication":match self.storage{Storage::None=>"none",Storage::Device=>"device",Storage::Session=>"session",Storage::Disconnected=>"disconnected"}})
    }
    fn read(value: &Value) -> Option<Self> {
        let id = value["id"].as_str()?;
        let digits = id.strip_prefix("source-")?;
        if digits.len() != 32 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let name = value["name"].as_str()?;
        if !clean(name, 60) {
            return None;
        }
        let wire = protocol(value["protocol"].as_str()?)?;
        let base = base_url(value["base"].as_str()?, wire).ok()?;
        let storage = match value["authentication"].as_str()? {
            "none" if wire.id() == "compat" => Storage::None,
            "session" => Storage::Session,
            "device" => Storage::Device,
            "disconnected" => Storage::Disconnected,
            _ => return None,
        };
        let models = restore_models(wire, value["models"].as_array()?);
        if models.is_empty() {
            return None;
        }
        Some(Self {
            id: id.to_owned(),
            name: name.to_owned(),
            base,
            wire,
            models,
            storage,
        })
    }
}
#[derive(Default)]
pub struct Connections {
    pub sources: Vec<Source>,
    pub preferred: Option<(String, String)>,
    pub light: Option<(String, String)>,
    pub image: Option<(String, String)>,
    pub(super) pending: Vec<(String, std::sync::Weak<http::Cancel>)>,
    checking: Option<(String, Storage)>,
    removing: std::collections::BTreeSet<String>,
    pub message: Option<&'static str>,
    pub(super) codex_login: Option<(Arc<http::Cancel>, Option<(u64, u64)>)>,
    locks: u64,
    pub(crate) catalog: u64,
}

impl Connections {
    pub fn saving(&self) -> bool {
        self.checking.is_some() || !self.removing.is_empty() || self.signing_in()
    }
    pub fn removing(&self, id: &str) -> bool {
        self.removing.contains(id)
    }
    fn checking(&self, id: &str) -> bool {
        self.checking.as_ref().is_some_and(|(key, _)| key == id)
    }
    pub fn signing_in(&self) -> bool {
        self.codex_login.is_some()
    }
    pub(super) fn saved(&self) -> Value {
        json!({"sources":self.sources.iter().filter(|s|s.wire.id()!=codex::ID).map(Source::saved).collect::<Vec<_>>(),"preferred":self.preferred,"light":self.light,"image":self.image})
    }
    fn read(value: &Value) -> Self {
        let mut connections = Self::default();
        for row in value["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_SOURCES)
        {
            if let Some(source) = Source::read(row)
                && !connections.sources.iter().any(|s| s.id == source.id)
            {
                connections.sources.push(source);
            }
        }
        if let (Some(id), Some(model)) = (
            value["preferred"][0].as_str(),
            value["preferred"][1].as_str(),
        ) && connections.sources.iter().any(|s| s.id == id)
            && clean(model, 200)
            && !model.contains(char::is_whitespace)
        {
            connections.preferred = Some((id.into(), model.into()));
        }
        for (purpose, key) in [
            (super::outputs::Purpose::Light, "light"),
            (super::outputs::Purpose::Image, "image"),
        ] {
            if let Some(id) = value[key][0].as_str()
                && let Some(model) = value[key][1].as_str()
            {
                let pair = (id.to_owned(), model.to_owned());
                if connections.supports(purpose, &pair) {
                    *connections.route_mut(purpose) = Some(pair);
                }
            }
        }
        connections
    }
}

pub struct Connect {
    pub name: String,
    pub protocol: String,
    pub base: String,
    pub model: String,
    pub key: Zeroizing<String>,
    pub keep_key: bool,
}

fn prepare(form: &Connect, existing: &Connections) -> Result<Source, &'static str> {
    let wire = protocol(&form.protocol).ok_or("Unknown model protocol.")?;
    let base = base_url(form.base.trim(), wire)?;
    let name = form.name.trim();
    if !clean(name, 60) {
        return Err("Choose a short connection name.");
    }
    let key = form.key.trim();
    if key.len() > 4096 || !key.bytes().all(|c| c.is_ascii_graphic()) {
        return Err("Check the API key for spaces or invalid characters.");
    }
    if key.is_empty() && wire.id() != "compat" {
        return Err("Enter the API key for this provider.");
    }
    if [name, form.base.trim(), form.model.trim()]
        .iter()
        .any(|value| http::contains_key(value, key))
    {
        return Err(
            "Keep the API key in the key field only. Connection names, URLs and model IDs are saved.",
        );
    }
    let storage = if key.is_empty() {
        Storage::None
    } else if form.keep_key {
        Storage::Device
    } else {
        Storage::Session
    };
    let old = existing
        .sources
        .iter()
        .find(|s| s.base == base && s.wire.id() == wire.id() && s.name.eq_ignore_ascii_case(name));
    if old.is_none() && existing.sources.len() >= MAX_SOURCES {
        return Err("Disconnect an unused provider first.");
    }
    if old.is_none()
        && existing
            .sources
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(name))
    {
        return Err("Choose a different name so you can tell these providers apart.");
    }
    let id = if let Some(source) = old {
        if source.storage == Storage::Disconnected {
            return Err("Finish removing the saved key before reconnecting.");
        }
        if source.storage == Storage::Device && storage != Storage::Device {
            return Err("Disconnect the saved key before changing authentication.");
        }
        source.id.clone()
    } else {
        let mut raw = [0u8; 16];
        getrandom::fill(&mut raw).map_err(|_| "Couldn’t create a connection.")?;
        let bytes = u128::from_be_bytes(raw);
        format!("source-{bytes:032x}")
    };
    let mut models = Vec::new();
    let model = form.model.trim();
    if !model.is_empty() {
        models = restore_models(wire, &[json!({"id":model})]);
        if models.is_empty() {
            return Err("Enter a supported model ID, or leave it blank to discover models.");
        }
    }
    Ok(Source {
        id,
        name: name.to_string(),
        base,
        wire,
        storage,
        models,
    })
}

impl Agents {
    pub fn connections(&self) -> &Connections {
        &self.tasks.personal
    }
    pub fn model_connected(&self, id: &str) -> bool {
        self.tasks.accounts.iter().any(|a| a.id == id)
    }

    pub(super) fn restore_connections(&mut self, saved: Option<&Value>, cx: &mut Context<Self>) {
        let Some(value) = saved else {
            return;
        };
        self.tasks.personal = Connections::read(value);
        #[cfg(all(feature = "codex-fixture", not(feature = "prod")))]
        if std::env::var("BROWSER_DRIVE").as_deref() == Ok("1")
            && std::env::var("BROWSER_CODEX_FIXTURE").as_deref() == Ok("1")
        {
            self.add_test_codex();
        }
        for source in self.tasks.personal.sources.clone() {
            match source.storage {
                Storage::Session | Storage::Disconnected => {}
                Storage::None => self
                    .tasks
                    .accounts
                    .push(source.account(source.endpoint(None))),
                Storage::Device => {
                    if private_test() {
                        continue;
                    }
                    let read = cx.read_credentials(&source.identifier());
                    cx.spawn(async move |agents, cx| {
                        let Some((binding, key)) = read.await.ok().flatten() else {
                            return;
                        };
                        let mut key = Zeroizing::new(key);
                        if binding != source.binding() {
                            return;
                        }
                        let Ok(key) = String::from_utf8(std::mem::take(&mut key)) else {
                            return;
                        };
                        if key.is_empty() {
                            return;
                        }
                        _ = agents.update(cx, |agents, cx| {
                            if !agents.model_connected(&source.id)
                                && !agents.connections().checking(&source.id)
                                && agents.connections().sources.iter().any(|s| {
                                    s.id == source.id
                                        && s.storage == Storage::Device
                                        && s.binding() == binding
                                })
                            {
                                agents
                                    .tasks
                                    .accounts
                                    .push(source.account(source.endpoint(Some(Key::new(key)))));
                                agents.tasks.personal.catalog =
                                    agents.tasks.personal.catalog.wrapping_add(1);
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
            }
        }
    }

    #[cfg(any(test, all(feature = "codex-fixture", not(feature = "prod"))))]
    pub(in crate::agents) fn add_test_codex(&mut self) -> std::sync::mpsc::Receiver<Value> {
        let (session, models, sent) = codex::fixture::stand();
        let source = Source {
            id: "fixture-codex".into(),
            name: "Test Codex".into(),
            base: "In-memory test".into(),
            wire: &codex::Codex,
            storage: Storage::Session,
            models,
        };
        self.tasks.personal.preferred = Some((source.id.clone(), source.models[0].id.clone()));
        self.tasks
            .accounts
            .push(source.account(source.endpoint(Some(Key::Codex(session)))));
        self.tasks.personal.sources.push(source);
        sent
    }

    pub fn prefer_model(&mut self, choice: Option<(String, String)>, cx: &mut Context<Self>) {
        if let Some((id, model)) = &choice
            && self.loop_road(id, Some(model)).is_none()
        {
            return;
        }
        self.tasks.personal.preferred = choice;
        self.save();
        cx.notify();
    }

    pub fn connect_model(
        &mut self,
        form: Connect,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.tasks.personal.saving() {
            return Err("A connection is still being checked.");
        }
        let mut source = prepare(&form, &self.tasks.personal)?;
        if source.storage == Storage::Device && private_test() {
            return Err("Use a session-only key in a test window.");
        }
        if self.model_connected(&source.id) {
            return Err(
                "Disconnect this model before replacing it or choose another connection name.",
            );
        }
        let key = form.key.trim();
        let endpoint = source.endpoint((!key.is_empty()).then(|| Key::new(key.to_string())));
        let manual = !source.models.is_empty();
        let local = http::local(&source.base);
        let listing = if manual {
            None
        } else {
            let endpoint = endpoint.clone();
            let wire = source.wire;
            Some(super::accounts::on_a_thread(move || {
                http::list(wire, &endpoint)
            }))
        };
        let state = &mut self.tasks.personal;
        state.checking = Some((source.id.clone(), source.storage));
        state.message = Some(if manual {
            "Adding model…"
        } else {
            "Checking available models…"
        });
        cx.notify();
        cx.spawn(async move |agents, cx| {
            let models = if let Some(listing) = listing {
                match listing.await {
                    Ok(Ok(listed)) => Ok(safe_models(listed)),
                    Ok(Err(failure)) => Err(listing_failure(failure, local)),
                    Err(_) => Err(
                        "Couldn’t list models. Check the URL and provider, or enter a model ID.",
                    ),
                }
            } else {
                Ok(std::mem::take(&mut source.models))
            };
            let active = agents
                .read_with(cx, |agents, _| {
                    agents.connections().checking(&source.id)
                        && !agents.connections().removing(&source.id)
                })
                .unwrap_or(false);
            let mut result = match models {
                Ok(items) if !items.is_empty() => {
                    source.models = items;
                    Ok(())
                }
                Ok(_) => {
                    Err("No compatible chat models were listed. Check the server and model ID.")
                }
                Err(why) => Err(why),
            };
            if active && result.is_ok() && source.storage == Storage::Device {
                let save = cx.update(|cx| {
                    cx.write_credentials(
                        &source.identifier(),
                        &source.binding(),
                        form.key.trim().as_bytes(),
                    )
                });
                if save.await.is_err() {
                    result = Err("The device couldn’t save the key. Try a session-only key.");
                }
            }
            _ = agents.update(cx, |agents, cx| {
                if !agents.connections().checking(&source.id) {
                    return;
                }
                agents.tasks.personal.checking = None;
                if agents.tasks.personal.removing.remove(&source.id) {
                    return agents.remove_connection(&source.id, cx);
                }
                self::connected(agents, result, source, endpoint, manual, cx);
            });
        })
        .detach();
        Ok(())
    }

    pub fn cancel_codex(&mut self) {
        if let Some((cancel, _)) = &self.tasks.personal.codex_login {
            cancel.cancel();
        }
    }
    pub fn lock_codex(&mut self, cx: &mut Context<Self>) {
        self.tasks.personal.locks = self.tasks.personal.locks.wrapping_add(1);
        self.cancel_codex();
        if let Some(source) = self
            .connections()
            .sources
            .iter()
            .find(|s| s.wire.id() == codex::ID)
        {
            self.disconnect_model(&source.id.clone(), cx);
        }
    }
    #[cfg(target_os = "macos")]
    pub fn connect_codex(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        if private_test() {
            return Err("Provider sign-in is disabled in automated windows.");
        }
        if self.connections().saving() || !self.threads() {
            return Err("Enable tasks and finish any pending connection first.");
        }
        if self.connections().sources.len() >= MAX_SOURCES
            || self
                .connections()
                .sources
                .iter()
                .any(|s| s.wire.id() == codex::ID || s.name.eq_ignore_ascii_case(codex::LABEL))
        {
            return Err("Disconnect the previous connection first.");
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| "Couldn’t open a session.")?;
        let id = format!("source-{:032x}", u128::from_be_bytes(bytes));
        let stop = Arc::new(http::Cancel::new(Duration::from_secs(30)));
        let cancel = stop.clone();
        let (page, show) = futures::channel::oneshot::channel();
        let loaded = super::accounts::on_a_thread(move || {
            let Some(program) = installed::program() else {
                return Err(
                    "Install a signed OpenAI Codex CLI in Homebrew or ~/.local and try again.",
                );
            };
            codex::Session::connect(&program,&cancel,move|url|page.send(url).is_ok()).map_err(|e|match e{
                model::Failure::Refused=>"ChatGPT didn’t complete sign-in. No connection was saved.",
                model::Failure::Withdrawn=>"This sign-in returned no available models.",
                _=>"Couldn’t start an isolated session. Check your connection and update Codex.",
            })
        });
        let state = &mut self.tasks.personal;
        state.codex_login = Some((stop.clone(), None));
        state.message = Some("Checking the installed Codex app server…");
        cx.notify();
        cx.spawn(async move |agents, cx| {
            if let Ok(url) = show.await
                && !stop.cancelled()
            {
                let opened = agents
                    .update(cx, |a, cx| {
                        if !a.threads() || stop.cancelled() {
                            return false;
                        }
                        let title = String::from("Sign in to ChatGPT");
                        let opened = super::sign_in::open_quietly(title.clone(), || {
                            a.browser.open_sign_in(&url, &title, cx)
                        });
                        let state = &mut a.tasks.personal;
                        if let Some((_, page)) = &mut state.codex_login {
                            *page = opened;
                        }
                        state.message = Some("Complete sign-in in the protected ChatGPT tab.");
                        cx.notify();
                        opened.is_some()
                    })
                    .unwrap_or(false);
                if !opened {
                    stop.cancel();
                }
            }
            let finished = loaded.await;
            _ = agents.update(cx, |a, cx| {
                let Some((_, page)) = a.tasks.personal.codex_login.take() else {
                    return;
                };
                if let Some((tab, window)) = page {
                    super::sign_in::set_quiet(tab, None);
                    a.browser.close_sign_in(tab, window, cx);
                }
                let result = if stop.cancelled() || !a.threads() {
                    Err("Sign-in cancelled.")
                } else {
                    finished.unwrap_or(Err("Couldn’t finish the connection."))
                };
                match result {
                    Ok((session, models)) => {
                        let models = safe_models(models);
                        if models.is_empty() {
                            a.tasks.personal.message = Some("No compatible models were found.");
                            cx.notify();
                            return;
                        }
                        let source = Source {
                            id,
                            name: codex::LABEL.into(),
                            base: "OpenAI · temporary Codex session".into(),
                            wire: &codex::Codex,
                            models,
                            storage: Storage::Session,
                        };
                        let endpoint = source.endpoint(Some(Key::Codex(session)));
                        connected(a, Ok(()), source, endpoint, false, cx);
                    }
                    Err(why) => {
                        a.tasks.personal.message = Some(why);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        Ok(())
    }

    pub fn disconnect_model(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.connections().removing(id) {
            return;
        }
        let Some(source) = self.connections().sources.iter().find(|s| s.id == id) else {
            return;
        };
        let checking = self.connections().checking(id);
        let device = matches!(source.storage, Storage::Device | Storage::Disconnected)
            || (checking && matches!(self.connections().checking, Some((_, Storage::Device))));
        self.disconnect_account(id, cx);
        if let Some(Key::Codex(session)) = self
            .tasks
            .accounts
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| a.endpoint.key.as_ref())
        {
            session.close();
        }
        self.tasks.accounts.retain(|a| a.id != id);
        self.tasks.personal.catalog = self.tasks.personal.catalog.wrapping_add(1);
        if device {
            if let Some(source) = self.tasks.personal.sources.iter_mut().find(|s| s.id == id) {
                source.storage = Storage::Disconnected;
            }
            self.save();
        }
        if checking {
            self.tasks.personal.removing.insert(id.to_owned());
            self.tasks.personal.message = Some("Disconnecting…");
            cx.notify();
            return;
        }
        self.remove_connection(id, cx);
    }

    fn remove_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.connections().sources.iter().find(|s| s.id == id) else {
            return;
        };
        if source.storage != Storage::Disconnected {
            return self.forget_connection(id, cx);
        }
        if private_test() {
            self.tasks.personal.message = Some("Saved keys are unavailable in test windows.");
            cx.notify();
            return;
        }
        let delete = cx.delete_credentials(&source.identifier());
        let id = id.to_owned();
        self.tasks.personal.removing.insert(id.clone());
        self.tasks.personal.message = Some("Removing the saved key…");
        cx.notify();
        cx.spawn(async move |agents, cx| {
            let removed = delete.await.is_ok();
            _ = agents.update(cx, |agents, cx| {
                agents.tasks.personal.removing.remove(&id);
                if removed {
                    agents.forget_connection(&id, cx);
                } else {
                    agents.tasks.personal.message =
                        Some("The model is disconnected. Retry to remove the saved key.");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn forget_connection(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tasks.personal.sources.retain(|s| s.id != id);
        for p in [
            &mut self.tasks.personal.light,
            &mut self.tasks.personal.image,
        ] {
            if p.as_ref().is_some_and(|(on, _)| on == id) {
                *p = None;
            }
        }
        if self
            .connections()
            .preferred
            .as_ref()
            .is_some_and(|(on, _)| on == id)
        {
            self.tasks.personal.preferred = None;
        }
        self.tasks.personal.message = Some("Disconnected.");
        self.save();
        cx.notify();
    }
}

fn listing_failure(failure: model::Failure, local: bool) -> &'static str {
    match failure {
        model::Failure::Refused => "The provider rejected the API key.",
        model::Failure::Unreachable if local => {
            "The local model server didn’t respond. Check its address and try again."
        }
        model::Failure::Limit(_) => "The provider is rate limiting this key. Try again later.",
        model::Failure::Credit => "The provider reported an account or spending limit.",
        _ => "Couldn’t list models. Check the URL and provider, or enter a model ID.",
    }
}

fn connected(
    agents: &mut Agents,
    result: Result<(), &'static str>,
    source: Source,
    endpoint: Arc<Endpoint>,
    manual: bool,
    cx: &mut Context<Agents>,
) {
    if let Err(why) = result {
        agents.tasks.personal.message = Some(why);
        cx.notify();
        return;
    }
    let id = &source.id;
    agents.tasks.accounts.retain(|a| a.id != *id);
    agents.tasks.accounts.push(source.account(endpoint));
    let state = &mut agents.tasks.personal;
    state.catalog = state.catalog.wrapping_add(1);
    state.sources.retain(|s| s.id != *id);
    if state.preferred.is_none() && state.sources.is_empty() {
        state.preferred = Some((id.clone(), source.models[0].id.clone()));
    }
    state.sources.push(source);
    state.message = Some(if manual {
        "Model added. Its first request will test the connection."
    } else {
        "Connected. Choose a default model below."
    });
    agents.save();
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_capabilities_survive_restart_without_broadening_the_offering() {
        for (wire, listing) in [
            (
                "anthropic",
                json!({"data":[
                    {"id":"claude-opus-4-7","display_name":"Custom","max_input_tokens":8192,"capabilities":{
                        "structured_outputs":{"supported":true},"effort":{"medium":{"supported":true},"high":{"supported":false}}
                    }},
                    {"id":"claude-opus-4-8","display_name":"Plain","capabilities":{}}
                ]}),
            ),
            (
                "gemini",
                json!({"models":[
                    {"name":"models/gemini-3-pro","displayName":"Pro","inputTokenLimit":12345,"supportedGenerationMethods":["generateContent"],"thinking":true},
                    {"name":"models/gemini-3-mini","displayName":"Mini","supportedGenerationMethods":["generateContent"],"thinking":false}
                ]}),
            ),
            ("openai", json!({"data":[{"id":"gpt-5"}]})),
        ] {
            let wire = protocol(wire).unwrap();
            let mut source = Source {
                name: "Test".into(),
                id: format!("source-{}", "5".repeat(32)),
                base: wire.home().unwrap().into(),
                storage: Storage::Session,
                models: wire.models(&listing),
                wire,
            };
            assert!(!source.models.is_empty());
            if wire.id() == "openai" {
                source.models[0].caps.efforts = vec!["low".into()];
            }
            let saved = source.saved();
            let after = Source::read(&saved).unwrap();
            assert_eq!(source.models, after.models, "{}", wire.id());
            let mut legacy = saved;
            legacy["models"][0]
                .as_object_mut()
                .unwrap()
                .remove("efforts");
            assert!(
                Source::read(&legacy).unwrap().models[0]
                    .caps
                    .efforts
                    .is_empty()
            );
        }
    }

    #[test]
    fn restore_keeps_explicit_effort_levels_and_a_retired_preference() {
        let id = format!("source-{}", "3".repeat(32));
        let input = json!({
            "sources":[{"id":id, "name":"Test", "protocol":"compat",
                "base":"http://127.0.0.1:8081/v1", "authentication":"none",
                "models":[
                    {"id":"a","tools":false,"efforts":["xhigh","low","unlisted","low"]},
                    {"id":"b","tools":true,"efforts":["medium"]},
                    {"id":"plain"}
                ]}],
            "preferred":[id, "removed"]
        });
        let saved = Connections::read(&input).saved();
        let read = Connections::read(&saved);
        assert_eq!(read.preferred, Some((id, "removed".into())));
        let models = &read.sources[0].models;
        assert_eq!(models[0].caps.efforts, ["low", "xhigh"]);
        assert!(!models[0].caps.tools);
        assert_eq!(models[1].caps.efforts, ["medium"]);
        assert!(models[1].caps.tools);
        assert!(models[2].caps.efforts.is_empty());
        assert!(models[2].caps.tools);
    }

    #[test]
    fn restrict_endpoints() {
        let wire = protocol("compat").unwrap();
        for url in [
            "http://172.16.0.1",
            "http://127.0.0.1.example.org",
            "ftp://127.0.0.1",
            "file:///tmp/test",
            "http://localhost:9@bad.org",
            "https://u:pw@test",
            "https://a.com?token=key",
            "https://foo/#hi",
            "https://x/\nhi",
        ] {
            assert!(base_url(url, wire).is_err(), "{url}");
        }
        assert_eq!(
            base_url("http://localhost:11434/v1/", wire).unwrap(),
            "http://127.0.0.1:11434/v1"
        );
        assert!(base_url("http://[::1]:3133/v1", wire).is_ok());
        assert!(base_url("https://my.server.test/v1", wire).is_ok());
        assert!(base_url("https://other.example", protocol("openai").unwrap()).is_err());
    }
    #[test]
    fn a_local_listing_failure_says_the_server_is_off() {
        assert!(
            listing_failure(model::Failure::Unreachable, true)
                .contains("local model server didn’t respond")
        );
        assert!(
            listing_failure(model::Failure::Unreachable, false).starts_with("Couldn’t list models")
        );
        assert!(listing_failure(model::Failure::Limit(Some(1)), true).contains("rate limiting"));
    }
    #[test]
    fn a_connection_cannot_repeat_its_key_in_saved_metadata() {
        for field in 0..3 {
            let mut input = Connect {
                name: "Studio".into(),
                protocol: "compat".into(),
                base: "http://127.0.0.1:1234/v1".into(),
                model: "workshop".into(),
                key: Zeroizing::new("FAKE_TEST_KEY".into()),
                keep_key: false,
            };
            let destination = match field {
                0 => &mut input.name,
                1 => &mut input.base,
                _ => &mut input.model,
            };
            destination.push_str("/FAKE_TEST_KEY");
            let error = prepare(&input, &Connections::default()).err().unwrap();
            assert!(error.contains("key field"));
            assert!(!error.contains(&*input.key));
        }
    }

    #[test]
    fn never_persist_keys_or_redirect_native_protocols() {
        for &(name, wire, base, model) in &[
            ("Local", "compat", "http://127.0.0.1:1234/v1", "workshop"),
            ("OpenAI", "openai", "https://api.openai.com", "gpt-4o"),
            (
                "Gemini",
                "gemini",
                "https://generativelanguage.googleapis.com",
                "gemini-2.5-pro",
            ),
            (
                "Anthropic",
                "anthropic",
                "https://api.anthropic.com",
                "claude-sonnet-4-5",
            ),
        ] {
            let input = Connect {
                name: name.into(),
                protocol: wire.into(),
                base: base.into(),
                model: model.into(),
                key: Zeroizing::new("FAKE_TEST_KEY".into()),
                keep_key: true,
            };
            let source = prepare(&input, &Connections::default()).unwrap();
            let json = source.saved();
            assert!(!json.to_string().contains("FAKE_TEST_KEY"));
            let read = Source::read(&json).unwrap();
            assert_eq!(read.id, source.id);
            assert_eq!(read.models[0].id, model);
        }
    }
}
