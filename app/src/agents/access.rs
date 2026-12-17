use gpui::Context;

use super::hooks::HookEvent;
use super::tier::{self, Stop, Tier, Why};
use super::tool::wait::Event;
use super::{
    Act, Agents, CHANGES_ASK, DOWNLOADS, FENCED, Refused, UNSAVED, act_of, offered, page, site,
    tools,
};

pub const ACCESS_ACTION: &str = "access";

pub(super) const ACTS: [&str; 5] = ["click", "type", "select_option", "press_key", "drag"];

pub(super) const IN_USE_ANSWERS: [&str; 35] = [
    "read_file",
    "edit_file",
    "list_tabs",
    "your_tabs",
    "open_your_tab",
    "list_profiles",
    "list_split",
    "open_tab",
    "snapshot",
    "read_page",
    "page_log",
    super::offered::LIST,
    "scroll",
    "screenshot",
    "wait",
    "check",
    tools::WAIT_FOR_EVENT,
    "request",
    "run_steps",
    "close_tab",
    "remove_tab",
    "pin_tab",
    "unpin_tab",
    "split_tabs",
    "add_to_split",
    "separate_tab",
    "sort_tabs_by_site",
    "put_in_folder",
    "hand_off",
    "give_tab_to_user",
    "ask_for_tab",
    "ask",
    "title",
    "done",
    "finish",
];

fn in_use_action(tool: &str) -> &'static str {
    match tool {
        "navigate" => "navigate",
        "click" | "click_at" => "click",
        "type" | "type_at" => "type",
        "drag" => "drag",
        "select" => "select_option",
        "press_key" => "press_key",
        "upload" => "upload",
        _ => "act",
    }
}

impl Agents {
    pub(super) fn in_use_call(
        &mut self,
        by: (&str, u64, u64),
        tool: &str,
        arguments: &serde_json::Value,
        reply: &std::sync::mpsc::Sender<super::ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        if IN_USE_ANSWERS.contains(&tool) {
            return false;
        }
        let mut tabs = tools::tabs_named(arguments);
        if tabs.is_empty() && !tools::NO_TAB_OF_ITS_OWN.contains(&tool) {
            tabs.extend(self.default_tab(by.0, by.1, cx).ok());
        }
        (tabs.into_iter()).any(|tab| self.stopped_in_use(by, tool, tab, reply, cx))
    }

    pub(super) fn stopped_in_use(
        &mut self,
        (agent, connection, call): (&str, u64, u64),
        tool: &str,
        tab: u64,
        reply: &std::sync::mpsc::Sender<super::ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        if IN_USE_ANSWERS.contains(&tool) || !self.browser.in_use(tab, cx) {
            return false;
        }
        if self.held.contains_key(&tab)
            || self.off_limits(agent, tab, cx).is_some()
            || !self
                .agent_tabs_seen(agent, cx)
                .iter()
                .any(|seen| seen.id == tab)
        {
            return false;
        }
        let mut act = act_of(agent, connection, call, tab, reply.clone());
        let tier = (self.judged_task(&act)).map_or(Tier::default(), |task| task.tier);
        if tier.allows(Why::InUse) {
            return false;
        }
        let site = site(&self.browser.tab(tab, cx).url);
        let why = match self.said_never(agent, &site) {
            true => Why::Never,
            false => Why::InUse,
        };
        (act.action, act.what) = (in_use_action(tool), tool.into());
        self.stopped(act, site, why, tier, cx);
        true
    }

    pub(super) fn tier_of(&self, agent: &str, connection: u64, call: u64) -> Tier {
        self.acting_task(agent, connection, call)
            .map_or(Tier::default(), |task| task.tier)
    }

    pub(super) fn judged_task(&self, act: &Act) -> Option<&super::task::Task> {
        (self.page_task(&act.agent, act.page()))
            .or_else(|| self.acting_task(&act.agent, act.connection, act.call))
    }

    pub(super) fn entry_tier(&self, agent: &str, connection: u64, tab: u64) -> Tier {
        let own = || self.tier_of(agent, connection, 0);
        (self.page_task(agent, tab)).map_or_else(own, |task| task.tier)
    }

    pub(super) fn why_of(
        act: &Act,
        sensitive: Option<Why>,
        why: Option<&'static str>,
    ) -> Option<Why> {
        match (why, sensitive) {
            (Some(FENCED), _) => Some(Why::Fenced),
            (Some(page::PERMISSION), _) => Some(Why::Permission),
            (Some(page::UNVERIFIED_FORM), _) => Some(sensitive.unwrap_or(Why::Act)),
            (Some(page::ORDER), _) => Some(Why::Order),
            (Some(page::SENDS), Some(sensitive)) => Some(sensitive),
            (Some(page::SENDS), None) => Some(Why::Message),
            (Some(DOWNLOADS), _) => Some(Why::Download),
            (Some(UNSAVED | page::DELETES), _) => Some(Why::Discard),
            (Some(CHANGES_ASK), _) => Some(Why::Request),
            (Some(offered::RUNS_PAGE_CODE), sensitive) => Some(sensitive.unwrap_or(Why::Act)),
            (Some(_), sensitive) => Some(sensitive.unwrap_or(Why::Sensitive)),
            (None, Some(sensitive)) if ACTS.contains(&act.action) => Some(sensitive),
            (None, _) if ACTS.contains(&act.action) => Some(Why::Act),
            (None, _) => None,
        }
    }

    pub(super) fn said_never(&self, agent: &str, site: &str) -> bool {
        let answers = self.grants.get(&self.answers_of(agent));
        answers.and_then(|sites| sites.get(site)) == Some(&false)
    }

    pub(super) fn said_always(&self, agent: &str, site: &str, why: Why) -> bool {
        let covered = why.allows_site_grant();
        let answers = self.grants.get(&self.answers_of(agent));
        covered && answers.and_then(|sites| sites.get(site)) == Some(&true)
    }

    pub fn allow_site(&mut self, key: &str, site: &str, cx: &mut Context<Self>) {
        let site = tier::plain(site);
        if site.is_empty() {
            return;
        }
        let Some(stop) = self
            .task(key)
            .filter(|t| !t.private && !t.labels.restricted && !t.deleted && !t.dismissed)
            .and_then(|task| task.stops.iter().rfind(|s| !s.settled))
        else {
            return;
        };
        if stop.site != site
            || !stop.why.allows_site_grant()
            || self.said_never(&stop.agent, &site)
            || (stop.tab != 0
                && (super::site(&self.browser.tab(stop.tab, cx).url) != site
                    || self.came_to(stop.tab, cx).is_some()
                    || self.is_sensitive(&self.profile_of_tab(stop.tab, cx), &site)
                    || self.held.contains_key(&stop.tab)
                    || self.in_field.contains(&stop.tab)))
        {
            return;
        }
        let (who, tab) = (stop.agent.clone(), stop.tab);
        let answers = self.answers_of(&who);
        self.cancel_grant_reviews(&answers, Some(&site), cx);
        self.grants
            .entry(answers.clone())
            .or_default()
            .insert(site.clone(), true);
        self.save();
        log!("browser: agent {answers} always on {site}");
        self.answer_stops(vec![(who.clone(), tab)], Event::QuestionAnswered, cx);
        let Some(task) = self.task_mut(key) else {
            return cx.notify();
        };
        for stop in task
            .stops
            .iter_mut()
            .filter(|stop| stop.agent == who && stop.site == site && stop.why.allows_site_grant())
        {
            stop.settled = true;
        }
        let (agent, connection) = match &task.session {
            Some(session) => (who.clone(), session.connection),
            None => (task.agent.clone(), 0),
        };
        let runs = task.road.is_some() && task.ended.is_none();
        self.note_on(
            &agent,
            connection,
            ACCESS_ACTION,
            &site,
            "Always allowed",
            "",
        );
        if runs {
            let told = format!(
                "The user allows ordinary clicks, typing and downloads on {site}. Try again within your current permissions."
            );
            self.tell_task(key, told, true, cx);
        }
        cx.notify();
    }

    pub(super) fn stopped(
        &mut self,
        act: Act,
        site: String,
        why: Why,
        tier: Tier,
        cx: &mut Context<Self>,
    ) {
        if act.tab != 0
            && !self
                .agent_tabs_seen(&act.agent, cx)
                .iter()
                .any(|tab| tab.id == act.tab)
        {
            match self.may_act(&act.agent, act.tab, act.action, cx) {
                Err(refused) => return self.refuse(act, &site, refused, cx),
                Ok(()) if act.action == "request" => return self.send(act, false, cx),
                Ok(()) => {}
            }
        }
        let at = match act.asks.is_empty() {
            true => tier::plain(&site),
            false => tier::plain(&act.asks),
        };
        let (doing, kind) = (self.acting_task(&act.agent, act.connection, act.call))
            .and_then(|task| task.trace.iter().rfind(|step| step.call == act.call))
            .map(|step| {
                let bare = tools::Did {
                    tool: step.did.tool.clone(),
                    site: tier::plain(&site),
                    ..Default::default()
                };
                let now = |did| lowered(&tools::step_title(did, tools::Tense::Now));
                (now(&step.did), now(&bare))
            })
            .unwrap_or_default();
        let key = self.judged_task(&act).map(|task| task.agent.clone());
        let pays = why == Why::Order
            && (self.outlines.get(&act.tab))
                .is_some_and(|outline| outline.asks_for_card(act.element));
        let tab = act.page();
        let mut asked = false;
        if let Some(task) = key.as_deref().and_then(|key| self.task_mut(key)) {
            let (after, traced) = (task.messages.len(), task.trace.len());
            match (task.stops.iter_mut()).find(|stop| stop.same(&act.agent, tab, &at, why, tier)) {
                Some(stop) => stop.count += 1,
                None => {
                    asked = true;
                    task.stops.push(Stop {
                        agent: act.agent.clone(),
                        tab,
                        at: at.clone(),
                        site: tier::plain(&site),
                        doing,
                        kind,
                        why,
                        tier,
                        count: 1,
                        appeared: std::time::Instant::now(),
                        after,
                        traced,
                        settled: false,
                        pays,
                    })
                }
            }
        }
        if asked {
            self.hook(
                HookEvent::AgentAsked,
                &act.agent,
                (act.connection, act.call),
                cx,
            );
        }
        log!(
            "browser: agent {} stopped {why:?} at {}: {at}",
            act.agent,
            tier.label()
        );
        let named = match why {
            Why::Fenced => (self.fence_in(&self.fence_profile(&act, cx), &site))
                .unwrap_or_else(|| site.clone()),
            _ => site.clone(),
        };
        let refused = Refused {
            told: Some(tier::told(why, tier, &act.what, &named)),
            ..Refused::of(tools::Kind::Outside, tier::why_line(why, tier, &named))
        };
        self.refuse(act, &site, refused, cx);
    }

    pub fn set_tier(&mut self, key: &str, tier: Tier, cx: &mut Context<Self>) {
        let Some(task) = self.task(key) else {
            return;
        };
        let (from, ended) = (task.tier, task.ended.is_some());
        if from == tier {
            return;
        }
        let asked = open_stops(task);
        let principal = task
            .session
            .as_ref()
            .map(|s| s.agent.clone())
            .unwrap_or_else(|| key.to_string());
        self.cancel_agent_reviews(&principal, cx);
        let Some(task) = self.task_mut(key) else {
            return;
        };
        task.tier = tier;
        task.file_version += 1;
        if tier == Tier::Look
            && let Some(session) = &mut task.folder_session
        {
            session.writable = false;
        }
        if ended {
            task.picked_from.get_or_insert(from);
        }
        let Some(task) = self.task_mut(key) else {
            return;
        };
        for stop in &mut task.stops {
            stop.settled = true;
        }
        let (agent, connection) = match &task.session {
            Some(session) => (session.agent.clone(), session.connection),
            None => (task.agent.clone(), 0),
        };
        let runs = task.road.is_some();
        let made = super::lines::Happened::TierChanged { from, to: tier };
        self.place_in(key, made);
        log!(
            "browser: task {key} access {} to {}",
            from.label(),
            tier.label()
        );
        let changed = tier::changed_logged(from, tier);
        self.note_on(&agent, connection, ACCESS_ACTION, "", &changed, "");
        let answer = match tier > from {
            true => Event::QuestionAnswered,
            false => Event::QuestionRefused,
        };
        self.answer_stops(asked, answer, cx);
        if runs && !ended {
            self.tell_task(key, tier::changed_turn(from, tier), tier > from, cx);
        }
        cx.notify();
    }

    pub fn keep_access(&mut self, key: &str, cx: &mut Context<Self>) {
        let asked = self.task(key).map(open_stops).unwrap_or_default();
        self.answer_stops(asked, Event::QuestionRefused, cx);
        let Some(task) = self.task_mut(key) else {
            return;
        };
        let open = task.stops.iter_mut().filter(|stop| !stop.settled);
        let kept = open.map(|stop| stop.settled = true).count();
        if kept == 0 {
            return;
        }
        let tier = task.tier;
        let (agent, connection) = match &task.session {
            Some(session) => (session.agent.clone(), session.connection),
            None => (task.agent.clone(), 0),
        };
        log!("browser: task {key} access kept at {}", tier.label());
        let kept = format!("Kept at {}", tier.label());
        self.note_on(&agent, connection, ACCESS_ACTION, "", &kept, "");
        cx.notify();
    }

    fn answer_stops(&mut self, asked: Vec<(String, u64)>, event: Event, cx: &mut Context<Self>) {
        for (agent, tab) in asked {
            self.agent_event(&agent, tab, event, "", cx);
        }
    }

    pub(super) fn just_stopped(&self, key: &str) -> bool {
        (self.task(key).into_iter().flat_map(|task| &task.stops))
            .any(|stop| !stop.settled && stop.appeared.elapsed() < tier::PROTECT)
    }

    pub fn stops(&self, key: &str) -> Vec<Stop> {
        (self.task(key).into_iter())
            .flat_map(|task| task.stops.iter().filter(|stop| !stop.settled).cloned())
            .collect()
    }
}

fn open_stops(task: &super::task::Task) -> Vec<(String, u64)> {
    let mut asked: Vec<(String, u64)> = Vec::new();
    for stop in task.stops.iter().filter(|stop| !stop.settled) {
        if !asked.iter().any(|(agent, _)| *agent == stop.agent) {
            asked.push((stop.agent.clone(), stop.tab));
        }
    }
    asked
}

fn lowered(text: &str) -> String {
    let mut chars = text.chars();
    (chars.next())
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}
