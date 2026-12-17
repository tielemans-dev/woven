use super::pairing::simple_name;
use crate::local::jobs::MAX_TEXT;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const TOOL: &str = "channel_message";
pub const MAX_PACKET: u64 = 112 * 1024;
pub const GUIDE: &str = "Send a human message for the paired sender. Use a unique delivery id in each thread. Direct messages need no mention. Start group messages with @ followed by the bot name and a space. Mark automated messages as bot to ignore them. Set follow_up to queue for a later reply or steer (default) to change direction. Attach inline .txt or .md text only, 8 KiB each and 16 KiB total with the prompt. Use /status, /model, /effort, /usage, /sessions, /new and /stop. Each model send and answer read requires the host’s approval. Read answers with task_read.";

pub fn tool() -> Value {
    let name = json!({"type":"string","pattern":"^[A-Za-z0-9][A-Za-z0-9_-]{0,31}$"});
    json!({"name":TOOL,"description":GUIDE,
        "inputSchema":{"type":"object","additionalProperties":false,
          "required":["bot","sender","thread","id","kind","author","text"],
          "properties":{
            "bot":name,"sender":name,"thread":name,"id":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,64}$"},
            "kind":{"enum":["direct","group"]},"author":{"enum":["human","bot"]},
            "text":{"type":"string","maxLength":MAX_TEXT},"follow_up":{"enum":["queue","steer"]},
            "attachments":{"type":"array","maxItems":2,
                "items":{"type":"object","additionalProperties":false,"required":["name","text"],
                         "properties":{"name":{"type":"string","maxLength":64},"text":{"type":"string","maxLength":8192}}}}
          }},
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":true}})
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Direct,
    Group,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    Human,
    Bot,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    Queue,
    #[default]
    Steer,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Attachment {
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub bot: String,
    pub sender: String,
    pub thread: String,
    pub id: String,
    pub kind: Kind,
    pub author: Author,
    pub text: String,
    #[serde(default)]
    pub follow_up: Follow,
    #[serde(default)]
    attachments: Vec<Attachment>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action<'a> {
    Ignore,
    Send(String),
    Status,
    Model(Option<&'a str>),
    Effort(Option<&'a str>),
    Usage,
    Sessions(Option<usize>),
    New,
    Stop,
}
fn plain(text: &str, limit: usize) -> bool {
    text.len() <= limit
        && !text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\t' | '\n' | '\r')) || crate::request::invisible(c)
        })
}

fn allowed_attachment(item: &Attachment) -> bool {
    let Some((stem, kind)) = item.name.rsplit_once('.') else {
        return false;
    };
    matches!(kind, "txt" | "md")
        && item.name.len() <= 64
        && !stem.is_empty()
        && stem.trim() == stem
        && stem
            .chars()
            .all(|c| c.is_alphanumeric() || " _-".contains(c))
        && !item.text.trim().is_empty()
        && plain(&item.text, 8192)
}

fn digest(value: impl Serialize) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&value).expect("message fields serialize"))
    )
}

impl Message {
    pub fn parse(args: &Value) -> Option<Self> {
        let m: Self = serde_json::from_value(args.clone()).ok()?;
        if !simple_name(&m.bot)
            || !simple_name(&m.sender)
            || !simple_name(&m.thread)
            || !(1..=64).contains(&m.id.len())
            || !m
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || !plain(&m.text, MAX_TEXT)
            || m.attachments.len() > 2
            || !m.attachments.iter().all(allowed_attachment)
            || m.text.trim().is_empty() && m.attachments.is_empty()
            || m.body(&m.text).len() > MAX_TEXT
        {
            return None;
        }
        Some(m)
    }
    pub fn route(&self) -> String {
        digest(("thread-1", &self.bot, &self.sender, &self.thread, self.kind))
    }
    pub fn delivery(&self) -> String {
        digest(("delivery-1", self.route(), &self.id))
    }
    pub fn digest(&self) -> String {
        digest(("message-1", self))
    }
    fn body(&self, text: &str) -> String {
        let mut result = text.trim().to_owned();
        for file in &self.attachments {
            result.push_str(&format!("\n\nAttached text · {}\n{}", file.name, file.text));
        }
        result
    }
    pub fn action(&self, joined: bool, always_mention: bool) -> Option<Action<'_>> {
        if self.author == Author::Bot {
            return Some(Action::Ignore);
        }
        let mut text = self.text.trim();
        if self.kind == Kind::Group {
            let tag = format!("@{}", self.bot);
            if let Some(after) = text
                .strip_prefix(&tag)
                .filter(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace))
            {
                text = after.trim_start();
            } else if always_mention || !joined || text.starts_with('@') {
                return Some(Action::Ignore);
            }
        }
        if text.is_empty() && self.attachments.is_empty() {
            return None;
        }
        if !text.starts_with('/') && !matches!(text, "stop" | "cancel") {
            return Some(Action::Send(self.body(text)));
        }
        if !self.attachments.is_empty() {
            return None;
        }
        let mut parts = text.split_whitespace();
        let command = parts.next()?;
        let arg = parts.next();
        if parts.next().is_some() {
            return None;
        }
        Some(match (command, arg) {
            ("/model", id) => Action::Model(id),
            ("/effort", level) => Action::Effort(level),
            ("/sessions", index) => Action::Sessions(match index {
                Some(n) => Some(n.parse::<usize>().ok()?.checked_sub(1)?),
                None => None,
            }),
            ("/usage", None) => Action::Usage,
            ("/status", None) => Action::Status,
            ("/new" | "/reset", None) => Action::New,
            ("/stop" | "stop" | "cancel", None) => Action::Stop,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet() -> Value {
        json!({"bot":"desk","sender":"Laptop","thread":"tickets","kind":"group","author":"human","id":"abc","text":"@desk hello"})
    }
    #[test]
    fn thread_bot_sender_and_delivery_ids_have_separate_namespaces() {
        let a = Message::parse(&packet()).unwrap();
        for key in ["bot", "thread", "sender", "kind"] {
            let mut other = packet();
            other[key] = json!(if key == "kind" { "direct" } else { "different" });
            let b = Message::parse(&other).unwrap();
            assert_ne!(a.route(), b.route());
            assert_ne!(a.delivery(), b.delivery());
        }
        let mut other = packet();
        other["text"] = json!("changed");
        let b = Message::parse(&other).unwrap();
        assert_eq!(a.delivery(), b.delivery());
        assert_ne!(a.digest(), b.digest());
    }

    #[test]
    fn direct_and_mentioned_only_or_joined_and_never_automated() {
        for (text, joined, always, ignored) in [
            ("hello", false, false, true),
            ("@deskewed x", false, false, true),
            ("@desk hello", false, true, false),
            ("@elsewhere x", true, false, true),
            ("hello", true, false, false),
            ("hello", true, true, true),
        ] {
            let mut p = packet();
            p["text"] = json!(text);
            assert_eq!(
                Message::parse(&p).unwrap().action(joined, always) == Some(Action::Ignore),
                ignored
            );
            p["author"] = json!("bot");
            assert_eq!(
                Message::parse(&p).unwrap().action(joined, always),
                Some(Action::Ignore)
            );
        }
        let mut p = packet();
        p["text"] = json!("hello");
        p["kind"] = json!("direct");
        assert_eq!(
            Message::parse(&p).unwrap().action(false, true),
            Some(Action::Send("hello".into()))
        );
    }

    #[test]
    fn attached_text_is_bounded_and_no_paths_or_unknown_fields_are_accepted() {
        let mut p = packet();
        p["attachments"] = json!([{"name":"Brief.md","text":"Some instructions"}]);
        let m = Message::parse(&p).unwrap();
        assert!(
            matches!(m.action(false,true),Some(Action::Send(body)) if body.contains("Some instructions"))
        );
        for name in [
            "file.html",
            "../a.txt",
            "~/.env",
            ".md",
            "docs.md.txt",
            "a.png",
            "a\tb.md",
            "https://x.txt",
        ] {
            p["attachments"][0]["name"] = json!(name);
            assert!(Message::parse(&p).is_none());
        }
        p["attachments"] = json!([{"name":"a.txt","text":"x".repeat(8193)}]);
        assert!(Message::parse(&p).is_none());
        p["attachments"] = json!([{"name":"a.txt","text":"x","url":"https://example.test"}]);
        assert!(Message::parse(&p).is_none());
        p["attachments"] = json!([]);
        p["text"] = json!("a\u{2066}b");
        assert!(Message::parse(&p).is_none());
        p = packet();
        p["key"] = json!("no");
        assert!(Message::parse(&p).is_none());
    }
}
