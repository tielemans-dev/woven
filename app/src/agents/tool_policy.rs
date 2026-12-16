use super::{Act, Agents, Call, Sending, ToolResult, request, site, task, tier, tools};
use gpui::{App, Context};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

mod login;
pub(crate) use login::LoginRequest;

const MAX_RULES: usize = 128;
const MAX_PENDING: usize = 16;
const LIFETIME: Duration = Duration::from_secs(90);
pub(super) const BLOCK: &str = "A tool rule blocks this operation.";
const CHANGED: &str = "Permission or target changed. The request was cancelled.";
const EXPIRED: &str = "This request expired without approval.";
const DECLINED: &str = "The user declined this action.";
type Error = &'static str;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}
impl Decision {
    pub const ALL: [Self; 3] = [Self::Allow, Self::Ask, Self::Deny];
    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::Ask => "Ask",
            Self::Deny => "Deny",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub pattern: String,
    pub decision: Decision,
}
impl Rule {
    pub fn new(pattern: &str, decision: Decision) -> Result<Self, Error> {
        let p = pattern.trim().to_ascii_lowercase();
        if p.is_empty()
            || p.len() > 140
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.*".contains(&b))
            || p.matches('*').count() > 1
        {
            return Err("Use a tool name with at most one * wildcard.");
        }
        let rule = Self {
            pattern: p,
            decision,
        };
        if rule.pattern != "*"
            && !rule.pattern.starts_with("mcp.")
            && !names().iter().any(|name| rule.matches(name))
        {
            return Err("No browser tool matches. Use mcp.name for a connector tool.");
        }
        Ok(rule)
    }
    fn matches(&self, name: &str) -> bool {
        match self.pattern.split_once('*') {
            Some((head, tail)) => {
                name.len() >= head.len() + tail.len()
                    && name.starts_with(head)
                    && name.ends_with(tail)
            }
            None => self.pattern == name,
        }
    }
}
pub fn names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = ["task-1", "task-1-2", "claude-code"]
            .into_iter()
            .flat_map(tools::names)
            .collect::<Vec<_>>();
        names.extend([
            "wait".into(),
            "check".into(),
            "worker_run".into(),
            woven_agents::peer::message::TOOL.into(),
        ]);
        names.extend(woven_agents::local::TOOLS.map(|(name, _)| name.to_owned()));
        names.extend(woven_agents::local::jobs::TOOLS.map(|(name, _)| name.to_owned()));
        names.extend(woven_agents::local::trigger::TOOLS.map(|(name, _)| name.to_owned()));
        names.sort();
        names.dedup();
        names
    })
}
#[derive(Default)]
pub(super) struct Policy {
    pub(super) rules: Vec<Rule>,
    invalid: bool,
}
impl Policy {
    pub(super) fn read(value: Option<&Value>) -> Self {
        let Some(value) = value else {
            return Self::default();
        };
        let rules = serde_json::from_value::<Vec<Rule>>(value.clone()).ok();
        if let Some(rules) = rules
            && rules.len() <= MAX_RULES
            && rules
                .iter()
                .all(|r| Rule::new(&r.pattern, r.decision).as_ref() == Ok(r))
        {
            return Self {
                rules,
                invalid: false,
            };
        }
        Self {
            rules: vec![Rule {
                pattern: "*".into(),
                decision: Decision::Deny,
            }],
            invalid: true,
        }
    }
    fn for_call(&self, name: &str) -> Option<&Rule> {
        let own = self.matched(name);
        if name != tools::YOUR_TABS[1] {
            return own;
        }
        own.into_iter()
            .chain(self.matched("open_tab"))
            .max_by_key(|r| r.decision)
    }
    fn matched(&self, name: &str) -> Option<&Rule> {
        self.rules
            .iter()
            .filter(|r| r.matches(name))
            .max_by_key(|r| (r.decision, !r.pattern.contains('*'), r.pattern.len()))
    }
}

#[derive(Clone)]
pub struct Review {
    pub id: u64,
    pub source: String,
    pub action: String,
    pub reason: String,
    pub detail: String,
    pub confirm: &'static str,
}
pub(super) enum Resume {
    Dispatch,
    Vault(Box<LoginRequest>),
    Copy(tools::Note),
    HandOff(String),
    Change(Box<Act>),
    File(Box<super::folders::scoped::Plan>),
    Local(super::local_access::Plan),
}
impl Resume {
    fn mandatory(&self) -> bool {
        matches!(self, Self::HandOff(_) | Self::Change(_))
    }
    fn confirm(&self) -> &'static str {
        match self {
            Self::File(plan) => plan.confirm(),
            Self::Local(plan) => plan.confirm,
            Self::HandOff(_) => "Review on page",
            Self::Change(act) if act.action == "request" => "Send once",
            Self::Change(_) => "Discard changes",
            _ => "Allow once",
        }
    }
}
pub(super) struct Pending {
    pub(super) call: Call,
    pub(super) targets: Vec<(u64, u64, String)>,
    review: Review,
    owner: Option<String>,
    resume: Resume,
    strand: Option<String>,
    searched: bool,
    level: tier::Tier,
    when: Instant,
    _timer: gpui::Task<()>,
}

impl Pending {
    pub(super) fn belongs_to(&self, task: &task::Task) -> bool {
        task.agent == self.call.agent
            || (task.ended.is_none()
                && !task.deleted
                && !task.dismissed
                && task
                    .session
                    .as_ref()
                    .is_some_and(|s| s.of(&self.call.agent, self.call.connection)))
    }

    fn destination(&self) -> Option<String> {
        if matches!(self.resume, Resume::Copy(_)) {
            return Some(site(&self.targets.first()?.2));
        }
        if !matches!(self.call.tool.as_str(), "open_tab" | "navigate") {
            return None;
        }
        super::fence::host_of(self.call.arguments.get("url")?.as_str()?)
    }

    pub(super) fn starts_local_task(&self) -> bool {
        matches!(&self.resume, Resume::Local(plan) if plan.starts_task)
    }
}

fn handoff_detail(act: &Act) -> String {
    let details = match act.action {
        super::offered::USE => serde_json::json!({"page tool":act.field,"arguments":act.text}),
        "type" | "select_option" if act.asks.is_empty() => {
            return "The proposed input is hidden. Check the field and the action on the page."
                .into();
        }
        "type" | "select_option" => serde_json::json!({"action":act.what,"input":act.text}),
        _ => serde_json::json!({"action":act.what}),
    };
    let text = details.to_string();
    if text.len() > 4096
        || text.chars().any(request::invisible)
        || !super::local_access::safe(&text)
        || request::hide_secrets(&text, true).1 != 0
        || [&act.text, &act.what, &act.field].into_iter().any(|s| {
            s.chars().any(|c| {
                request::invisible(c) || c.is_control() && !matches!(c, '\n' | '\t' | '\r')
            }) || request::hide_said(s).1 != 0
                || request::hide_secrets(s, true).1 != 0
                || !super::local_access::safe(s)
        })
    {
        return "The action details are private or too long. Check the page before continuing."
            .into();
    }
    text
}

impl Agents {
    pub(super) fn review_effect(
        &mut self,
        act: Act,
        host: String,
        effect: &'static str,
        cx: &mut Context<Self>,
    ) {
        let agent = act.agent.clone();
        let (connection, id, tab) = (act.connection, act.call, act.tab);
        let reply = act.reply.clone();
        let now = Instant::now();
        let (resume, tool, arguments, reason) = match act.action {
            "request" => {
                let mut requests = vec![];
                let mut bytes = 0;
                for change in &act.requests {
                    bytes += change.body.len()
                        + change.url.len()
                        + change
                            .headers
                            .iter()
                            .map(|(k, v)| k.len() + v.len())
                            .sum::<usize>();
                    if bytes > 8192
                        || request::hide_secrets(&change.body, true).1 != 0
                        || request::hide_secrets(&change.body, false).1 != 0
                        || request::hide_secrets(&change.url, false).1 != 0
                        || request::hide_said(&change.what).1 != 0
                        || change
                            .headers
                            .iter()
                            .any(|(k, v)| request::hide_secrets(&format!("{k}: {v}"), false).1 != 0)
                    {
                        self.note_on(
                            &agent,
                            connection,
                            "Review withheld",
                            &host,
                            "request",
                            "Payload is too large or sensitive",
                        );
                        _ = reply.send(ToolResult::error(
                            "No request was sent. Hand this tab to the user to finish on the site.",
                        ));
                        cx.notify();
                        return;
                    }
                    requests.push(serde_json::json!({"method":change.method,"address":change.url,"headers":change.headers,"body":change.body,"explanation":change.what}));
                }
                (
                    Resume::Change(Box::new(act)),
                    "request",
                    serde_json::json!({"tab":tab,"requests":requests}),
                    "Changes on this site",
                )
            }
            "discard_tab" => (
                Resume::Change(Box::new(act)),
                "close_tab",
                serde_json::json!({"tab":tab,"discard":true}),
                "Unsaved edits will be lost",
            ),
            _ => {
                let reason = match effect {
                    super::page::UNVERIFIED_FORM => {
                        "This control may submit a form. Check the fields, destination and final action."
                    }
                    super::page::PERMISSION => {
                        "Check who gains or loses access and which permissions change."
                    }
                    super::page::ORDER => "Check the order, recipient and total.",
                    super::page::SENDS => "Check the draft and recipients.",
                    _ => "Check the content marked for removal.",
                };
                let reason = format!(
                    "{reason} Nothing was submitted. Only you can complete this step on the page."
                );
                (
                    Resume::HandOff(handoff_detail(&act)),
                    "hand_off",
                    serde_json::json!({"tab":tab,"reason":reason}),
                    "Finish on the page",
                )
            }
        };
        let call = Call {
            id,
            agent,
            connection,
            tool: tool.into(),
            arguments,
            at: now,
            reply,
        };
        if matches!(resume, Resume::HandOff(_)) && self.ctx.strand.is_some() {
            return self.block_call(
                call,
                "Only the main task can hand this page to the user. Nothing was submitted.",
                cx,
            );
        }
        if !self.can_review_change(&call.agent, connection, id, tab, cx)
            || self
                .matched_rule(tool)
                .is_some_and(|r| r.decision == Decision::Deny)
        {
            return self.block_call(call, CHANGED, cx);
        }
        self.enqueue_review(call, resume, reason.into(), cx)
    }
    fn can_review_change(
        &self,
        agent: &str,
        connection: u64,
        call: u64,
        tab: u64,
        cx: &App,
    ) -> bool {
        let host = site(&self.browser.tab(tab, cx).url);
        !host.is_empty()
            && !self.said_never(agent, &host)
            && !self.held.contains_key(&tab)
            && !self.in_field.contains(&tab)
            && self.fence_of(tab, &host, cx).is_none()
            && self.agent_tabs_seen(agent, cx).iter().any(|t| t.id == tab)
            && self
                .page_task(agent, tab)
                .or_else(|| self.acting_task(agent, connection, call))
                .is_some_and(|t| {
                    t.tier == tier::Tier::Full && !t.deleted && !t.dismissed && t.ended.is_none()
                })
    }
    pub(super) fn valid_batch(&self, s: &Sending, host: &str, cx: &App) -> bool {
        s.target.0 == self.browser.space_of(s.tab, cx)
            && self.browser.tab(s.tab, cx).url.as_ref() == &s.target.1
            && self.may_call(&s.agent)
            && !self.said_never(&s.agent, host)
            && !self.held.contains_key(&s.tab)
            && !self.in_field.contains(&s.tab)
            && self.came_to(s.tab, cx).is_none()
            && (!s.answered || self.can_review_change(&s.agent, s.connection, s.call, s.tab, cx))
            && !self
                .matched_rule("request")
                .is_some_and(|r| r.decision == Decision::Deny)
    }
    pub fn rules(&self) -> (&[Rule], bool) {
        (&self.tool_policy.rules, self.tool_policy.invalid)
    }
    pub fn matched_rule(&self, name: &str) -> Option<&Rule> {
        self.tool_policy.matched(name)
    }
    pub fn save_rule(
        &mut self,
        rule: Rule,
        remove: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if Rule::new(&rule.pattern, rule.decision)? != rule {
            return Err(CHANGED);
        }
        let rules = &mut self.tool_policy.rules;
        if remove {
            let at = rules.iter().position(|r| r == &rule).ok_or(CHANGED)?;
            rules.remove(at);
        } else {
            if rules.len() >= MAX_RULES {
                return Err("Remove an unused rule first.");
            }
            if rules.contains(&rule) {
                return Err("This rule already exists.");
            }
            rules.push(rule.clone());
        }
        self.tool_policy.invalid = false;
        self.stop_connectors(cx);
        self.clear_tool_reviews(None, cx);
        self.note_on(
            "user",
            0,
            "Tool policy",
            "",
            &rule.pattern,
            if remove {
                "Removed"
            } else {
                rule.decision.label()
            },
        );
        self.save();
        cx.notify();
        Ok(())
    }
    fn review_in(&self, p: &Pending, space: u64) -> bool {
        let Some(owner) = &p.owner else {
            return false;
        };
        self.library_profile(space).as_ref() == Ok(owner)
            && self.library_profile(self.browser.front_space()).as_ref() == Ok(owner)
            && self
                .task(&p.call.agent)
                .is_none_or(|_| self.task_in_profile(&p.call.agent, space))
            && p.targets
                .iter()
                .all(|(_, target, _)| self.library_profile(*target).as_ref() == Ok(owner))
    }
    pub(crate) fn tool_reviews_in(&self, space: u64, agent: Option<&str>) -> Vec<Review> {
        self.in_flight
            .approvals
            .iter()
            .filter(|p| !matches!(p.resume, Resume::Vault(_)))
            .filter(|p| {
                agent.is_none_or(|id| {
                    id == p.call.agent
                        || self.task(id).is_some_and(|task| {
                            p.belongs_to(task) && self.task_in_profile(id, space)
                        })
                }) && self.review_in(p, space)
            })
            .map(|p| p.review.clone())
            .collect()
    }
    pub(crate) fn answer_tool_in(
        &mut self,
        space: u64,
        id: u64,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .in_flight
            .approvals
            .iter()
            .any(|p| p.review.id == id && self.review_in(p, space))
        {
            self.finish_tool(id, (!accept).then_some(DECLINED), cx);
        }
    }
    #[cfg(test)]
    pub(super) fn tool_reviews(&self, agent: Option<&str>) -> Vec<Review> {
        self.in_flight
            .approvals
            .iter()
            .filter(|p| agent.is_none_or(|a| a == p.call.agent))
            .map(|p| p.review.clone())
            .collect()
    }
    pub(super) fn clear_tool_reviews(&mut self, tab: Option<u64>, cx: &mut Context<Self>) {
        if tab.is_none() {
            for task in self
                .tasks
                .tasks
                .iter_mut()
                .filter(|task| task.folder_session.is_some())
            {
                task.file_version += 1;
            }
        }
        self.cancel_decisions(
            |_, _, target, _, _| tab.is_none_or(|id| target == id),
            tab.is_some(),
            cx,
        );
    }
    pub(super) fn cancel_tab_copies(&mut self, cx: &mut Context<Self>) {
        self.cancel_decisions(
            |_, _, _, tool, _| tools::YOUR_TABS.contains(&tool),
            false,
            cx,
        );
    }
    pub(super) fn cancel_edited_reviews(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.cancel_decisions(|_, _, target, _, _| target == tab, false, cx);
    }
    pub fn cancel_tool_reviews(&mut self, cx: &mut Context<Self>) {
        self.clear_tool_reviews(None, cx);
    }
    pub(super) fn cancel_batch(&mut self, s: Sending, cx: &mut Context<Self>) {
        self.as_call(s.call, |a| {
            a.note_on(
                &s.agent,
                s.connection,
                "Tool policy",
                "",
                "request",
                CHANGED,
            )
        });
        let _ = s
            .reply
            .send(ToolResult::failed(tools::Kind::Outside, CHANGED));
        cx.notify();
    }
    fn cancel_decisions(
        &mut self,
        matches: impl Fn(&Self, &str, u64, &str, &App) -> bool,
        navigating: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.in_flight.pointing.is_empty() {
            let ids = self
                .in_flight
                .pointing
                .iter()
                .filter(|(_, p)| matches(self, &p.agent, p.tab, &p.tool, cx))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            for id in ids {
                if let Some(p) = self.in_flight.pointing.get_mut(&id) {
                    p.target = None;
                }
            }
        }
        if !self.in_flight.describing.is_empty() {
            let uploads = self
                .in_flight
                .describing
                .iter()
                .filter(|(_, act)| matches(self, &act.agent, act.tab, "upload", cx))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            for id in uploads {
                if let Some(act) = self.in_flight.describing.get_mut(&id) {
                    act.upload_scope = None;
                }
            }
        }
        if self.in_flight.approvals.is_empty()
            && self.in_flight.sending.is_empty()
            && self.in_flight.signing.is_empty()
        {
            return;
        }
        let mut ids = std::collections::HashSet::new();
        for p in &self.in_flight.approvals {
            let affected = |tab| matches(self, &p.call.agent, tab, &p.call.tool, cx);
            if (p.targets.is_empty() && affected(0)) || p.targets.iter().any(|t| affected(t.0)) {
                ids.insert(p.review.id);
            }
        }
        for (&id, s) in &self.in_flight.sending {
            if matches(self, &s.agent, s.tab, "request", cx) {
                ids.insert(id);
            }
        }
        for (&id, s) in &self.in_flight.signing {
            if matches(self, &s.agent, s.tab, tools::SIGN_IN, cx) {
                ids.insert(id);
            }
        }
        if ids.is_empty() {
            return;
        }
        let cancelled = self
            .in_flight
            .approvals
            .extract_if(.., |p| ids.contains(&p.review.id))
            .collect::<Vec<_>>();
        for p in cancelled {
            self.block_call(p.call, CHANGED, cx);
        }
        let batches = self
            .in_flight
            .sending
            .extract_if(|id, _| ids.contains(id))
            .collect::<Vec<_>>();
        for (_, s) in batches {
            self.cancel_batch(s, cx);
        }
        self.cancel_sign_ins(&ids, navigating, cx);
    }
    pub(super) fn cancel_local_connection(
        &mut self,
        agent: &str,
        connection: u64,
        cx: &mut Context<Self>,
    ) {
        self.cancel_local_wait(agent, connection);
        let cancelled = self
            .in_flight
            .approvals
            .extract_if(.., |p| {
                p.call.agent == agent
                    && p.call.connection == connection
                    && matches!(p.resume, Resume::Local(_))
            })
            .collect::<Vec<_>>();
        for review in cancelled {
            self.block_call(review.call, CHANGED, cx);
        }
    }
    pub(super) fn cancel_ended_strand_reviews(&mut self, cx: &mut Context<Self>) {
        let ids = self
            .in_flight
            .approvals
            .iter()
            .filter(|p| p.strand.as_deref().is_some_and(|id| !self.may_call(id)))
            .map(|p| p.review.id)
            .collect::<Vec<_>>();
        for id in ids {
            self.finish_tool(id, Some(CHANGED), cx);
        }
    }
    pub(super) fn cancel_agent_reviews(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.cancel_decisions(|_, who, _, _, _| who == agent, false, cx);
    }
    fn cancel_destinations(
        &mut self,
        matches: impl Fn(&Self, &Pending, &str) -> bool,
        cx: &mut Context<Self>,
    ) {
        let ids = self
            .in_flight
            .approvals
            .iter()
            .filter(|p| p.destination().is_some_and(|host| matches(self, p, &host)))
            .map(|p| p.review.id)
            .collect::<Vec<_>>();
        for id in ids {
            self.finish_tool(id, Some(CHANGED), cx);
        }
    }
    pub(super) fn cancel_grant_reviews(
        &mut self,
        key: &str,
        host: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = host {
            self.cancel_destinations(
                |a, p, to| {
                    to == host && (p.call.agent == key || a.answers_of(&p.call.agent) == key)
                },
                cx,
            );
        }
        self.cancel_decisions(
            |a, who, tab, _, cx| {
                (who == key || a.answers_of(who) == key)
                    && host.is_none_or(|host| tab != 0 && site(&a.browser.tab(tab, cx).url) == host)
            },
            false,
            cx,
        );
    }
    pub(super) fn cancel_site_reviews(
        &mut self,
        profile: &str,
        host: &str,
        cx: &mut Context<Self>,
    ) {
        let cancelled = self
            .in_flight
            .approvals
            .extract_if(.., |p| {
                p.owner.as_deref() == Some(profile)
                    && matches!(p.resume, Resume::Local(_))
                    && matches!(p.call.tool.as_str(), "history_read" | "history_search")
            })
            .collect::<Vec<_>>();
        for review in cancelled {
            self.block_call(review.call, CHANGED, cx);
        }
        let Some(entry) = super::fence::host_of(host) else {
            return;
        };
        self.cancel_destinations(
            |_, p, to| {
                p.owner.as_deref() == Some(profile)
                    && super::fence::entry_for(std::slice::from_ref(&entry), to).is_some()
            },
            cx,
        );
        self.cancel_decisions(
            |a, _, tab, _, cx| {
                tab != 0
                    && a.profile_of_tab(tab, cx) == profile
                    && super::fence::entry_for(
                        std::slice::from_ref(&entry),
                        &site(&a.browser.tab(tab, cx).url),
                    )
                    .is_some()
            },
            false,
            cx,
        );
    }
    pub(super) fn cancel_profile_reviews(
        &mut self,
        key: &str,
        profile: &str,
        cx: &mut Context<Self>,
    ) {
        if key == super::profiles::THREADS {
            let folders: Vec<_> = self
                .tasks
                .tasks
                .iter()
                .filter(|t| {
                    t.folder_session
                        .as_ref()
                        .is_some_and(|session| session.owner == profile)
                        || (t.files.folder.is_some()
                            && self.browser.space_profile(t.home) == profile)
                })
                .map(|task| task.agent.clone())
                .collect();
            for agent in folders {
                self.end_folder_access(&agent, cx);
            }
        }
        self.cancel_decisions(
            |a, who, tab, _, cx| {
                let agent = who == key || (key == super::profiles::THREADS && super::is_task(who));
                agent
                    && if tab != 0 {
                        a.profile_of_tab(tab, cx) == profile
                    } else {
                        a.task(who)
                            .is_some_and(|t| a.browser.space_profile(t.home) == profile)
                    }
            },
            false,
            cx,
        );
    }
    pub(super) fn cancel_login_reviews(
        &mut self,
        profile: Option<&str>,
        key: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.cancel_decisions(
            |a, who, tab, tool, cx| {
                tool == tools::SIGN_IN
                    && profile.is_none_or(|folder| tab != 0 && a.profile_of_tab(tab, cx) == folder)
                    && key.is_none_or(|agent| {
                        agent == who || a.page_task(who, tab).is_some_and(|t| t.agent == agent)
                    })
            },
            false,
            cx,
        );
    }
    pub(super) fn cancel_folder_reviews(&mut self, agent: &str, cx: &mut Context<Self>) {
        let cancelled = self
            .in_flight
            .approvals
            .extract_if(.., |p| {
                p.call.agent == agent && matches!(p.resume, Resume::File(_))
            })
            .collect::<Vec<_>>();
        for review in cancelled {
            self.block_call(review.call, CHANGED, cx);
        }
    }
    pub(super) fn block_call(&mut self, call: Call, why: Error, cx: &mut Context<Self>) {
        if super::LocalScope::from_id(&call.agent).is_some() {
            return self.deny_local(call, why, cx);
        }
        self.as_call(call.id, |a| {
            a.note_on(
                &call.agent,
                call.connection,
                "Tool policy",
                "",
                &call.tool,
                why,
            )
        });
        let _ = call
            .reply
            .send(ToolResult::failed(tools::Kind::Outside, why));
        cx.notify();
    }
    fn target_state(&self, call: &Call, cx: &App) -> Vec<(u64, u64, String)> {
        if call.tool == tools::YOUR_TABS[1] {
            return self
                .copy_target(&call.agent, &call.arguments, cx)
                .into_iter()
                .collect();
        }
        let mut ids = self.tabs_of(call);
        if ids.is_empty() && !tools::NO_TAB_OF_ITS_OWN.contains(&call.tool.as_str()) {
            ids.extend(self.agent_tabs_seen(&call.agent, cx).iter().map(|t| t.id));
        }
        ids.into_iter()
            .map(|tab| {
                (
                    tab,
                    self.browser.space_of(tab, cx),
                    self.browser.tab(tab, cx).url.to_string(),
                )
            })
            .collect()
    }
    pub(super) fn guard_tool(&mut self, call: Call, resume: Resume, cx: &mut Context<Self>) {
        if call.tool == "edit_file"
            || (call.tool == "read_file" && self.explicit_return(&call.agent))
        {
            if self
                .tool_policy
                .matched(&call.tool)
                .is_some_and(|r| r.decision == Decision::Deny)
            {
                return self.block_call(call, BLOCK, cx);
            }
            return self.file_review(call, cx);
        }
        let Some(rule) = self.tool_policy.for_call(&call.tool) else {
            return self.continue_tool(call, resume, cx);
        };
        let reason = format!("{} · {}", rule.decision.label(), rule.pattern);
        match rule.decision {
            Decision::Allow => {
                self.as_call(call.id, |a| {
                    a.note_on(&call.agent, call.connection, "Tool policy", "", &reason, "")
                });
                return self.continue_tool(call, resume, cx);
            }
            Decision::Deny if call.tool == tools::SIGN_IN => {
                return self.block_call(call, BLOCK, cx);
            }
            Decision::Deny => {
                self.as_call(call.id, |a| {
                    a.note_on(
                        &call.agent,
                        call.connection,
                        "Tool policy",
                        "",
                        &reason,
                        BLOCK,
                    )
                });
                let _ = call
                    .reply
                    .send(ToolResult::failed(tools::Kind::Outside, BLOCK));
                cx.notify();
                return;
            }
            Decision::Ask => {}
        }
        self.enqueue_review(call, resume, reason, cx)
    }
    pub(super) fn enqueue_review(
        &mut self,
        call: Call,
        mut resume: Resume,
        reason: String,
        cx: &mut Context<Self>,
    ) {
        if self.in_flight.approvals.len() >= MAX_PENDING {
            return self.block_call(call, "Too many requests awaiting review.", cx);
        }
        let level = self.tier_of(&call.agent, call.connection, call.id);
        let (source, detail, targets) = if let Resume::Local(plan) = &mut resume {
            self.local_review_requested(&call);
            (
                std::mem::take(&mut plan.source),
                std::mem::take(&mut plan.detail),
                Vec::new(),
            )
        } else {
            let Ok(payload) = serde_json::to_string_pretty(&call.arguments) else {
                return self.block_call(call, CHANGED, cx);
            };
            if payload.len() > 8 * 1024
                || payload
                    .chars()
                    .any(|c| request::invisible(c) || request::blank(c))
                || request::hide_secrets(&payload, true).1 != 0
            {
                return self.block_call(
                    call,
                    "This action cannot be reviewed in full. Submit a smaller, plain request.",
                    cx,
                );
            }
            let targets = self.target_state(&call, cx);
            let visible = self.agent_tabs_seen(&call.agent, cx);
            let target = if call.tool == tools::SIGN_IN {
                let [(tab, _, url)] = targets.as_slice() else {
                    return self.block_call(call, CHANGED, cx);
                };
                if !visible.iter().any(|page| page.id == *tab) {
                    return self.block_call(call, CHANGED, cx);
                }
                let act = super::saved_logins::sign_in_act(
                    &call.agent,
                    call.connection,
                    call.id,
                    *tab,
                    call.reply.clone(),
                );
                if let Some(refused) = self.may_sign_in(&act, cx) {
                    return self.refuse(act, &site(url), refused, cx);
                }
                let Ok(page) = url::Url::parse(url) else {
                    return self.block_call(call, CHANGED, cx);
                };
                format!("Tab {tab} · {}", page.origin().ascii_serialization())
            } else if matches!(resume, Resume::Copy(_)) {
                let Some((_, _, url)) = targets.first() else {
                    return self.block_call(call, super::your_tabs::STALE, cx);
                };
                let Ok(url) = url::Url::parse(url) else {
                    return self.block_call(call, super::your_tabs::STALE, cx);
                };
                format!(
                    "Open a copy of your tab · {}",
                    url.origin().ascii_serialization()
                )
            } else {
                targets
                    .iter()
                    .map(|(tab, _, url)| {
                        if visible.iter().any(|t| t.id == *tab) {
                            format!("Tab {tab} · {}", site(url))
                        } else {
                            format!("Tab {tab} · unavailable")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let mut source = format!("{} · {}", self.agent_name(&call.agent), level.label());
            if let Some(number) = self
                .ctx
                .strand
                .as_deref()
                .and_then(|id| self.task(&call.agent)?.helpers.of(id))
            {
                source.push_str(&format!(" · Strand {}", number + 1));
            }
            let detail = if let Resume::File(plan) = &resume {
                plan.preview()
            } else if let Resume::HandOff(detail) = &resume {
                format!(
                    "{target}\n{}\n{detail}",
                    call.arguments["reason"].as_str().unwrap_or_default()
                )
            } else if call.tool == tools::SIGN_IN {
                format!(
                    "{target}\nAllow the browser to fill and submit a saved login once. To choose a specific login instead, open Settings → {}. The agent cannot see the account or password.",
                    crate::product::VAULT
                )
            } else {
                match (target.is_empty(), payload.as_str()) {
                    (true, "{}") => "No arguments".into(),
                    (true, _) => payload,
                    (false, "{}") => target,
                    _ => format!("{target}\n{payload}"),
                }
            };
            self.as_call(call.id, |a| {
                a.note_on(
                    &call.agent,
                    call.connection,
                    "Review requested",
                    "",
                    &call.tool,
                    "",
                )
            });
            (source, detail, targets)
        };
        let id = self.next_request;
        self.next_request += 1;
        let timer = cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(LIFETIME).await;
            _ = agents.update(cx, |a, cx| a.finish_tool(id, Some(EXPIRED), cx));
        });
        let scope = self
            .task(&call.agent)
            .map(|t| if t.home != 0 { t.home } else { t.space })
            .or_else(|| targets.first().map(|t| t.1))
            .unwrap_or_else(|| self.browser.front_space());
        let owner = if matches!(resume, Resume::Local(_)) {
            self.local_access.owner(&call.agent).map(str::to_owned)
        } else {
            self.library_profile(scope).ok()
        };
        let source = match &owner {
            Some(profile) if !matches!(resume, Resume::Local(_)) => {
                format!("{source} · {}", self.local_profile_name(profile))
            }
            _ => source,
        };
        let review = Review {
            id,
            source,
            action: call.tool.clone(),
            reason,
            detail,
            confirm: resume.confirm(),
        };
        self.in_flight.approvals.push(Pending {
            call,
            targets,
            review,
            owner,
            resume,
            strand: self.ctx.strand.clone(),
            searched: self.ctx.searched,
            level,
            when: Instant::now(),
            _timer: timer,
        });
        cx.notify();
    }
    #[cfg(test)]
    pub(super) fn answer_tool(&mut self, id: u64, accept: bool, cx: &mut Context<Self>) {
        self.finish_tool(id, (!accept).then_some(DECLINED), cx);
    }
    fn finish_tool(&mut self, id: u64, refused: Option<Error>, cx: &mut Context<Self>) {
        if refused.is_none()
            && self
                .in_flight
                .approvals
                .iter()
                .any(|p| p.review.id == id && matches!(p.resume, Resume::Vault(_)))
        {
            return;
        }
        self.finish_review(id, refused, Self::continue_tool, cx);
    }
    fn finish_review(
        &mut self,
        id: u64,
        refused: Option<Error>,
        run: impl FnOnce(&mut Self, Call, Resume, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .in_flight
            .approvals
            .iter()
            .position(|p| p.review.id == id)
        else {
            return;
        };
        let pending = self.in_flight.approvals.remove(index);
        let call = pending.call;
        if let Some(why) = refused {
            return self.block_call(call, why, cx);
        }
        if pending.when.elapsed() >= LIFETIME {
            return self.block_call(call, EXPIRED, cx);
        }
        if let Resume::Local(plan) = pending.resume {
            return self.local_call(call, Some(plan), cx);
        }
        if !self.may_call(&call.agent)
            || pending
                .strand
                .as_deref()
                .is_some_and(|id| !self.may_call(id))
            || pending.level != self.tier_of(&call.agent, call.connection, call.id)
            || self
                .task(&call.agent)
                .is_some_and(|t| t.state == task::State::Stopped || t.deleted || t.dismissed)
            || if let Resume::File(plan) = &pending.resume {
                !self.file_still_allowed(&call, plan)
            } else if pending.resume.mandatory() {
                self.tool_policy
                    .matched(&call.tool)
                    .is_some_and(|r| r.decision == Decision::Deny)
                    || !self.can_review_change(
                        &call.agent,
                        call.connection,
                        call.id,
                        call.arguments["tab"].as_u64().unwrap_or_default(),
                        cx,
                    )
            } else {
                self.tool_policy
                    .for_call(&call.tool)
                    .is_none_or(|r| r.decision != Decision::Ask)
            }
            || !tools::has(
                pending.strand.as_deref().unwrap_or(&call.agent),
                &call.tool,
                self.shown(),
            )
            || self.target_state(&call, cx) != pending.targets
            || pending
                .targets
                .iter()
                .any(|(t, _, _)| self.in_field.contains(t) || self.held.contains_key(t))
        {
            return self.block_call(call, CHANGED, cx);
        }
        self.as_call(call.id, |a| {
            a.note_on(
                &call.agent,
                call.connection,
                "Approved once",
                "",
                &call.tool,
                "",
            );
            a.as_strand(pending.strand.as_deref().unwrap_or_default(), |a| {
                a.searching(pending.searched, |a| run(a, call, pending.resume, cx))
            });
        });
        cx.notify();
    }
    fn continue_tool(&mut self, call: Call, resume: Resume, cx: &mut Context<Self>) {
        match resume {
            Resume::Dispatch => self.dispatch_checked(call, cx),
            Resume::File(plan) => self.finish_file(call, *plan, cx),
            Resume::Local(_) | Resume::Vault(_) => self.block_call(call, CHANGED, cx),
            Resume::Copy(note) => self.after_copy_review(call, note, cx),
            Resume::HandOff(_) => self.dispatch_checked(call, cx),
            Resume::Change(act) if act.action == "request" => self.send(*act, true, cx),
            Resume::Change(act) => self.run(*act, cx),
        }
    }
    pub(super) fn block_batch(&self, tool: &str) -> Option<Error> {
        match self.tool_policy.matched(tool)?.decision {
            Decision::Allow => None,
            Decision::Deny => Some(BLOCK),
            Decision::Ask => Some("Submit this step on its own so the user can review it."),
        }
    }
    pub(super) fn connector_rule(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let key = format!("mcp.{}", name.to_ascii_lowercase());
        if self
            .tool_policy
            .matched(&key)
            .is_some_and(|r| r.decision == Decision::Deny)
        {
            self.note_on("user", 0, "Tool policy", "", &key, BLOCK);
            cx.notify();
            return Err(BLOCK);
        }
        Ok(()) // Connectors require an additional explicit decision on every call.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn deny_is_stronger_than_ask_is_stronger_than_allow() {
        let mut policy = Policy::default();
        for (s, d) in [
            ("read_file", Decision::Allow),
            ("read_*", Decision::Ask),
            ("*_file", Decision::Deny),
            ("mcp.*", Decision::Deny),
            ("*", Decision::Allow),
        ] {
            policy.rules.push(Rule::new(s, d).unwrap());
        }
        for rev in [false, true] {
            if rev {
                policy.rules.reverse();
            }
            let read = Policy::read(Some(&json!(policy.rules)));
            assert!(!read.invalid);
            for (name, d) in [
                ("read_file", Decision::Deny),
                ("read_page", Decision::Ask),
                ("list_tabs", Decision::Allow),
                ("mcp.new", Decision::Deny),
            ] {
                assert_eq!(read.matched(name).unwrap().decision, d);
            }
        }
    }
    #[test]
    fn damaged_policy_never_grants_new_access() {
        for value in [
            json!({"*":"allow"}),
            json!([{"pattern":"a*b*c","decision":"allow"}]),
            json!(["no"]),
        ] {
            let read = Policy::read(Some(&value));
            assert!(read.invalid);
            assert_eq!(read.matched("open_tab").unwrap().decision, Decision::Deny);
        }
        assert!(Rule::new("lst_tabs", Decision::Allow).is_err());
        assert!(
            Rule::new("LiSt_*", Decision::Ask)
                .unwrap()
                .matches("list_tabs")
        );
        assert!(
            !Rule::new("mcp.a*a", Decision::Ask)
                .unwrap()
                .matches("mcp.a")
        );
    }
}
