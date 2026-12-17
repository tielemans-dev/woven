use super::tls;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr};

pub const PAIR_SECONDS: u64 = 3600;
pub(super) const CLOCK_SKEW: u64 = 300;
pub const SESSION_SECONDS: u64 = 8 * 3600;
const REQUEST: &str = "woven-pair-1.";
const ANSWER: &str = "woven-host-1.";
const INVALID: &str = "Use the complete pairing text from the other device.";
pub(super) const EXPIRED: &str =
    "This request has expired. Start a new pairing on the other device.";

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn private_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            v.is_loopback()
                || v.is_private()
                || (v.octets()[0] == 100 && (64..=127).contains(&v.octets()[1]))
        }
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00,
    }
}

pub(super) fn simple_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Assistant,
    Worker,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    Owner,
    Member,
    Status,
}
impl Role {
    pub fn guide(self) -> &'static str {
        match self {
            Role::Owner => crate::local::Scope::Tasks.guide(),
            Role::Member => {
                "Temporary text-only tasks. Use one key per prompt. Woven reviews prompts, changes and every result read. This role cannot archive or delete tasks."
            }
            Role::Status => {
                "Only the state of this sender’s tasks is available. You cannot start, change or read their contents."
            }
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Owner => "Owner",
            Self::Member => "Member",
            Self::Status => "Status only",
        }
    }
    pub fn allows(self, tool: &str) -> bool {
        if tool == super::message::TOOL {
            return self != Self::Status;
        }
        if !crate::local::Scope::Tasks.allows(tool) {
            return false;
        }
        match self {
            Self::Owner => true,
            Self::Member => !matches!(tool, "task_archive" | "task_delete"),
            Self::Status => matches!(tool, "guide" | "task_status" | "task_list" | "task_wait"),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub name: String,
    pub address: SocketAddr,
    pub purpose: Purpose,
    pub until: u64,
    pub(super) pin: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    request: String,
    pin: String,
}

pub(super) fn encode(prefix: &str, value: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(value).expect("pairing fields serialize");
    format!("{prefix}{}", BASE64.encode(bytes))
}

pub(super) fn decode<T: DeserializeOwned + Serialize>(prefix: &str, text: &str) -> Option<T> {
    let text = text.trim();
    if text.len() > 1536 {
        return None;
    }
    let bytes = BASE64.decode(text.strip_prefix(prefix)?).ok()?;
    let value: T = serde_json::from_slice(&bytes).ok()?;
    (encode(prefix, &value) == text).then_some(value)
}

impl Offer {
    pub(super) fn new(
        name: String,
        address: SocketAddr,
        purpose: Purpose,
        identity: &tls::Identity,
    ) -> Self {
        Self {
            name,
            address,
            purpose,
            pin: identity.pin(),
            until: now().saturating_add(PAIR_SECONDS),
        }
    }
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let offer: Self = decode(REQUEST, text).ok_or(INVALID)?;
        offer.validate(now())?;
        Ok(offer)
    }
    pub(super) fn validate(&self, at: u64) -> Result<(), &'static str> {
        if self.until <= at || self.until > at.saturating_add(PAIR_SECONDS + CLOCK_SKEW) {
            return Err(EXPIRED);
        }
        if !simple_name(&self.name) || !tls::valid_pin(&self.pin) {
            return Err(INVALID);
        }
        if self.address.port() == 0
            || !private_address(self.address.ip())
            || matches!(self.address,SocketAddr::V6(v) if v.scope_id()!=0 || v.flowinfo()!=0)
        {
            return Err("Use a private network address or a loopback address with a port.");
        }
        Ok(())
    }
    pub fn invitation(&self) -> String {
        encode(REQUEST, self)
    }
    pub fn id(&self) -> String {
        format!("{:x}", Sha256::digest(self.invitation()))
    }
    pub(super) fn verification(&self, answer: &str) -> String {
        let hex = format!(
            "{:x}",
            Sha256::digest(format!("woven-verify-v1/{}/{}", self.id(), answer.trim()))
        );
        (0..32)
            .step_by(4)
            .map(|i| &hex[i..i + 4])
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub(super) fn client_pin(&self, answer: &str) -> Result<String, &'static str> {
        self.validate(now())?;
        let answer: Answer = decode(ANSWER, answer).ok_or(INVALID)?;
        if answer.request != self.id() || !tls::valid_pin(&answer.pin) || answer.pin == self.pin {
            return Err(INVALID);
        }
        Ok(answer.pin)
    }
}

#[derive(Clone)]
pub struct Pairing {
    pub offer: Offer,
    pub(super) identity: tls::Identity,
}

impl Pairing {
    pub fn prepare(text: &str) -> Result<Self, &'static str> {
        let offer = Offer::parse(text)?;
        let identity = tls::Identity::generate()
            .map_err(|_| "Couldn’t create a temporary identity. Try again.")?;
        Ok(Self { offer, identity })
    }
    pub fn verification(&self) -> String {
        self.offer.verification(&self.answer())
    }
    pub fn answer(&self) -> String {
        encode(
            ANSWER,
            &Answer {
                request: self.offer.id(),
                pin: self.identity.pin(),
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_pairing_text_is_canonical_private_and_lasts_one_hour() {
        let key = tls::Identity::generate().unwrap();
        let mut offer = Offer::new(
            "Laptop".into(),
            "127.0.0.1:2345".parse().unwrap(),
            Purpose::Assistant,
            &key,
        );
        let until = offer.until;
        let incoming = Pairing::prepare(&offer.invitation()).unwrap();
        assert_eq!(
            offer.client_pin(&incoming.answer()).unwrap(),
            incoming.identity.pin()
        );
        assert_eq!(incoming.offer.id(), offer.id());
        assert!(offer.validate(until - PAIR_SECONDS).is_ok());
        assert_eq!(offer.validate(until), Err(EXPIRED));
        assert!(offer.validate(until - PAIR_SECONDS - 10).is_ok());
        assert_eq!(
            offer.validate(until - PAIR_SECONDS - CLOCK_SKEW - 1),
            Err(EXPIRED)
        );
        assert!(Offer::parse(&(offer.invitation() + "a")).is_err());
        assert!(Offer::parse(&incoming.answer()).is_err());
        offer.name = "Other".into();
        assert!(offer.client_pin(&incoming.answer()).is_err());
        offer.name = "../Laptop".into();
        assert!(Offer::parse(&offer.invitation()).is_err());
        for address in [
            "0.0.0.0",
            "203.0.113.1",
            "169.254.169.254",
            "224.0.0.1",
            "::",
            "::ffff:127.0.0.1",
            "fe80::1",
            "ff02::1",
        ] {
            assert!(!private_address(address.parse().unwrap()), "{address}");
        }
        for address in [
            "10.1.1.5",
            "172.29.2.3",
            "192.168.32.2",
            "100.73.1.1",
            "127.0.0.1",
            "fd01::1",
            "::1",
        ] {
            assert!(private_address(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn no_role_can_request_browser_or_memory_access() {
        for role in [Role::Owner, Role::Member, Role::Status] {
            for op in [
                "open_tab",
                "memory_list",
                "routine_fire",
                "history_read",
                "read_file",
                "click",
            ] {
                assert!(!role.allows(op));
            }
            assert!(role.allows("task_status"));
        }
        assert!(!Role::Member.allows("task_delete"));
        assert!(!Role::Status.allows("task_read"));
        assert!(!Role::Status.allows("task_submit"));
    }
}
