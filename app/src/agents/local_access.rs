use super::{
    Agents, Call, ToolResult,
    library::{self, Kind},
    timeline,
    tool_policy::{Decision, Resume},
    tools,
};
use gpui::{Context, Task};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};
use woven_agents::local::Ticket;
pub use woven_agents::local::{DISABLED, Scope};
mod jobs;
mod peers;
mod triggers;
pub use jobs::TaskAccess;
pub use peers::{ConnectionState, PeerReview, PeerRow, RemoteOptions, Route, WorkerChoice};

use super::task::COMMAND_IDLE as IDLE;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Removal {
    Revoke,
    Disconnected,
    Quit,
}

const MAX_CLIENTS: usize = 16;
const MAX_PEERS: usize = 8;
const PAGE: usize = 25;
const INVALID: &str = "Check the arguments in this client’s guide.";
const STALE: &str = "This item changed or is no longer available. Search again.";
const PROFILE: &str = "Return to the profile where you approved this client.";
const LIMIT: &str = "Revoke an unused client before adding another.";
const BLOCKED: &str = "A tool rule blocks this operation.";
type Error = &'static str;

#[derive(Default)]
pub(super) struct Access {
    grants: HashMap<String, Grant>,
    audit: HashMap<String, String>,
    remote: HashMap<String, RemoteOptions>,
    alert_observer: Option<gpui::Subscription>,
    pub(in crate::agents) worker_account: Option<super::turns::run::Account>,
}

enum AccessKey {
    Local(Ticket),
    Paired(Box<peers::Session>),
}

struct Grant {
    key: AccessKey,
    client: Client,
    profile: String,
    last: Instant,
    _expiry: Task<()>,
    jobs: jobs::Jobs,
    trigger: Option<triggers::Binding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub name: String,
    pub scope: Scope,
    pub number: u64,
    pub tasks: Option<TaskAccess>,
    pub(crate) paired: bool,
}

impl Client {
    pub fn label(&self) -> String {
        if self.paired {
            return format!("{} · Paired sender {}", self.name, self.number);
        }
        format!("{} · Client {}", self.name, self.number)
    }
    pub fn args(&self) -> [String; 3] {
        ["--client".into(), self.id.clone(), "--mcp".into()]
    }
    fn audit(&self) -> String {
        if self.paired && self.tasks.is_none() {
            return format!("paired-worker-{}", self.number);
        }
        if self.paired {
            return format!("paired-sender-{}", self.number);
        }
        format!("local-client-{}", self.number)
    }
}

impl Access {
    fn full(&self, paired: bool) -> bool {
        self.grants
            .values()
            .filter(|g| g.client.paired == paired)
            .count()
            >= if paired { MAX_PEERS } else { MAX_CLIENTS }
    }
    #[cfg(test)]
    pub(super) fn expire(&mut self, id: &str) {
        self.grants.get_mut(id).unwrap().last = Instant::now() - IDLE;
    }
    pub(super) fn forget(&mut self, gone: &[String]) {
        self.audit.retain(|_, p| !gone.contains(p));
        self.remote.retain(|p, _| !gone.contains(p));
    }
    pub(super) fn tickets(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.grants.values().filter_map(|g| match &g.key {
            AccessKey::Local(ticket) => Some(ticket.pair()),
            AccessKey::Paired(_) => None,
        })
    }
    pub(super) fn owner(&self, id: &str) -> Option<&str> {
        self.grants.get(id).map(|g| g.profile.as_str())
    }
    pub(super) fn profile(&self, alias: &str) -> Option<&str> {
        self.audit.get(alias).map(String::as_str)
    }
}

pub(super) struct Plan {
    pub(super) source: String,
    pub(super) detail: String,
    pub(super) confirm: &'static str,
    pub(super) starts_task: bool,
    digest: [u8; 32],
}

struct Answer {
    value: Value,
    review: Option<String>,
}

pub(crate) fn safe(text: &str) -> bool {
    super::check_shared_text(text).is_ok()
}

pub fn client_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 40
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c))
        || !safe(name)
    {
        return Err(
            "Use a short client name with letters, numbers, spaces, dots, dashes or underscores.",
        );
    }
    Ok(name.into())
}

impl Agents {
    pub(crate) fn local_profile_name(&self, folder: &str) -> String {
        self.browser
            .profiles()
            .into_iter()
            .find(|p| p.folder == folder)
            .map(|p| p.name)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| folder.to_owned())
    }
    pub fn local_clients(&self, space: u64) -> Vec<Client> {
        let Ok(profile) = self.library_profile(space) else {
            return Vec::new();
        };
        let mut clients = self
            .local_access
            .grants
            .values()
            .filter(|g| !g.client.paired && g.profile == profile)
            .map(|g| g.client.clone())
            .collect::<Vec<_>>();
        clients.sort_by_key(|c| c.number);
        clients
    }

    pub fn local_program(&self) -> Option<std::path::PathBuf> {
        let [bridge] = self.bridge.as_slice() else {
            return None;
        };
        let command = std::path::Path::new(bridge).with_file_name(super::cli::PROGRAM);
        (command.is_absolute() && command.is_file()).then_some(command)
    }

    pub fn check_local_scope(&self, space: u64, scope: Scope) -> Result<String, Error> {
        let profile = self.library_profile(space)?;
        if self.library_profile(self.browser.front_space()).as_ref() != Ok(&profile) {
            return Err(PROFILE);
        }
        match scope {
            Scope::Trigger | Scope::Tasks if !self.threads() => {
                return Err("Turn on tasks in Settings before connecting a task client.");
            }
            Scope::Trigger | Scope::Tasks if self.threads_exclude(&profile) => {
                return Err("Allow tasks in this profile before connecting a task client.");
            }
            Scope::Memory | Scope::Library if !self.memories_on(space) => {
                return Err("Turn on Memories for this profile first.");
            }
            Scope::History if !self.local_history_ready(&profile) => {
                return Err("Unlock and resume Timeline history in this profile first.");
            }
            _ => {}
        }
        Ok(profile)
    }

    #[cfg(test)]
    pub fn grant_local(
        &mut self,
        space: u64,
        expected: &str,
        name: &str,
        scope: Scope,
        cx: &mut Context<Self>,
    ) -> Result<Client, Error> {
        self.grant_client(space, expected, name, scope, None, cx)
    }

    pub fn grant_client(
        &mut self,
        space: u64,
        expected: &str,
        name: &str,
        scope: Scope,
        tasks: Option<TaskAccess>,
        cx: &mut Context<Self>,
    ) -> Result<Client, Error> {
        let profile = self.check_local_scope(space, scope)?;
        if scope == Scope::Trigger || (scope == Scope::Tasks) != tasks.is_some() {
            return Err(INVALID);
        }
        if let Some(task) = &tasks
            && self.task_access_choice(task.save)?.ne(task)
        {
            return Err("The model changed. Review access again.");
        }
        if expected != profile {
            return Err(PROFILE);
        }
        let name = client_name(name)?;
        if self.local_access.full(false) {
            return Err(LIMIT);
        }
        if self.local_access.grants.values().any(|g| {
            g.profile == profile
                && !g.client.paired
                && g.client.scope == scope
                && g.client.name.eq_ignore_ascii_case(&name)
        }) {
            return Err(
                "That client already has this access. Inspect its setup or revoke it first.",
            );
        }
        let root = self
            .path
            .as_deref()
            .and_then(|path| path.parent())
            .ok_or(DISABLED)?;
        let ticket = Ticket::create(root, &self.socket, scope)?;
        let id = ticket.id().to_owned();
        let client = Client {
            id: id.clone(),
            name,
            scope,
            number: super::entry_id(),
            tasks,
            paired: false,
        };
        self.install_client(profile, client, AccessKey::Local(ticket), None, cx)
    }

    fn install_client(
        &mut self,
        profile: String,
        client: Client,
        key: AccessKey,
        trigger: Option<triggers::Binding>,
        cx: &mut Context<Self>,
    ) -> Result<Client, Error> {
        let replacing = trigger.as_ref().is_some_and(|t| {
            self.trigger_bindings()
                .any(|(p, r, _)| p == profile && r == t.routine)
        });
        if (self.local_access.full(client.paired) && !replacing)
            || self.local_access.grants.contains_key(&client.id)
        {
            return Err(LIMIT);
        }
        if let AccessKey::Local(_) = &key {
            self.start(cx);
            if self.server.is_none() {
                return Err("The local server couldn’t start. Review its status and try again.");
            }
        }
        let id = client.id.clone();
        let alias = client.audit();
        let first = match &key {
            AccessKey::Local(_) => trigger.as_ref().map_or(IDLE, triggers::Binding::remaining),
            AccessKey::Paired(peer) => peer.remaining(),
        };
        let expiry = cx.spawn(async move |owner, cx| {
            let mut left = first;
            loop {
                cx.background_executor().timer(left).await;
                let Ok(Some(wait)) = owner.update(cx, |a, cx| {
                    let wait = a.local_remaining(&id)?;
                    if wait.is_zero() {
                        a.end_client(&id, cx);
                        return None;
                    }
                    Some(wait)
                }) else {
                    break;
                };
                left = wait;
            }
        });
        self.local_access
            .audit
            .insert(alias.clone(), profile.clone());
        self.local_access.grants.insert(
            client.id.clone(),
            Grant {
                key,
                client: client.clone(),
                profile,
                last: Instant::now(),
                _expiry: expiry,
                trigger,
                jobs: Default::default(),
            },
        );
        if !client.paired {
            self.switches.local.store(true, SeqCst);
            self.tokens_changed();
        }
        if client.scope != Scope::Trigger {
            self.note(
                &alias,
                0,
                if client.paired {
                    "peer_granted"
                } else {
                    "local_granted"
                },
                "",
                "",
            );
        }
        cx.notify();
        Ok(client)
    }

    pub fn revoke_local(&mut self, space: u64, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.local_access.grants.get(id).is_some_and(|g| {
            self.library_profile(space).as_ref() == Ok(&g.profile)
                && self.library_profile(self.browser.front_space()).as_ref() == Ok(&g.profile)
        }) {
            return false;
        }
        self.end_client(id, cx);
        true
    }

    pub(super) fn end_client(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remove_client(id, Removal::Revoke, cx);
    }

    fn remove_client(&mut self, id: &str, reason: Removal, cx: &mut Context<Self>) {
        let quitting = reason == Removal::Quit;
        let Some(grant) = self.local_access.grants.get(id) else {
            return;
        };
        let alias = grant.client.audit();
        let paired = grant.client.paired;
        if reason != Removal::Disconnected && grant.peer().is_some_and(peers::Session::worker) {
            self.stop_worker_runs(id, cx);
        }
        self.cancel_agent_reviews(id, cx);
        if let Some(grant) = self.local_access.grants.get_mut(id) {
            let jobs = std::mem::take(&mut grant.jobs);
            self.end_local_jobs(jobs, cx);
        }
        if let Some(grant) = self.local_access.grants.remove(id) {
            match grant.key {
                AccessKey::Paired(peer) => peer.revoke(),
                AccessKey::Local(mut ticket) => {
                    if let Some(bound) = grant.trigger {
                        if quitting && !bound.remaining().is_zero() {
                            ticket.keep_on_drop();
                        } else {
                            self.trigger_removed(&grant.profile, &bound.routine, id, cx);
                        }
                    }
                    self.switches
                        .local
                        .store(self.local_access.tickets().next().is_some(), SeqCst);
                    self.tokens_changed();
                    if let Some((server, _)) = &self.server {
                        server.disconnect(id);
                    }
                }
            }
        }
        if paired {
            self.sync_peer_watch(cx);
        }
        if !quitting {
            self.note(
                &alias,
                0,
                if paired {
                    "peer_revoked"
                } else {
                    "local_revoked"
                },
                "",
                "",
            );
        }
        self.doing.remove(&alias);
        self.local_access.audit.retain(|name, _| {
            self.log.iter().any(|a| a.agent == *name)
                || self
                    .local_access
                    .grants
                    .values()
                    .any(|g| g.client.audit() == *name)
        });
        if !self.listening() {
            self.stop(cx);
        }
        cx.notify();
    }

    pub(super) fn close_local_clients(&mut self, cx: &mut Context<Self>) {
        let closing = self
            .local_access
            .grants
            .values_mut()
            .filter_map(Grant::peer_mut)
            .filter_map(peers::Session::closing)
            .collect::<Vec<_>>();
        let deadline = Instant::now() + Duration::from_millis(250);
        for id in self.local_access.grants.keys().cloned().collect::<Vec<_>>() {
            self.remove_client(&id, Removal::Quit, cx);
        }
        for closed in closing {
            let _ = closed.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
    }

    pub(crate) fn revoke_local_clients(&mut self, cx: &mut Context<Self>) {
        self.local_access.remote.clear();
        self.end_local_where(|_, _| true, cx);
    }

    pub(super) fn end_local_where(
        &mut self,
        filter: impl Fn(&str, Scope) -> bool,
        cx: &mut Context<Self>,
    ) {
        let ids = self
            .local_access
            .grants
            .iter()
            .filter(|(_, g)| filter(&g.profile, g.client.scope))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            self.end_client(&id, cx);
        }
    }

    fn local_history_ready(&self, profile: &str) -> bool {
        matches!(self.history_status(profile),Ok(timeline::Status::Ready(h,_,None)) if !h.paused())
    }

    fn client_for(&self, call: &Call) -> Result<&Grant, Error> {
        self.client_for_tool(&call.agent, &call.tool)
    }

    fn client_for_tool(&self, agent: &str, tool: &str) -> Result<&Grant, Error> {
        let Some(grant) = self.local_access.grants.get(agent) else {
            return Err(DISABLED);
        };
        if !self.local_active(agent)
            || !(grant.client.scope.allows(tool)
                || grant.client.paired && tool == woven_agents::peer::message::TOOL)
        {
            return Err(DISABLED);
        }
        if let AccessKey::Paired(session) = &grant.key
            && (!self.local_access.remote.contains_key(&grant.profile) || !session.allows(tool))
        {
            return Err(DISABLED);
        }
        if matches!(grant.client.scope, Scope::Tasks | Scope::Trigger)
            && (!self.threads() || self.threads_exclude(&grant.profile))
        {
            return Err(DISABLED);
        }
        let unattended = grant.client.scope == Scope::Trigger && tool == "routine_fire";
        if !unattended
            && self.library_profile(self.browser.front_space()).as_ref() != Ok(&grant.profile)
        {
            return Err(PROFILE);
        }
        if self.rules().1
            || self
                .matched_rule(tool)
                .is_some_and(|r| r.decision == Decision::Deny)
        {
            return Err(BLOCKED);
        }
        Ok(grant)
    }

    fn local_answer(&self, call: &Call) -> Result<Answer, Error> {
        let grant = self.client_for(call)?;
        let tool = call.tool.as_str();
        let args = call.arguments.as_object().ok_or(INVALID)?;
        let read = matches!(tool, "skills_show" | "memory_read" | "history_read");
        let search = matches!(tool, "memory_search" | "history_search");
        let history = matches!(tool, "history_read" | "history_search");
        let skills = matches!(tool, "skills_list" | "skills_show");
        let plain = |name: &str, max: usize| {
            args.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| {
                    !v.is_empty()
                        && v.chars().count() <= max
                        && !v
                            .chars()
                            .any(|c| c.is_control() || super::request::invisible(c))
                })
                .ok_or(INVALID)
        };
        if tool == "guide" {
            if !args.is_empty() {
                return Err(INVALID);
            }
            if let AccessKey::Paired(session) = &grant.key {
                return Ok(Answer {
                    value: session.guide(),
                    review: None,
                });
            }
            let names = grant.client.scope.names();
            let mut value = json!({"scope":grant.client.scope.label(),"commands":names,"instructions":grant.client.scope.guide()});
            if let Some(bound) = &grant.trigger {
                value["expires_at"] = json!(bound.expires);
            } else {
                value["idle_minutes"] = json!(15);
            }
            return Ok(Answer {
                value,
                review: None,
            });
        }
        let (id, query, offset) = if read {
            if args.len() != 1 {
                return Err(INVALID);
            }
            (Some(plain("id", 96)?), String::new(), 0)
        } else {
            if args
                .keys()
                .any(|k| k != "offset" && !(search && k == "query"))
            {
                return Err(INVALID);
            }
            let query = if search {
                plain("query", 160)?.to_lowercase()
            } else {
                String::new()
            };
            let offset = match args.get("offset") {
                Some(v) => v.as_u64().filter(|n| *n <= 100_000).ok_or(INVALID)? as usize,
                None => 0,
            };
            (None, query, offset)
        };
        let space = self.browser.front_space();
        if history {
            let Ok(timeline::Status::Ready(book, _, None)) = self.history_status(&grant.profile)
            else {
                return Err(DISABLED);
            };
            if book.paused() {
                return Err(DISABLED);
            }
            let now = chrono::Utc::now().timestamp();
            let visits = book.visits.iter().rev().filter(|v| {
                v.is_page()
                    && v.at > now - i64::from(book.days) * 86400
                    && v.at <= now
                    && book.allows(&v.domain)
                    && !super::sensitive::identity(&v.domain)
                    && !self.is_sensitive(&grant.profile, &v.domain)
                    && self.fence_in(&grant.profile, &v.domain).is_none()
                    && safe(&v.domain)
                    && (v.excerpt.is_empty() || (book.text && safe(&v.excerpt)))
            });
            if let Some(id) = id {
                let v = visits
                    .into_iter()
                    .find(|v| v.id.to_string() == id)
                    .ok_or(STALE)?;
                return Ok(Answer {
                    value: json!({"id":id,"site":v.domain,"at":v.at,"excerpt":v.excerpt}),
                    review: Some(v.summary_text()),
                });
            }
            return Ok(page(
                visits
                    .filter(|v| v.matches(&query))
                    .map(|v| json!({"id":v.id.to_string(),"at":v.at,"site":v.domain})),
                offset,
            ));
        }
        let kind = if skills { Kind::Skill } else { Kind::Memory };
        if !skills && !self.memories_on(space) {
            return Err(DISABLED);
        }
        let picks = self.material_choices(space, kind, &query, false);
        let mut items = picks.into_iter().filter_map(|pick| {
            if pick.linked()
                || !skills
                    && library::BRIEF
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&pick.name))
                || !safe(&pick.name)
            {
                return None;
            }
            let key = format!("{}.{}", pick.id, pick.version);
            if id.is_some_and(|wanted| wanted != key) {
                return None;
            }
            let body = self.material(space, &pick).ok()?;
            if !safe(body) {
                return None;
            }
            Some((key, pick, body))
        });
        if let Some(id) = id {
            let (_, pick, body) = items.next().ok_or(STALE)?;
            return Ok(Answer {
                value: json!({"id":id,"name":pick.name,"body":body}),
                review: Some(format!("{}\n\n{}", pick.label(), body)),
            });
        }
        Ok(page(
            items.map(|(key, pick, _)| json!({"id":key,"name":pick.name})),
            offset,
        ))
    }

    pub(super) fn local_call(
        &mut self,
        call: Call,
        approved: Option<Plan>,
        cx: &mut Context<Self>,
    ) {
        if self.local_access.grants.contains_key(&call.agent) && !self.local_active(&call.agent) {
            self.end_client(&call.agent, cx);
            return self.deny_local(call, DISABLED, cx);
        }
        if Scope::from_id(&call.agent) == Some(Scope::Trigger) && call.tool != "guide" {
            return self.trigger_call(call, approved, cx);
        }
        if call.tool == woven_agents::peer::message::TOOL {
            return self.local_message(call, approved, cx);
        }
        if Scope::from_id(&call.agent) == Some(Scope::Tasks) && call.tool != "guide" {
            return self.local_job(call, approved, cx);
        }
        let answer = match self.local_answer(&call) {
            Ok(answer) => answer,
            Err(why) => return self.deny_local(call, why, cx),
        };
        let value = answer.value.to_string();
        let digest = Sha256::digest(value.as_bytes()).into();
        if let Some(plan) = approved {
            if plan.digest != digest {
                return self.deny_local(call, STALE, cx);
            }
        } else if answer.review.is_some()
            || self
                .matched_rule(&call.tool)
                .is_some_and(|r| r.decision == Decision::Ask)
        {
            let Some(grant) = self.local_access.grants.get(&call.agent) else {
                return self.deny_local(call, DISABLED, cx);
            };
            let source = grant.client.label();
            let plan = Plan {
                source,
                detail: answer.review.unwrap_or_else(|| value.clone()),
                confirm: "Share once",
                starts_task: false,
                digest,
            };
            return self.enqueue_review(
                call,
                Resume::Local(plan),
                "Share once with this client".into(),
                cx,
            );
        }
        self.answer_local(call, value, cx);
    }

    fn answer_local(&mut self, call: Call, value: String, cx: &mut Context<Self>) {
        if let Some(grant) = self.local_access.grants.get_mut(&call.agent) {
            grant.last = Instant::now();
            let alias = grant.client.audit();
            self.note(&alias, 0, &call.tool, "", "");
        }
        _ = call.reply.send(ToolResult {
            text: value,
            ..ToolResult::text("")
        });
        cx.notify();
    }

    pub(super) fn deny_local(&mut self, call: Call, why: Error, cx: &mut Context<Self>) {
        self.message_denied(&call);
        if let Some(grant) = self.local_access.grants.get(&call.agent) {
            let alias = grant.client.audit();
            let name = if grant.client.scope.allows(&call.tool)
                || grant.client.paired && call.tool == woven_agents::peer::message::TOOL
            {
                call.tool.as_str()
            } else {
                "local_refused"
            };
            self.note(&alias, 0, name, "", why);
        }
        _ = call
            .reply
            .send(ToolResult::failed(tools::Kind::Outside, why));
        cx.notify();
    }

    pub(super) fn local_review_requested(&mut self, call: &Call) {
        if let Some(grant) = self.local_access.grants.get(&call.agent) {
            let alias = grant.client.audit();
            self.note(&alias, 0, "Review requested", "", "");
        }
    }
}

fn page(items: impl Iterator<Item = Value>, offset: usize) -> Answer {
    let mut items = items.skip(offset).take(PAGE + 1).collect::<Vec<_>>();
    let next = (items.len() > PAGE).then_some(offset + PAGE);
    items.truncate(PAGE);
    Answer {
        value: json!({"items":items,"next_offset":next}),
        review: None,
    }
}
