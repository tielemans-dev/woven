pub(crate) mod wire;

use super::{Agents, library::knowledge, task::Line};
use futures::channel::oneshot;
use gpui::{App, AppContext, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

type Error = &'static str;
const MAX_LINKS: usize = 128;
const CHANGED: Error = "This task, link or profile changed. Open the review again.";
const PRIVATE: Error = "Only saved conversations in a regular profile can be shared.";
const LIMIT: Error =
    "Revoke an old link before sharing another. Each profile can keep up to 128 links.";
const STORAGE: Error = "The host may have changed the link, but the local record couldn’t be updated. Check Shared links.";
pub(crate) type Receipt = oneshot::Receiver<Result<(), Error>>;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Pending,
    Live,
    Revoking,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub id: String,
    pub write: String,
    pub public: String,
    pub made: i64,
    pub size: usize,
    pub state: State,
    card: String,
    source: [u8; 32],
    digest: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    owner: String,
    agent: String,
    card: String,
    source: [u8; 32],
}

impl Record {
    pub(crate) fn for_task(&self, origin: &Origin) -> bool {
        self.card == origin.card
    }
    pub(crate) fn outdated(&self, origin: &Origin) -> bool {
        self.for_task(origin) && self.source != origin.source
    }
    pub(crate) fn link(&self) -> Result<String, Error> {
        if self.state != State::Live {
            return Err(CHANGED);
        }
        wire::link(&self.public, &self.id)
    }
}

pub(super) fn valid(rows: &[Record]) -> bool {
    let mut ids = std::collections::HashSet::new();
    rows.len() <= MAX_LINKS
        && rows.iter().all(|r| {
            (1..=wire::MAX_TEXT).contains(&r.size)
                && r.made > 0
                && ids.insert(&r.id)
                && super::kept::cards::CardId::parse(&r.card).is_some()
                && wire::link(&r.write, &r.id).is_ok()
                && wire::link(&r.public, &r.id).is_ok()
        })
}

pub(crate) struct Approval {
    origin: Origin,
    write: String,
    public: String,
    text: String,
}

fn private_line(lower: &str) -> bool {
    let paths = [
        "file:/",
        "/users/",
        "/home/",
        "/private/var/",
        "/run/user/",
        "/tmp/",
        "/root/",
        "$home/",
        "%userprofile%",
        "\\\\",
    ];
    if paths.iter().any(|needle| lower.contains(needle))
        || lower
            .as_bytes()
            .windows(3)
            .any(|s| s[0].is_ascii_alphabetic() && s[1] == b':' && s[2] == b'\\')
    {
        return true;
    }
    let protected = [
        "password",
        "passphrase",
        "api key",
        "api_key",
        "api-key",
        "access token",
        "secret",
        "bearer ",
        "authorization:",
        "cookie:",
        "one-time code",
        "private key",
        "recovery code",
        "verification code",
        "security code",
        "one time code",
        "sign-in code",
        "login code",
    ];
    protected.iter().any(|needle| lower.contains(needle)) || super::request::hide_said(lower).1 != 0
}

pub(super) fn private_copy(text: &str) -> bool {
    text.chars().any(hidden)
        || text
            .lines()
            .any(|line| private_line(&line.to_ascii_lowercase()) || line.contains("~/"))
}

pub(crate) fn redact(text: &str) -> String {
    let mut out = String::new();
    let text = text.chars().filter(|c| !hidden(*c)).collect::<String>();
    let lower = text.to_ascii_lowercase();
    let rows = lower.lines().collect::<Vec<_>>();
    let mut skip = 0;
    for (at, line) in text.lines().enumerate() {
        if at < skip {
            continue;
        }
        if let Some(end) = super::attachments::password_continuation(&rows, at)
            .or_else(|| super::attachments::code_end(&rows, at))
        {
            skip = end + 1;
            out.push_str("[line hidden]\n");
            continue;
        }
        let low = rows[at];
        if private_line(low) {
            out.push_str("[line hidden]\n");
            continue;
        }
        for word in line.split_inclusive(char::is_whitespace) {
            let clean = word.trim_end();
            let trimmed = clean.trim_start_matches(['(', '<', '[', '"', '\'', '\x60']);
            if clean.contains('@')
                || clean.contains("://")
                || clean.contains("~/")
                || ["/", "sk-", "ghp_", "github_pat_", "www."]
                    .iter()
                    .any(|prefix| trimmed.starts_with(*prefix))
                || clean.chars().filter(|c| c.is_numeric()).count() >= 6
                || (clean.len() >= 32
                    && clean.is_ascii()
                    && clean.chars().any(|c| c.is_ascii_digit()))
            {
                out.push_str("[hidden]");
                out.push_str(&word[clean.len()..]);
            } else {
                out.extend(word.chars().filter(|c| !c.is_control() || *c == '\t'));
            }
        }
        out.push('\n');
    }
    out
}

pub(crate) fn conversation_text(convo: &super::task::Conversation) -> Result<String, &'static str> {
    const LIMIT: usize = wire::MAX_TEXT;
    const TOO_LONG: &str = "The text is over 512 KB. Select a smaller excerpt first.";
    let mut data = String::new();
    let mut append = |name: &str, value: &str| -> Result<(), &'static str> {
        if value.trim().is_empty() {
            return Ok(());
        }
        if value.len() > LIMIT {
            return Err(TOO_LONG);
        }
        let body = redact(value);
        if !data.is_empty() {
            data.push('\n');
        }
        data.push_str(name);
        data.push('\n');
        data.push_str(&body);
        if data.len() > LIMIT {
            return Err(TOO_LONG);
        }
        Ok(())
    };
    if !matches!(convo.lines.first(),Some(Line::You(t,_)) if *t==convo.asked) {
        append("You", &convo.asked)?;
    }
    for line in &convo.lines {
        match line {
            Line::You(s, _) => append("You", s)?,
            Line::Said(s) => append("Assistant", s)?,
            _ => {}
        }
    }
    if data.is_empty() {
        return Err("No messages available yet.");
    }
    Ok(data)
}

pub(crate) fn hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || matches!(c,'\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{e0000}'..='\u{e007f}')
}

impl Approval {
    pub(crate) fn write(&self) -> &str {
        &self.write
    }
    pub(crate) fn public(&self) -> &str {
        &self.public
    }
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn new(
        origin: Origin,
        write: &str,
        public: &str,
        text: &str,
    ) -> Result<Self, Error> {
        if text.trim().is_empty() {
            return Err(wire::EMPTY);
        }
        if text.len() > wire::MAX_TEXT {
            return Err(wire::LARGE);
        }
        if text.chars().any(hidden) {
            return Err("Remove hidden or unsupported characters before sharing.");
        }
        if knowledge::sensitive_note(text) {
            return Err(wire::SECRET);
        }
        let write = wire::base(write.trim())?;
        let public = if public.trim().is_empty() {
            write.clone()
        } else {
            wire::base(public.trim())?
        };
        Ok(Self {
            origin,
            write,
            public,
            text: text.to_owned(),
        })
    }
}

fn reserve(rows: &mut Vec<Record>, row: Record) -> Result<(), Error> {
    if rows.len() >= MAX_LINKS {
        return Err(LIMIT);
    }
    if rows.iter().any(|other| other.id == row.id) {
        return Err(CHANGED);
    }
    rows.insert(0, row);
    Ok(())
}

fn settle(
    rows: &mut Vec<Record>,
    expected: &Record,
    result: Result<(), Error>,
) -> Result<(), Error> {
    let i = rows.iter().position(|row| row == expected).ok_or(CHANGED)?;
    match (expected.state, result) {
        (State::Pending, Ok(())) => rows[i].state = State::Live,
        (State::Pending, Err(wire::UNSURE | wire::UNVERIFIED)) | (State::Revoking, Err(_)) => {}
        (State::Pending, Err(_)) | (State::Revoking, Ok(())) => {
            rows.remove(i);
        }
        (State::Live, _) => return Err(CHANGED),
    }
    Ok(())
}

impl Agents {
    pub(crate) fn share_generation(&self) -> u64 {
        self.library.share_generation
    }

    pub(crate) fn lock_shares(&mut self, cx: &mut Context<Self>) {
        self.library.share_generation = self.library.share_generation.wrapping_add(1);
        cx.notify();
    }

    pub(super) fn snapshot_card(&self, space: u64, agent: &str) -> Result<(String, String), Error> {
        let owner = self.library_profile(space)?;
        let task = self.task(agent).ok_or(CHANGED)?;
        if !self.task_in_profile(agent, space)
            || task.private()
            || task.temporary
            || task.labels.restricted
            || task.session.is_some()
            || task.dismissed
            || task.deleted
            || task.copying
        {
            return Err(PRIVATE);
        }
        let kept = self
            .tasks
            .kept
            .of(agent)
            .filter(|r| !r.gone && r.profile == owner)
            .ok_or(PRIVATE)?;
        let card = kept.card.as_str().to_owned();
        Ok((owner, card))
    }

    pub(crate) fn snapshot_origin(
        &self,
        space: u64,
        agent: &str,
        cx: &App,
    ) -> Result<Origin, Error> {
        let (owner, card) = self.snapshot_card(space, agent)?;
        let conversation = self.conversation(agent, cx).ok_or(CHANGED)?;
        let mut hash = Sha256::new();
        hash.update(card.as_bytes());
        let mut line = |tag: u8, text: &str| {
            hash.update([tag]);
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text.as_bytes());
        };
        line(0, &conversation.asked);
        for each in &conversation.lines {
            match each {
                Line::You(text, _) => line(1, text),
                Line::Said(text) => line(2, text),
                _ => {}
            }
        }
        Ok(Origin {
            owner,
            agent: agent.into(),
            card,
            source: hash.finalize().into(),
        })
    }

    pub(crate) fn shared_links(&self, space: u64) -> Result<&[Record], Error> {
        self.library.snapshots(&self.library_profile(space)?)
    }

    pub(crate) fn task_has_snapshots(&self, space: u64, agent: &str) -> bool {
        self.tasks.kept.of(agent).is_some_and(|r| {
            self.shared_links(space)
                .is_ok_and(|rows| rows.iter().any(|row| row.card == r.card.as_str()))
        })
    }

    pub(crate) fn profile_links(&self, owner: &str) -> Result<usize, Error> {
        Ok(self.library.snapshots(owner)?.len())
    }

    pub(crate) fn sharing(&self, row: &Record) -> bool {
        self.library.sharing.contains(&row.id)
    }

    pub(crate) fn publish_snapshot(
        &mut self,
        space: u64,
        review: &Approval,
        token: Zeroizing<String>,
        cx: &mut Context<Self>,
    ) -> Result<Receipt, Error> {
        let origin = self.snapshot_origin(space, &review.origin.agent, cx)?;
        if origin != review.origin {
            return Err(CHANGED);
        }
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| "Couldn’t create a unique link.")?;
        let id = format!("{:032x}", u128::from_be_bytes(id));
        wire::check(
            &review.write,
            &review.public,
            &id,
            &token,
            Some(&review.text),
        )?;
        let row = Record {
            id,
            card: origin.card,
            source: origin.source,
            write: review.write.clone(),
            public: review.public.clone(),
            made: chrono::Utc::now().timestamp(),
            size: review.text.len(),
            state: State::Pending,
            digest: Sha256::digest(review.text.as_bytes()).into(),
        };
        self.library
            .edit_snapshots(&origin.owner, |rows| reserve(rows, row.clone()))?;
        self.note(&origin.agent, 0, "snapshot_create", "", "");
        Ok(self.send_snapshot(origin.owner, row, token, Some(review.text.clone()), cx))
    }

    pub(crate) fn revoke_snapshot(
        &mut self,
        space: u64,
        owner: &str,
        expected: &Record,
        token: Zeroizing<String>,
        cx: &mut Context<Self>,
    ) -> Result<Receipt, Error> {
        if self.library_profile(space)? != owner || self.sharing(expected) {
            return Err(CHANGED);
        }
        wire::check(
            &expected.write,
            &expected.public,
            &expected.id,
            &token,
            None,
        )?;
        let mut row = expected.clone();
        row.state = State::Revoking;
        self.library.edit_snapshots(owner, |rows| {
            let current = rows.iter_mut().find(|r| *r == expected).ok_or(CHANGED)?;
            *current = row.clone();
            Ok(())
        })?;
        self.note("user", 0, "snapshot_revoke", "", "");
        Ok(self.send_snapshot(owner.into(), row, token, None, cx))
    }

    fn send_snapshot(
        &mut self,
        owner: String,
        row: Record,
        token: Zeroizing<String>,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> Receipt {
        self.library.sharing.insert(row.id.clone());
        let (send, receipt) = oneshot::channel();
        let transfer = cx.background_spawn(async move {
            let result = match text {
                Some(bytes) => {
                    wire::publish(&row.write, &row.public, &row.id, &token, bytes.as_bytes())
                }
                None => wire::revoke(&row.write, &row.public, &row.id, &token),
            };
            (row, result)
        });
        cx.spawn(async move |agents, cx| {
            let (row, result) = transfer.await;
            _ = agents.update(cx, |agents, cx| {
                agents.library.sharing.remove(&row.id);
                let update = agents
                    .library
                    .edit_snapshots(&owner, |rows| settle(rows, &row, result));
                let _ = send.send(if update.is_ok() { result } else { Err(STORAGE) });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        receipt
    }
}

#[cfg(test)]
mod tests;
