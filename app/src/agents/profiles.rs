use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::mpsc;

use gpui::{App, Context};
use serde_json::{Value, json};

use super::{Act, Agents, Refused, ToolResult, is_task, name};
use crate::product::PRODUCT;

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: u64,
    pub folder: String,
    pub name: String,
}

pub const THREADS: &str = "threads";

pub const MAY_USE: &str = "Profiles it may use";
pub const THREADS_MAY_USE: &str = "Profiles threads may use";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    History,
    Window,
    First,
    Asked,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenedIn {
    pub profile: String,
    pub why: String,
}

impl OpenedIn {
    pub fn card_line(&self) -> String {
        format!("In {}, {}", self.profile, self.why)
    }

    pub fn log_line(&self, app: Option<&str>, site: &str) -> String {
        match app {
            Some(app) => format!("{app} opened {site} in {} · {}", self.profile, self.why),
            None => format!("Opened {site} in {} · {}", self.profile, self.why),
        }
    }
}

pub fn one_stays_on(app: Option<&str>) -> String {
    match app {
        Some(app) => format!("One stays on. To stop {app}, disconnect it."),
        None => "One stays on. To stop this app, disconnect it.".into(),
    }
}

pub fn threads_one_stays_on() -> String {
    format!("One stays on. To stop threads, turn off “Let your assistant use {PRODUCT}”.")
}

pub fn cant_use(thread: bool, profile: &str) -> String {
    match thread {
        true => format!(
            "This task can't use “{profile}”. The user chooses the profiles tasks may use in \
             Settings › Threads."
        ),
        false => format!(
            "This app can't use “{profile}”. The user chooses the profiles it may use in \
             Settings › Providers."
        ),
    }
}

pub const PROFILE_ARGUMENT: &str = "profile is a profile's name, from list_profiles.";

#[derive(Clone, Debug)]
struct Chosen {
    profile: Profile,
    why: Why,
}

#[derive(Default)]
pub(super) struct Profiles {
    pub(super) command: Option<String>,
    pub(super) save_command_tasks: bool,
    after: u64,
    off: HashMap<String, BTreeSet<String>>,
    chosen: HashMap<(String, u64), Chosen>,
    picking: HashMap<u64, (Act, String)>,
    loading: Vec<Act>,
    unopened: HashSet<u64>,
    opened: HashMap<u64, OpenedIn>,
}

impl Profiles {
    pub(super) fn saved(&self) -> Value {
        let off: serde_json::Map<String, Value> = (self.off.iter())
            .filter(|(_, off)| !off.is_empty())
            .map(|(key, off)| (key.clone(), json!(off)))
            .collect();
        Value::Object(off)
    }

    pub(super) fn load(&mut self, saved: Option<&Value>) {
        let saved = saved.and_then(Value::as_object).into_iter().flatten();
        self.off = (saved.filter_map(|(key, off)| {
            let off = off.as_array()?.iter().filter_map(Value::as_str);
            Some((key.clone(), off.map(str::to_owned).collect()))
        }))
        .collect();
    }
}

fn list_key(agent: &str) -> &str {
    match is_task(agent) {
        true => THREADS,
        false => agent,
    }
}

impl Agents {
    pub fn save_command_tasks(&self) -> bool {
        self.profiles.save_command_tasks
    }

    pub fn set_save_command_tasks(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.profiles.save_command_tasks != on {
            self.profiles.save_command_tasks = on;
            self.save();
            cx.notify();
        }
    }

    pub fn command_profile(&self) -> Option<&str> {
        self.profiles.command.as_deref()
    }

    pub fn set_command_profile(&mut self, profile: Option<&str>, cx: &mut Context<Self>) -> bool {
        let key = super::Client::Command.id();
        if self.command_profile() == profile {
            return true;
        }
        if profile.is_some_and(|p| !self.allowed_profiles(key).iter().any(|a| a.folder == p)) {
            return false;
        }
        self.profiles.after = super::server::next_call();
        self.forget_waiting(key, None, cx);
        self.cancel_agent_reviews(key, cx);
        self.session_stopped(key, cx);
        if let Some((server, _)) = &self.server {
            server.disconnect(key);
        }
        self.current.retain(|(who, _), _| who != key);
        self.profiles.chosen.retain(|(who, _), _| who != key);
        self.profiles.command = profile.map(str::to_owned);
        if let Some(sites) = self.grants.get_mut(key) {
            sites.retain(|_, allow| !*allow);
        }
        if let Some(target) = profile {
            for p in self.browser.profiles() {
                if p.folder != target {
                    self.hand_back_profile(key, &p.folder, cx);
                }
            }
        }
        self.note(key, 0, "command_profile", "", "");
        self.save();
        cx.notify();
        true
    }

    pub(super) fn target_profiles(&self, agent: &str) -> Vec<Profile> {
        let mut allowed = self.allowed_profiles(list_key(agent));
        if agent == super::Client::Command.id()
            && let Some(target) = self.command_profile()
        {
            allowed.retain(|p| p.folder == target);
        }
        allowed
    }

    pub(super) fn command_space_allowed(&self, agent: &str, space: u64) -> bool {
        agent != super::Client::Command.id()
            || self.command_profile().is_none_or(|target| {
                space != 0
                    && !self.browser.private_space(space)
                    && self.browser.space_profile(space) == target
            })
    }

    pub(super) fn check_command_target(&self, call: &super::Call, cx: &App) -> bool {
        if call.agent != super::Client::Command.id() {
            return true;
        }
        if call.id != 0 && call.id < self.profiles.after {
            return false;
        }
        if self.command_profile().is_none() {
            return true;
        }
        !self.target_profiles(&call.agent).is_empty()
            && self
                .tabs_of(call)
                .iter()
                .all(|tab| self.command_space_allowed(&call.agent, self.browser.space_of(*tab, cx)))
    }

    pub fn several_profiles(&self) -> bool {
        self.browser.profiles().len() > 1
    }

    pub fn profile_choices(&self, key: &str) -> Vec<(Profile, bool)> {
        let allowed = self.allowed_profiles(key);
        (self.browser.profiles().into_iter())
            .map(|profile| {
                let on = allowed.contains(&profile);
                (profile, on)
            })
            .collect()
    }

    pub fn allowed_profiles(&self, key: &str) -> Vec<Profile> {
        let profiles = self.browser.profiles();
        let off = self.profiles.off.get(key);
        let allowed: Vec<Profile> = (profiles.iter())
            .filter(|profile| off.is_none_or(|off| !off.contains(&profile.folder)))
            .cloned()
            .collect();
        match allowed.is_empty() {
            true => profiles.into_iter().take(1).collect(),
            false => allowed,
        }
    }

    pub(super) fn threads_exclude(&self, folder: &str) -> bool {
        self.profiles
            .off
            .get(THREADS)
            .is_some_and(|off| off.contains(folder))
    }

    pub fn set_profile_allowed(
        &mut self,
        key: &str,
        folder: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let allowed = self.allowed_profiles(key);
        let has = allowed.iter().any(|profile| profile.folder == folder);
        if on == has || (!on && allowed.len() <= 1) {
            return;
        }
        let off = self.profiles.off.entry(key.to_string()).or_default();
        match on {
            true => off.remove(folder),
            false => off.insert(folder.to_string()),
        };
        if !on {
            self.cancel_profile_reviews(key, folder, cx);
            if key == THREADS {
                self.clear_remote_options(Some(folder));
                self.end_local_where(
                    |p, scope| {
                        p == folder
                            && matches!(
                                scope,
                                super::LocalScope::Tasks | super::LocalScope::Trigger
                            )
                    },
                    cx,
                );
                self.connectors.stop(Some(folder));
            }
            self.hand_back_profile(key, folder, cx);
        }
        self.save();
        cx.notify();
    }

    fn hand_back_profile(&mut self, key: &str, folder: &str, cx: &mut Context<Self>) {
        let agents: Vec<String> = match key {
            THREADS => (self.tasks.tasks.iter())
                .filter(|task| is_task(&task.agent))
                .map(|task| task.agent.clone())
                .collect(),
            agent => vec![agent.to_string()],
        };
        let user = self.browser.profile_space(folder);
        for agent in agents {
            let space = self.browser.agent_space_in(&agent, folder);
            if space == 0 {
                continue;
            }
            if user != 0 {
                for tab in self.browser.space_tab_ids(space, cx) {
                    self.browser.move_tab(tab, user, cx);
                }
            }
            if self.task(&agent).is_none_or(|task| task.space != space) {
                self.browser.delete_space(space, cx);
                self.profiles.unopened.remove(&space);
            }
        }
    }

    pub(super) fn profile_names(&self, agent: &str) -> String {
        let names: Vec<String> = (self.target_profiles(agent).into_iter())
            .map(|profile| profile.name)
            .collect();
        names.join("\n")
    }

    pub(super) fn tab_profile(&self, tab: u64, profiles: &[Profile], cx: &App) -> Option<String> {
        if profiles.len() < 2 {
            return None;
        }
        let folder = self.browser.space_profile(self.browser.space_of(tab, cx));
        (profiles.iter())
            .find(|profile| profile.folder == folder)
            .map(|profile| profile.name.clone())
    }

    pub(super) fn open_in_profile(
        &mut self,
        act: Act,
        host: String,
        arguments: &Value,
        cx: &mut Context<Self>,
    ) {
        let thread = is_task(&act.agent);
        let allowed = self.target_profiles(&act.agent);
        if allowed.is_empty() {
            return self.refuse(
                act,
                &host,
                Refused::new("Choose an available profile in Settings › Developers."),
                cx,
            );
        }
        match arguments.get("profile") {
            None | Some(Value::Null) => {}
            Some(Value::String(named)) => {
                return match allowed.iter().find(|profile| profile.name == *named) {
                    Some(profile) => self.chosen(act, host, profile.clone(), Why::Asked, cx),
                    None => {
                        let explanation = if act.agent == super::Client::Command.id() {
                            "This command can’t use that profile. Check the target in Settings › Developers.".to_owned()
                        } else {
                            cant_use(thread, named)
                        };
                        let refused = Refused::new(explanation);
                        self.refuse(act, &host, refused, cx)
                    }
                };
            }
            Some(_) => return self.refuse(act, &host, Refused::new(PROFILE_ARGUMENT), cx),
        }
        if thread {
            let own = self.task(&act.agent).map(|task| match task.space {
                0 => task.home,
                space => space,
            });
            let folder = own.map(|space| self.browser.space_profile(space));
            let listed = self.browser.profiles();
            if !listed
                .iter()
                .any(|profile| Some(&profile.folder) == folder.as_ref())
            {
                let mut act = act;
                let risk = self.opening(&mut act, &host, cx);
                return self.check(act, host, risk, cx);
            }
            let (profile, why) =
                match (allowed.iter()).find(|profile| Some(&profile.folder) == folder.as_ref()) {
                    Some(own) => (own.clone(), Why::Window),
                    None => (allowed[0].clone(), Why::First),
                };
            return self.chosen(act, host, profile, why, cx);
        }
        if !self.several_profiles()
            || (act.agent == super::Client::Command.id() && self.command_profile().is_some())
        {
            let profile = allowed[0].clone();
            return self.chosen(act, host, profile, Why::Window, cx);
        }
        let (window, _) = self.window_profile(&allowed);
        if self.fence_in(&window.folder, &host).is_some() {
            let (profile, why) = self.window_profile(&allowed);
            return self.chosen(act, host, profile, why, cx);
        }
        let request = self.next_request;
        self.next_request += 1;
        let ids: Vec<u64> = allowed.iter().map(|profile| profile.id).collect();
        let url = act.url.clone();
        self.profiles.picking.insert(request, (act, host));
        self.browser.pick_profile(&ids, &url, request);
    }

    pub fn profile_picked(&mut self, request: u64, profile: u64, cx: &mut Context<Self>) {
        let Some((act, host)) = self.profiles.picking.remove(&request) else {
            return;
        };
        let allowed = self.target_profiles(&act.agent);
        if allowed.is_empty() {
            return self.refuse(
                act,
                &host,
                Refused::new("Choose an available profile in Settings › Developers."),
                cx,
            );
        }
        let picked = allowed
            .iter()
            .find(|each| profile != 0 && each.id == profile);
        let (profile, why) = match picked {
            Some(picked) => (picked.clone(), Why::History),
            None => self.window_profile(&allowed),
        };
        self.chosen(act, host, profile, why, cx)
    }

    fn window_profile(&self, allowed: &[Profile]) -> (Profile, Why) {
        let front = self.browser.front_space();
        let folder =
            (!self.browser.private_space(front)).then(|| self.browser.space_profile(front));
        match (allowed.iter()).find(|each| Some(&each.folder) == folder.as_ref()) {
            Some(window) => (window.clone(), Why::Window),
            None => (allowed[0].clone(), Why::First),
        }
    }

    fn chosen(
        &mut self,
        mut act: Act,
        host: String,
        profile: Profile,
        why: Why,
        cx: &mut Context<Self>,
    ) {
        let key = (act.agent.clone(), act.call);
        self.profiles.chosen.insert(key, Chosen { profile, why });
        let risk = self.opening(&mut act, &host, cx);
        self.check(act, host, risk, cx);
    }

    pub(super) fn fence_profile(&self, act: &Act, cx: &App) -> String {
        match self.profiles.chosen.get(&(act.agent.clone(), act.call)) {
            Some(chosen) => chosen.profile.folder.clone(),
            None => self.act_profile(act, cx),
        }
    }

    pub(super) fn unchoose(&mut self, act: &Act) {
        self.profiles.chosen.remove(&(act.agent.clone(), act.call));
    }

    pub(super) fn open_chosen(&mut self, act: &Act, cx: &mut Context<Self>) -> Option<u64> {
        let key = (act.agent.clone(), act.call);
        let Some(chosen) = self.profiles.chosen.get(&key).cloned() else {
            if act.agent == super::Client::Command.id() && self.command_profile().is_some() {
                return None;
            }
            self.space(&act.agent, cx);
            return Some(self.browser.open_tab(&act.agent, 0, &act.url, cx));
        };
        if act.agent == super::Client::Command.id()
            && self.command_profile().is_some()
            && !self.target_profiles(&act.agent).contains(&chosen.profile)
        {
            return None;
        }
        let space = self.space_in(&act.agent, &chosen.profile, cx);
        let tab = self
            .browser
            .open_tab(&act.agent, chosen.profile.id, &act.url, cx);
        if tab == 0 && self.profiles.unopened.contains(&space) {
            return None;
        }
        self.profiles.unopened.remove(&space);
        self.profiles.chosen.remove(&key);
        if tab != 0 && self.several_profiles() {
            let why = self.why_words(&act.agent, chosen.why);
            let opened = OpenedIn {
                profile: chosen.profile.name,
                why,
            };
            self.trace_opened_in(&act.agent, act.call, &opened);
            self.profiles.opened.insert(tab, opened);
        }
        Some(tab)
    }

    fn trace_opened_in(&mut self, agent: &str, call: u64, opened: &OpenedIn) {
        let line = opened.card_line();
        for task in self.tasks.tasks.iter_mut().rev() {
            let theirs = task.agent == agent
                || (task.session.as_ref()).is_some_and(|session| session.has(agent));
            let step = (task.trace.iter_mut().rev()).find(|step| {
                step.call == call && step.did.tool == "open_tab" && step.opened_in.is_none()
            });
            if let Some(step) = step.filter(|_| theirs) {
                step.opened_in = Some(line.into());
                return;
            }
        }
    }

    pub(super) fn logged_in(&mut self, opened: Option<OpenedIn>) {
        let Some(opened) = opened else {
            return;
        };
        let id = self.logged;
        for entry in self.log.iter_mut().rev() {
            let found = match entry.id == id {
                true => Some(entry),
                false => entry.steps.iter_mut().find(|step| step.id == id),
            };
            if let Some(found) = found {
                found.opened_in = Some(opened);
                return;
            }
        }
    }

    fn why_words(&self, agent: &str, why: Why) -> String {
        match why {
            Why::History => "where you last used it".into(),
            Why::Window => "your current window's profile".into(),
            Why::First => "the first allowed profile".into(),
            Why::Asked if is_task(agent) => "as the thread asked".into(),
            Why::Asked if self.nameless(agent) => "as the app asked".into(),
            Why::Asked => format!("as {} asked", self.agent_name(agent)),
        }
    }

    fn space_in(&mut self, agent: &str, profile: &Profile, cx: &mut Context<Self>) -> u64 {
        let space = self.browser.agent_space_in(agent, &profile.folder);
        if space != 0 {
            return space;
        }
        let first = self.browser.agent_spaces(agent).is_empty();
        let home = self.task(agent).map(|task| (task.name.clone(), task.home));
        let made = match home {
            Some((_, home)) if first && self.browser.space_profile(home) == profile.folder => {
                self.space(agent, cx)
            }
            Some((named, _)) => {
                let made = self.browser.make_agent_space(agent, &named, profile.id, cx);
                if first {
                    self.task_space_made(agent, made);
                }
                made
            }
            None => {
                let named = self.space_name(agent, profile);
                let made = self.browser.make_agent_space(agent, &named, profile.id, cx);
                if first {
                    self.client_space_made(agent, made);
                }
                made
            }
        };
        let started = self.browser.profiles().first().map(|first| first.id);
        if made != 0 && started != Some(profile.id) {
            self.profiles.unopened.insert(made);
        }
        made
    }

    pub(super) fn space_name(&self, agent: &str, profile: &Profile) -> String {
        match self.several_profiles() {
            true => format!("{} · {}", name(agent), profile.name),
            false => name(agent).to_string(),
        }
    }

    pub(super) fn park_open(&mut self, act: Act) {
        self.profiles.loading.push(act);
    }

    pub fn profiles_loaded(&mut self, cx: &mut Context<Self>) {
        self.fence_moved(cx);
        for act in std::mem::take(&mut self.profiles.loading) {
            self.run(act, cx);
        }
    }

    pub(super) fn forget_opens(
        &mut self,
        gone: impl Fn(&str, u64) -> bool,
    ) -> Vec<mpsc::Sender<ToolResult>> {
        let picking = (self.profiles.picking)
            .extract_if(|_, (act, _)| gone(&act.agent, act.connection))
            .map(|(_, (act, _))| act.reply);
        let loading = (self.profiles.loading)
            .extract_if(.., |act| gone(&act.agent, act.connection))
            .map(|act| act.reply);
        picking.chain(loading).collect()
    }

    pub fn opened_in(&self, tab: u64) -> Option<&OpenedIn> {
        self.profiles.opened.get(&tab)
    }

    pub(super) fn profile_tab_closed(&mut self, tab: u64) {
        self.profiles.opened.remove(&tab);
    }
}
