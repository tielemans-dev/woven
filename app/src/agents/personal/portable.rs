use super::{Connections, PRESETS, Source, codex};
use crate::agents::Agents;
use crate::local_store::{Secret, Store};
use gpui::Context;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub type Error = &'static str;
type Target = (String, String);

const BINDING: &str = crate::product::format_id::MODELS;
pub const EXTENSION: &str = "wovenmodels";
const FORMAT: u32 = 1;
const MAX_FILE: u64 = 16 * 1024;
const MAX_MODEL: usize = 200;
const LOCAL: &str = "local";

const BAD: Error = "This model choices file isn’t supported. Nothing changed.";
const OPEN: Error = "Check the passphrase and file. Nothing changed.";
const SAVE: Error =
    "Choose a new .wovenmodels file in a writable folder. Existing files are never replaced.";
const NOTHING: Error =
    "Nothing to export. Choose a Chat, Light or Image model from a supported provider first.";
pub const CHANGED: Error =
    "Your model connections or choices changed. Nothing was applied. Check the file again.";
const TASKS: Error = "Enable tasks before importing model choices.";
const BUSY: Error = "Wait for the connection to finish.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Chat,
    Light,
    Image,
}
impl Role {
    pub const ALL: [Role; 3] = [Role::Chat, Role::Light, Role::Image];
    pub fn name(self) -> &'static str {
        match self {
            Role::Chat => "Chat",
            Role::Light => "Light",
            Role::Image => "Image",
        }
    }
    fn purpose(self) -> Option<crate::agents::outputs::Purpose> {
        use crate::agents::outputs::Purpose;
        match self {
            Role::Chat => None,
            Role::Light => Some(Purpose::Light),
            Role::Image => Some(Purpose::Image),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub role: Role,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    format: u32,
    choices: Vec<Choice>,
}

fn identity(source: &Source) -> Option<&'static str> {
    let wire = source.wire.id();
    if wire == codex::ID {
        return None;
    }
    if wire != "compat" {
        return crate::agents::model::MAKERS
            .iter()
            .find(|w| w.id() == wire && w.home() == Some(source.base.as_str()))
            .map(|w| w.id());
    }
    if let Some(&(name, _, _)) = PRESETS.iter().find(|(_, kind, base)| {
        *kind == "compat" && base.starts_with("https://") && *base == source.base
    }) {
        return hosted().find(|(_, label)| *label == name).map(|(id, _)| id);
    }
    local(&source.base).then_some(LOCAL)
}
fn local(base: &str) -> bool {
    url::Url::parse(base).ok().is_some_and(|url| {
        url.scheme() == "http"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && matches!(url.path(), "" | "/" | "/v1")
            && match url.host() {
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                _ => false,
            }
    })
}
fn hosted() -> impl Iterator<Item = (&'static str, &'static str)> {
    [
        ("openrouter", "OpenRouter"),
        ("groq", "Groq"),
        ("mistral", "Mistral"),
        ("deepseek", "DeepSeek"),
        ("xai", "xAI"),
    ]
    .into_iter()
}
pub fn provider_label(id: &str) -> &'static str {
    match id {
        LOCAL => "Local server",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Gemini",
        _ => hosted()
            .find(|(key, _)| *key == id)
            .map_or("Unknown provider", |(_, label)| label),
    }
}
fn known(id: &str) -> bool {
    provider_label(id) != "Unknown provider"
}
fn valid_model(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_MODEL
        && !id.starts_with(['/', '.'])
        && !id.contains(":/")
        && !id.contains("..")
        && !id.starts_with("source-")
        && !crate::agents::library::knowledge::sensitive_note(id)
        && crate::agents::request::hide_secrets(id, false).1 == 0
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/".contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    bundle: Bundle,
    pub included: Vec<(Role, &'static str, String)>,
    pub skipped: Vec<(Role, &'static str)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Endpoint {
    id: String,
    name: String,
    base: String,
    protocol: &'static str,
    listed: Vec<super::Listed>,
    connected: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Live {
    roles: [Option<Target>; 3],
    sources: Vec<Endpoint>,
    threads: bool,
    locks: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Change {
        target: Target,
        from: Option<String>,
        to: String,
    },
    Same,
    Connect,
    Reconnect(String),
    Missing(String),
    Ambiguous,
}
impl Outcome {
    pub fn note(&self) -> String {
        match self {
            Outcome::Change {
                from: Some(from),
                to,
                ..
            } => format!("Will change from {from} to {to}"),
            Outcome::Change { from: None, to, .. } => format!("Will use {to}"),
            Outcome::Same => "Already set here".into(),
            Outcome::Connect => "Needs setup · connect this provider on this device first".into(),
            Outcome::Reconnect(name) => {
                format!("Needs setup · reconnect {name} on this device first")
            }
            Outcome::Missing(name) => format!("Needs setup · {name} doesn’t list this model here"),
            Outcome::Ambiguous => {
                "Skipped · more than one connection matches. Choose it by hand.".into()
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub role: Role,
    pub provider: &'static str,
    pub model: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub rows: Vec<Row>,
    live: Live,
}
impl Plan {
    pub fn changes(&self) -> usize {
        self.rows
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Change { .. }))
            .count()
    }
}

#[derive(Clone, Debug)]
pub struct Undo {
    previous: [Option<Target>; 3],
    live: Live,
}

fn slot(c: &Connections, role: Role) -> &Option<Target> {
    match role {
        Role::Chat => &c.preferred,
        Role::Light => &c.light,
        Role::Image => &c.image,
    }
}
fn slot_mut(c: &mut Connections, role: Role) -> &mut Option<Target> {
    match role {
        Role::Chat => &mut c.preferred,
        Role::Light => &mut c.light,
        Role::Image => &mut c.image,
    }
}
fn label(c: &Connections, target: &Target) -> String {
    c.named(target)
        .map_or_else(|| target.1.clone(), |r| r.label())
}

impl Connections {
    fn outgoing(&self) -> Result<Outgoing, Error> {
        let mut out = Outgoing {
            bundle: Bundle {
                format: FORMAT,
                choices: Vec::new(),
            },
            included: Vec::new(),
            skipped: Vec::new(),
        };
        for role in Role::ALL {
            let Some((id, model)) = slot(self, role) else {
                continue;
            };
            let Some(source) = self.sources.iter().find(|s| s.id == *id) else {
                continue;
            };
            match identity(source) {
                Some(provider) if valid_model(model) => {
                    out.included
                        .push((role, provider_label(provider), model.clone()));
                    out.bundle.choices.push(Choice {
                        role,
                        provider: provider.into(),
                        model: model.clone(),
                    });
                }
                Some(_) => out
                    .skipped
                    .push((role, "The model ID isn’t safe to include.")),
                None => out.skipped.push((
                    role,
                    if source.wire.id() == codex::ID {
                        "Temporary sign-ins aren’t moved. Sign in on each device."
                    } else {
                        "Custom server addresses stay on this device."
                    },
                )),
            }
        }
        if out.bundle.choices.is_empty() {
            return Err(NOTHING);
        }
        check(&out.bundle)?;
        Ok(out)
    }
}

pub(in crate::agents) fn check(bundle: &Bundle) -> Result<(), Error> {
    let mut roles = Vec::new();
    if bundle.format != FORMAT
        || bundle.choices.is_empty()
        || bundle.choices.len() > Role::ALL.len()
    {
        return Err(BAD);
    }
    for c in &bundle.choices {
        if roles.contains(&c.role) || !known(&c.provider) || !valid_model(&c.model) {
            return Err(BAD);
        }
        if c.role == Role::Image
            && !matches!(c.provider.as_str(), "openai" | LOCAL)
            && hosted().all(|(id, _)| id != c.provider)
        {
            return Err(BAD);
        }
        roles.push(c.role);
    }
    Ok(())
}

fn bind(
    c: &Connections,
    bundle: &Bundle,
    connected: &dyn Fn(&str) -> bool,
    chat: &dyn Fn(&Target) -> bool,
) -> Vec<Row> {
    bundle
        .choices
        .iter()
        .map(|choice| {
            let model = &choice.model;
            let matching = c
                .sources
                .iter()
                .filter(|s| identity(s) == Some(choice.provider.as_str()))
                .collect::<Vec<_>>();
            let usable = matching
                .iter()
                .filter(|s| {
                    s.models.iter().any(|m| m.id == *model)
                        || slot(c, choice.role)
                            .as_ref()
                            .is_some_and(|(source, picked)| s.id == *source && picked == model)
                })
                .collect::<Vec<_>>();
            let outcome = match (matching.as_slice(), usable.as_slice()) {
                ([], _) => Outcome::Connect,
                (_, []) => Outcome::Missing(matching[0].name.clone()),
                (_, [one]) => {
                    let target = (one.id.clone(), model.clone());
                    if !connected(&one.id) {
                        Outcome::Reconnect(one.name.clone())
                    } else if slot(c, choice.role).as_ref() == Some(&target) {
                        Outcome::Same
                    } else if !match choice.role.purpose() {
                        None => chat(&target),
                        Some(purpose) => c.supports(purpose, &target),
                    } {
                        Outcome::Missing(one.name.clone())
                    } else {
                        Outcome::Change {
                            from: slot(c, choice.role).as_ref().map(|t| label(c, t)),
                            to: label(c, &target),
                            target,
                        }
                    }
                }
                _ => Outcome::Ambiguous,
            };
            Row {
                role: choice.role,
                provider: provider_label(&choice.provider),
                model: model.clone(),
                outcome,
            }
        })
        .collect()
}

fn valid_file(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(EXTENSION))
}
pub struct Encrypted {
    path: PathBuf,
    bytes: Vec<u8>,
}
pub fn encrypt(path: PathBuf, out: Outgoing, pass: Secret) -> Result<Encrypted, Error> {
    if !valid_file(&path) || path.symlink_metadata().is_ok() {
        return Err(SAVE);
    }
    let (store, _) = Store::open::<Bundle>(path.clone(), BINDING.into(), pass, true, None)?;
    let bytes = store.seal(&out.bundle)?;
    Ok(Encrypted { path, bytes })
}
impl Encrypted {
    pub fn write(self) -> Result<(), Error> {
        let Encrypted { path, bytes } = self;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|_| SAVE)?;
        std::io::Write::write_all(&mut file, &bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "The file may be incomplete. Choose a new file and check free space.")
    }
}
pub fn open(path: PathBuf, pass: Secret) -> Result<Bundle, Error> {
    if !valid_file(&path) {
        return Err(BAD);
    }
    let meta = path.symlink_metadata().map_err(|_| OPEN)?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(BAD);
    }
    let bundle = Store::open::<Bundle>(path, BINDING.into(), pass, false, None)
        .map(|(_, b)| b)
        .map_err(|_| OPEN)?;
    check(&bundle)?;
    Ok(bundle)
}

impl Agents {
    fn portable_live(&self) -> Live {
        let c = self.connections();
        Live {
            roles: Role::ALL.map(|r| slot(c, r).clone()),
            sources: c
                .sources
                .iter()
                .map(|s| Endpoint {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    base: s.base.clone(),
                    protocol: s.wire.id(),
                    listed: s.models.clone(),
                    connected: self.model_connected(&s.id),
                })
                .collect(),
            threads: self.threads(),
            locks: c.locks,
        }
    }
    pub fn model_transfer_epoch(&self) -> u64 {
        self.connections().locks
    }

    pub fn model_outgoing(&self) -> Result<Outgoing, Error> {
        if self.connections().saving() {
            return Err(BUSY);
        }
        self.connections().outgoing()
    }

    pub fn model_incoming(&self, bundle: &Bundle) -> Result<Plan, Error> {
        check(bundle)?;
        if !self.threads() {
            return Err(TASKS);
        }
        if self.connections().saving() {
            return Err(BUSY);
        }
        let c = self.connections();
        let rows = bind(c, bundle, &|id| self.model_connected(id), &|t| {
            self.loop_road(&t.0, Some(&t.1)).is_some()
        });
        Ok(Plan {
            rows,
            live: self.portable_live(),
        })
    }

    pub fn apply_model_plan(&mut self, plan: &Plan, cx: &mut Context<Self>) -> Result<Undo, Error> {
        if self.portable_live() != plan.live || self.connections().saving() {
            return Err(CHANGED);
        }
        if plan.changes() == 0 {
            return Err("Nothing to apply.");
        }
        let previous = plan.live.roles.clone();
        for row in &plan.rows {
            if let Outcome::Change { target, .. } = &row.outcome {
                *slot_mut(&mut self.tasks.personal, row.role) = Some(target.clone());
            }
        }
        self.save();
        cx.notify();
        Ok(Undo {
            previous,
            live: self.portable_live(),
        })
    }

    pub fn undo_model_plan(&mut self, undo: &Undo, cx: &mut Context<Self>) -> Result<(), Error> {
        if self.portable_live() != undo.live || self.connections().saving() {
            return Err(
                "Your model choices changed since import. Undo isn’t available. Change them in Models.",
            );
        }
        for (role, value) in Role::ALL.into_iter().zip(undo.previous.iter()) {
            *slot_mut(&mut self.tasks.personal, role) = value.clone();
        }
        self.save();
        cx.notify();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
