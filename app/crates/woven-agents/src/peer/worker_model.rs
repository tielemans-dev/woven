use std::time::Duration;

use crate::model::compat::Compat;
use crate::model::http::{self, Cancel, Endpoint};
use crate::model::{Delta, Failure, Item, Part, Request, Stop, Wire};

const PROBE: Duration = Duration::from_secs(2);
const LISTING: u64 = 1024 * 1024;
const MODEL: usize = 128;
const BASE: usize = 64;
pub(super) const INPUT: usize = 32 * 1024;
pub(super) const OUTPUT: usize = 64 * 1024;
const MAX_OUT: u32 = 4096;

pub fn output_budget(context: u32, instructions: &str, prompt: &str) -> Option<u32> {
    let used = u32::try_from(instructions.len().checked_add(prompt.len())?).ok()?;
    let remaining = context.checked_sub(used)?.checked_sub(64)?;
    (context >= 1024 && remaining >= 64).then(|| MAX_OUT.min(context / 4).min(remaining))
}

const ADDRESS: &str = "The local model address isn't allowed.";
const NAME: &str = "The local model name isn't allowed.";
const TEXT: &str = "The request text isn't allowed.";
const STOPPED: &str = "The local model was stopped.";
const SILENT: &str = "The local model didn't answer.";
const MISSING: &str = "The local model isn't available.";
const TOOLS: &str = "The local model asked for a tool.";
const LONG: &str = "The local model's answer is too long.";
const UNSAFE: &str = "The local model's answer isn't allowed.";

#[derive(Clone)]
pub struct LocalModel {
    base: String,
    model: String,
}

impl LocalModel {
    pub fn new(base: &str, model: &str) -> Result<Self, &'static str> {
        let base = canonical(base).ok_or(ADDRESS)?;
        if !named(model) {
            return Err(NAME);
        }
        Ok(Self {
            base,
            model: model.to_owned(),
        })
    }

    pub fn name(&self) -> &str {
        &self.model
    }

    pub fn cancel(&self, patience: Duration) -> Cancel {
        Cancel::for_server(patience, &self.base)
    }

    pub fn available(&self) -> Option<u32> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(PROBE))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        let response = agent
            .get(format!("{}{}", self.base, Compat.listing()))
            .call()
            .ok()?;
        if response.status().as_u16() != 200 {
            return None;
        }
        let bytes = response
            .into_body()
            .into_with_config()
            .limit(LISTING)
            .read_to_vec()
            .ok()?;
        let listing = serde_json::from_slice(&bytes).ok()?;
        let listed = Compat.models(&listing);
        listed
            .into_iter()
            .find(|listed| listed.id == self.model)
            .map(|listed| listed.caps.context)
    }

    pub fn run(
        &self,
        instructions: &str,
        prompt: &str,
        context: u32,
        patience: Duration,
        cancel: &Cancel,
    ) -> Result<String, &'static str> {
        if !clean(instructions, INPUT) || prompt.is_empty() || !clean(prompt, INPUT) {
            return Err(TEXT);
        }
        if !cancel.direct() {
            return Err(ADDRESS);
        }
        let request = Request {
            instructions: instructions.to_owned(),
            items: vec![Item::User(vec![Part::Text(prompt.to_owned())])],
            tools: Vec::new(),
            effort: None,
            schema: None,
            thinking: false,
            max_out: output_budget(context, instructions, prompt).ok_or(TEXT)?,
            calls: false,
        };
        let endpoint = Endpoint {
            base: self.base.clone(),
            key: None,
            patience,
        };
        let mut reply = Reply::default();
        let sent = http::once_local(
            &Compat,
            &endpoint,
            &self.model,
            &request,
            cancel,
            &mut |delta| {
                if let Some(failure) = reply.take(delta) {
                    reply.failure.get_or_insert(failure);
                    cancel.cancel();
                }
            },
        );
        if let Some(failure) = reply.failure {
            return Err(failure);
        }
        if cancel.cancelled() {
            return Err(STOPPED);
        }
        match sent {
            Ok(()) => {}
            Err(Failure::Withdrawn) => return Err(MISSING),
            Err(_) => return Err(SILENT),
        }
        if !reply.done {
            return Err(SILENT);
        }
        if reply.text.trim().is_empty() || !clean(&reply.text, OUTPUT) {
            return Err(UNSAFE);
        }
        Ok(reply.text)
    }
}

#[derive(Default)]
struct Reply {
    text: String,
    done: bool,
    failure: Option<&'static str>,
}

impl Reply {
    fn take(&mut self, delta: Delta) -> Option<&'static str> {
        if self.done {
            return Some(SILENT);
        }
        match delta {
            Delta::Text(text) => {
                if self.text.len() + text.len() > OUTPUT {
                    return Some(LONG);
                }
                self.text.push_str(&text);
                None
            }
            Delta::Thinking(_) | Delta::Signed(_) | Delta::Usage { .. } => None,
            Delta::Call { .. } | Delta::Ended(Stop::Calls) => Some(TOOLS),
            Delta::Ended(Stop::Length) => Some(LONG),
            Delta::Ended(Stop::Done) => {
                self.done = true;
                None
            }
            Delta::Failed(Failure::Withdrawn) => Some(MISSING),
            Delta::Failed(_) => Some(SILENT),
        }
    }
}

fn canonical(base: &str) -> Option<String> {
    if base.len() > BASE {
        return None;
    }
    let rest = base.strip_prefix("http://")?;
    let (place, path) = rest.split_once('/')?;
    if path != "v1" && path != "v1/" {
        return None;
    }
    let (host, port) = place.rsplit_once(':')?;
    let host = match host {
        "127.0.0.1" | "localhost" => "127.0.0.1",
        "[::1]" => "[::1]",
        _ => return None,
    };
    let number: u16 = port.parse().ok()?;
    if number == 0 || number.to_string() != port {
        return None;
    }
    let canonical = format!("http://{host}:{number}/v1");
    let url = url::Url::parse(&canonical).ok()?;
    let loopback = match url.host()? {
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
        url::Host::Domain(_) => false,
    };
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    (loopback && plain && url.port() == Some(number) && url.path() == "/v1").then_some(canonical)
}

pub(super) fn named(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= MODEL
        && model
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:/@+".contains(&byte))
}

pub(super) fn clean(text: &str, limit: usize) -> bool {
    text.len() <= limit && text.chars().all(visible)
}

fn visible(c: char) -> bool {
    if matches!(c, '\n' | '\r' | '\t') {
        return true;
    }
    !c.is_control()
        && !matches!(c as u32,
            0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F
            | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFEFF | 0xFFA0
            | 0xFFF0..=0xFFFB | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF
            | 0xFDD0..=0xFDEF)
        && (c as u32) & 0xFFFE != 0xFFFE
}

#[cfg(test)]
mod tests;
