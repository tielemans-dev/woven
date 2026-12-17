#![recursion_limit = "256"]

#[macro_use]
extern crate woven_core_ffi;

pub use woven_core_ffi::{bc, heard, log, profile_dir};

pub mod bridge;
pub mod broom;
pub mod child;
pub mod cli;
pub mod clients;
pub mod command;
pub mod fence;
pub mod files;
pub mod held;
pub mod hooks;
pub mod install;
pub mod keep;
pub mod kept;
pub mod local;
pub mod model;
pub mod notes;
pub mod oauth;
pub mod offered;
pub mod page;
pub mod peer;
pub mod permission;
pub mod picture;
#[cfg(windows)]
pub mod pipe;
pub mod provider;
pub mod ready;
pub mod request;
pub mod runner;
pub mod saved_read;
pub mod server;
pub mod sign_in;
pub mod skill;
pub mod task;
pub mod tier;
pub mod tools;
pub mod turns;
pub mod wall;

#[cfg(feature = "test-support")]
pub mod sources {
    pub const TOOLS: &str = include_str!("tools.rs");
    pub const SERVER: &str = include_str!("server.rs");
    pub const REQUEST: &str = include_str!("request.rs");
    pub const COMMAND: &str = include_str!("command.rs");
    pub const CLI: &str = include_str!("cli.rs");
}

pub mod answers {
    pub const CLAUDE_INITIALIZE: &str =
        include_str!("runner/answers/claude-2.1.322-initialize.json");
}

pub mod tokens {
    pub mod agents {
        pub mod helpers {
            include!(concat!(env!("OUT_DIR"), "/helpers.rs"));
        }
    }
}

use std::sync::{Arc, mpsc};
use std::time::Instant;

use serde_json::{Value, json};

pub use server::address;

pub const PRODUCT: &str = env!("PRODUCT_NAME");

pub const STOPPED: &str = "The user stopped you. Don't carry on until they ask you to.";

pub fn is_task(agent: &str) -> bool {
    agent.starts_with("task-")
}

pub fn is_task_id(agent: &str) -> bool {
    let number = |number: &str| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    agent.strip_prefix("task-").is_some_and(number) || strand_parent(agent).is_some()
}

pub fn strand_parent(agent: &str) -> Option<&str> {
    let number = |number: &str| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    let (thread, strand) = agent.strip_prefix("task-")?.split_once('-')?;
    (number(thread) && number(strand)).then(|| &agent[.."task-".len() + thread.len()])
}

pub fn server_name() -> String {
    listed_as(env!("COMMAND_NAME"))
}

pub fn old_server_name() -> String {
    match cfg!(feature = "rework") {
        true => server_name(),
        false => listed_as(woven_core_ffi::CARRIED_FROM),
    }
}

fn listed_as(name: &str) -> String {
    let name = name.to_lowercase();
    match cfg!(feature = "prod") {
        true => name,
        false => format!("{name}-dev"),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabInfo {
    pub id: u64,
    pub title: Arc<str>,
    pub url: Arc<str>,
    pub pinned: bool,
}

pub enum Event {
    Hello {
        agent: String,
        client: String,
        connection: u64,
    },
    Closed {
        agent: String,
        connection: u64,
    },
    Bye {
        agent: String,
    },
    Call(Call),
    Answered {
        agent: String,
        id: u64,
        at: Instant,
        error: Option<String>,
        kind: Option<tools::Kind>,
        image: Option<String>,
        notes: Option<&'static str>,
    },
    LoopAnswered {
        agent: String,
        id: u64,
        at: Instant,
        result: ToolResult,
        answer: turns::run::Answer,
    },
}

pub struct Call {
    pub id: u64,
    pub agent: String,
    pub connection: u64,
    pub tool: String,
    pub arguments: Value,
    pub reply: mpsc::Sender<ToolResult>,
    pub at: Instant,
}

#[derive(Debug, PartialEq)]
pub struct ToolResult {
    pub text: String,
    pub error: bool,
    pub image: Option<String>,
    pub pictures: Vec<String>,
    pub kind: Option<tools::Kind>,
    pub notes: Option<&'static notes::Note>,
    pub closed: bool,
}

impl ToolResult {
    pub fn text(text: impl Into<String>) -> Self {
        ToolResult {
            text: tools::capped(text.into()),
            error: false,
            image: None,
            pictures: Vec::new(),
            kind: None,
            notes: None,
            closed: false,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        ToolResult {
            text: tools::capped(text.into()),
            error: true,
            image: None,
            pictures: Vec::new(),
            kind: None,
            notes: None,
            closed: false,
        }
    }

    pub fn failed(kind: tools::Kind, text: impl Into<String>) -> Self {
        ToolResult {
            kind: Some(kind),
            ..ToolResult::error(text)
        }
    }

    pub fn image(jpeg: String) -> Self {
        ToolResult {
            text: String::new(),
            error: false,
            image: Some(jpeg),
            pictures: Vec::new(),
            kind: None,
            notes: None,
            closed: false,
        }
    }

    pub fn noted(text: String, note: Option<&'static notes::Note>) -> Self {
        let before = note.map_or(0, |note| note.framed().chars().count() + 2);
        ToolResult {
            text: tools::capped_after(text, before),
            notes: note,
            ..ToolResult::text(String::new())
        }
    }

    pub fn said(&self) -> String {
        match self.notes {
            Some(note) if self.text.is_empty() => note.framed(),
            Some(note) => format!("{}\n\n{}", note.framed(), self.text),
            None => self.text.clone(),
        }
    }

    pub fn to_json(&self) -> Value {
        let part = |text: String| json!({ "type": "text", "text": text });
        let mut content: Vec<Value> = self.notes.iter().map(|note| part(note.framed())).collect();
        if !self.text.is_empty() || content.is_empty() && self.image.is_none() {
            content.push(part(self.text.clone()));
        }
        for jpeg in self.image.iter().chain(&self.pictures) {
            content.push(json!({ "type": "image", "data": jpeg, "mimeType": "image/jpeg" }));
        }
        json!({ "content": content, "isError": self.error })
    }
}
