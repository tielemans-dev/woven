use std::sync::mpsc;

use gpui::{App, Context, SharedString};
use serde_json::Value;

use crate::agents::tier::{Tier, Why};
use crate::agents::{
    Act, Agents, Closed, Closing, Gone, TabInfo, ToolResult, act_of, held, site, tools,
};
use crate::broom;

pub use woven_agents::task::handed::{ARCHIVED, FOLDERED, GIVEN_BACK, HANDED, TAKEN_BACK, entry};

const FOLDER_NAME: &str = "folder is the folder's name: plain text of 24 characters at most, such as \u{201c}Trip to Lisbon\u{201d}.";
const FOLDER_TABS: &str =
    "tabs is a list of the tabs the user handed you for this task, by their ids from list_tabs.";
const FOLDER_MOST: &str =
    "You've named 8 folders for this task already. Put these tabs into one of those.";

pub const RETURNED: &str =
    "The user returned this tab to their own tabs. You can no longer access it.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum By {
    User,
    Thread,
    Ended,
}

#[derive(Clone, Default, PartialEq)]
pub struct Picked {
    space: u64,
    tabs: Vec<u64>,
}

impl Picked {
    pub(crate) fn of_chips(space_in_view: u64, tabs: Vec<u64>) -> Self {
        let mut picked = Vec::with_capacity(tabs.len());
        for tab in tabs {
            if !picked.contains(&tab) {
                picked.push(tab);
            }
        }
        Self {
            space: space_in_view,
            tabs: picked,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn tabs(&self) -> &[u64] {
        &self.tabs
    }
}

impl std::fmt::Debug for Picked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picked({})", self.tabs.len())
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Reply {
    pub text: SharedString,
    pub tabs: Picked,
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.text, f)?;
        match self.tabs.is_empty() {
            true => Ok(()),
            false => write!(f, " with {:?}", self.tabs),
        }
    }
}

impl From<SharedString> for Reply {
    fn from(text: SharedString) -> Self {
        Self {
            text,
            tabs: Picked::default(),
        }
    }
}

impl From<String> for Reply {
    fn from(text: String) -> Self {
        SharedString::from(text).into()
    }
}

impl From<&str> for Reply {
    fn from(text: &str) -> Self {
        SharedString::from(text.to_string()).into()
    }
}

#[derive(Clone, PartialEq)]
pub struct Chip {
    pub tab: u64,
    pub title: SharedString,
    pub handed: bool,
}

impl std::fmt::Debug for Chip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Chip({}, {})", self.tab, self.handed)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Waiting(u64);

impl std::fmt::Debug for Waiting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waiting")
    }
}

pub const NEW_THREAD: &str = "New Thread";

pub fn titled(own: SharedString, first: Option<&SharedString>) -> SharedString {
    match (own.is_empty(), first) {
        (false, _) => own,
        (true, Some(first)) => first.clone(),
        (true, None) => SharedString::new_static(NEW_THREAD),
    }
}

#[derive(Default)]
pub(in crate::agents) struct Sends {
    chips: Vec<(usize, Vec<Chip>)>,
    first: Option<SharedString>,
    held: Vec<(Waiting, Reply, Vec<SharedString>)>,
    waited: u64,
    unsent: Vec<Reply>,
    came_back: Vec<(u64, Option<String>)>,
    users: Vec<u64>,
}

impl Sends {
    fn gave(&mut self, tab: u64) {
        if !self.users.contains(&tab) {
            self.users.push(tab);
        }
    }

    pub(super) fn was_users(&self, tab: u64) -> bool {
        self.users.contains(&tab)
    }

    pub(super) fn had_users(&self) -> bool {
        !self.users.is_empty()
    }

    pub(super) fn holds(&self, tabs: &Picked, waits_on_user: bool) -> bool {
        !self.held.is_empty() || (!tabs.is_empty() && !waits_on_user)
    }

    pub(super) fn hold(&mut self, reply: Reply, titles: Vec<SharedString>) {
        self.held.push((Waiting(self.waited), reply, titles));
        self.waited += 1;
    }

    pub(super) fn take_held(&mut self) -> Vec<(Reply, Vec<SharedString>)> {
        let held = std::mem::take(&mut self.held).into_iter();
        held.map(|(_, reply, titles)| (reply, titles)).collect()
    }

    pub(super) fn replied(&mut self) {
        self.came_back.clear();
    }

    fn unhold(&mut self, which: Waiting) -> bool {
        let Some(at) = self.held.iter().position(|(held, ..)| *held == which) else {
            return false;
        };
        let (_, reply, _) = self.held.remove(at);
        self.unsent.push(reply);
        true
    }

    fn not_given(&mut self) {
        let held = self.held.drain(..);
        self.unsent.extend(held.map(|(_, reply, _)| reply));
    }

    pub(super) fn first(&self) -> Option<&SharedString> {
        self.first.as_ref()
    }

    pub(super) fn showed(&mut self, said: usize, chips: Vec<Chip>) {
        if said == 0 {
            let first = chips.iter().find(|chip| chip.handed);
            let title = first.map(|chip| super::as_title(chip.title.trim()));
            self.first = title.filter(|title| !title.is_empty()).map(Into::into);
        }
        if !chips.is_empty() {
            self.chips.push((said, chips));
        }
    }

    pub(super) fn told_again(&self, said: usize) -> Option<String> {
        let chips = self.chips.iter().find(|(which, _)| *which == said);
        added(chips.map_or(0, |(_, chips)| {
            chips.iter().filter(|chip| chip.handed).count()
        }))
    }
}

struct Handed {
    agent: String,
    tab: u64,
    from: u64,
    folder: Option<String>,
}

#[derive(Default)]
pub(in crate::agents) struct Records {
    held: Vec<Handed>,
    waiting: Vec<Handed>,
}

fn told(tabs: &[TabInfo]) -> Option<String> {
    let added = added(tabs.len())?;
    Some(format!("{added}\n{}", tools::tab_list(tabs, None, &[])))
}

fn added(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("The user added one of their tabs to your pages.".to_string()),
        n => Some(format!("The user added {n} of their tabs to your pages.")),
    }
}

pub(super) fn with_told(words: String, told: Option<String>) -> String {
    match (words.is_empty(), told) {
        (_, None) => words,
        (true, Some(told)) => told,
        (false, Some(told)) => format!("{words}\n\n{told}"),
    }
}

impl Agents {
    pub(super) fn hand_tabs(
        &mut self,
        agent: &str,
        picked: Picked,
        cx: &mut Context<Self>,
    ) -> Vec<(u64, bool)> {
        let Picked { space, tabs } = picked;
        let mut handed = Vec::with_capacity(tabs.len());
        for tab in tabs {
            handed.push((tab, self.hand_tab(agent, space, tab, cx)));
        }
        handed
    }

    fn hand_tab(&mut self, agent: &str, from: u64, tab: u64, cx: &mut Context<Self>) -> bool {
        if !self.may_hand(agent, from, tab, cx) {
            return false;
        }
        let site = site(&self.browser.tab(tab, cx).url);
        let space = self.space(agent, cx);
        if !self.browser.give_tab(tab, space, cx) {
            return false;
        }
        self.unkept.mark(tab);
        self.gone.remove(&tab);
        let agent = agent.to_string();
        self.tasks.handed.held.push(Handed {
            agent: agent.clone(),
            tab,
            from,
            folder: None,
        });
        if let Some(task) = self.task_mut(&agent) {
            task.sends.gave(tab);
        }
        self.note_page(&agent, (0, tab), HANDED, &site, "");
        cx.notify();
        true
    }

    fn may_hand(&self, agent: &str, from: u64, tab: u64, cx: &App) -> bool {
        (self.thread_space(agent)).is_some_and(|own| self.fits(own, from, tab, cx))
    }

    fn thread_space(&self, agent: &str) -> Option<u64> {
        let thread =
            (self.task(agent)).filter(|task| task.cli().is_some() && task.session.is_none());
        let task = thread.filter(|_| self.threads())?;
        Some(match task.space {
            0 => task.home,
            space => space,
        })
    }

    fn fits(&self, own: u64, from: u64, tab: u64, cx: &App) -> bool {
        self.space_fits(own, from) && self.tab_fits(from, tab, cx)
    }

    fn space_fits(&self, own: u64, from: u64) -> bool {
        !self.browser.private_space(from)
            && self.browser.space_profile(from) == self.browser.space_profile(own)
    }

    fn tab_fits(&self, from: u64, tab: u64, cx: &App) -> bool {
        let fenced = || {
            self.fence_of(tab, &site(&self.browser.tab(tab, cx).url), cx)
                .is_some()
        };
        self.browser.shows(tab, from, cx)
            && self.browser.off_limits(tab, cx).is_none()
            && !fenced()
            && self.browser.may_be_given(tab, cx)
    }

    pub fn still_fits(&self, agent: Option<&str>, tab: u64, space_in_view: u64, cx: &App) -> bool {
        !(self.fits_among(agent, space_in_view, &[tab], cx)).is_empty()
    }

    pub fn fits_among(
        &self,
        agent: Option<&str>,
        space_in_view: u64,
        tabs: &[u64],
        cx: &App,
    ) -> Vec<u64> {
        let own = match agent {
            Some(agent) => self.thread_space(agent),
            None => self.threads().then_some(space_in_view),
        };
        if !own.is_some_and(|own| self.space_fits(own, space_in_view)) {
            return Vec::new();
        }
        let fits = |tab: &u64| self.tab_fits(space_in_view, *tab, cx);
        tabs.iter().copied().filter(fits).collect()
    }

    pub(super) fn any_to_hand(&self, home: u64, picked: &Picked, cx: &App) -> bool {
        let fits = |tab: &u64| self.fits(home, picked.space, *tab, cx);
        self.threads() && picked.tabs.iter().any(fits)
    }

    pub(super) fn titles_of(&self, picked: &Picked, cx: &App) -> Vec<SharedString> {
        let title = |tab: &u64| self.browser.tab(*tab, cx).title.into();
        picked.tabs.iter().map(title).collect()
    }

    pub(super) fn hand_with_message(
        &mut self,
        agent: &str,
        picked: Picked,
        titles: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) -> (Vec<Chip>, Option<String>) {
        let handed = self.hand_tabs(agent, picked, cx);
        let told = self.told_of_handed(agent, &handed, cx);
        let chips = (handed.into_iter().zip(titles))
            .map(|((tab, handed), title)| Chip { tab, title, handed })
            .collect();
        (chips, told)
    }

    pub fn message_chips(&self, agent: &str) -> Vec<(usize, Vec<Chip>)> {
        (self.task(agent)).map_or_else(Vec::new, |task| task.sends.chips.clone())
    }

    pub fn held_replies(&self, agent: &str) -> Vec<(Waiting, Reply)> {
        let Some(task) = self.task(agent) else {
            return Vec::new();
        };
        let held = task.sends.held.iter();
        held.map(|(which, reply, _)| (*which, reply.clone()))
            .collect()
    }

    pub(super) fn unhold(&mut self, agent: &str, which: Waiting, cx: &mut Context<Self>) {
        if (self.task_mut(agent)).is_some_and(|task| task.sends.unhold(which)) {
            cx.notify();
        }
    }

    pub fn take_unsent(&mut self, agent: &str) -> Vec<Reply> {
        (self.task_mut(agent)).map_or_else(Vec::new, |task| std::mem::take(&mut task.sends.unsent))
    }

    pub(super) fn told_of_handed(
        &self,
        agent: &str,
        handed: &[(u64, bool)],
        cx: &App,
    ) -> Option<String> {
        let went = |tab: &TabInfo| handed.contains(&(tab.id, true));
        let tabs: Vec<TabInfo> = (self.tabs_listed(agent, cx).into_iter())
            .filter(went)
            .collect();
        let mut ordered = Vec::with_capacity(tabs.len());
        for (tab, _) in handed {
            ordered.extend(tabs.iter().filter(|each| each.id == *tab).cloned());
        }
        told(&ordered)
    }

    pub(in crate::agents) fn return_tab(
        &mut self,
        agent: &str,
        tab: u64,
        by: By,
        cx: &mut Context<Self>,
    ) -> bool {
        self.return_tab_at(agent, tab, by, None, cx)
    }

    fn return_tab_at(
        &mut self,
        agent: &str,
        tab: u64,
        by: By,
        at: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(record) = self.forget_handed_of(agent, tab) else {
            return false;
        };
        let site = match at {
            Some(url) => site(url),
            None => site(&self.browser.tab(tab, cx).url),
        };
        let space = self.browser.space_of(tab, cx);
        let hold_ends = match by {
            By::User => held::Event::Returned,
            By::Thread => held::Event::GivenBack { stopped: false },
            By::Ended => held::Event::GivenBack { stopped: true },
        };
        self.let_go(tab, hold_ends, cx);
        self.forget_page(tab);
        match by {
            By::User => self.returned_by_user(agent, tab, cx),
            By::Thread | By::Ended => {}
        }
        if !self.browser.return_tab(tab, cx) && space != 0 {
            let users = self.browser.user_space(space);
            self.browser.move_tab(tab, users, cx);
        }
        let entry = match by {
            By::User => TAKEN_BACK,
            By::Thread | By::Ended => GIVEN_BACK,
        };
        self.into_folder(record, cx);
        self.note_page(agent, (0, tab), entry, &site, "");
        cx.notify();
        true
    }

    pub(super) fn hand_all_back(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(agent) {
            task.sends.not_given();
        }
        for tab in self.handed_order(agent) {
            let came_back_on = self.browser.url_site(&self.browser.tab(tab, cx).url);
            if self.return_tab(agent, tab, By::Ended, cx)
                && let Some(task) = self.task_mut(agent)
            {
                task.sends.came_back.retain(|(each, _)| *each != tab);
                task.sends.came_back.push((tab, came_back_on));
            }
        }
    }

    pub fn came_back(&self, agent: &str, space_in_view: u64, cx: &App) -> Vec<u64> {
        let Some(task) = self.task(agent) else {
            return Vec::new();
        };
        let fits = |(tab, site): &&(u64, Option<String>)| {
            self.may_hand(agent, space_in_view, *tab, cx)
                && self.browser.url_site(&self.browser.tab(*tab, cx).url) == *site
        };
        let came_back = task.sends.came_back.iter();
        came_back.filter(fits).map(|(tab, _)| *tab).collect()
    }

    pub fn handed_order(&self, agent: &str) -> Vec<u64> {
        let held = self.tasks.handed.held.iter();
        (held.filter(|each| each.agent == agent))
            .map(|each| each.tab)
            .collect()
    }

    pub fn close_returns(
        &mut self,
        tab: u64,
        address: &dyn Fn(u64) -> SharedString,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = &self.tasks.handed.held;
        let Some(agent) = (held.iter().find(|each| each.tab == tab)).map(|each| each.agent.clone())
        else {
            return false;
        };
        let at = address(tab);
        self.return_tab_at(&agent, tab, By::User, Some(&at), cx)
    }

    pub fn close_leaves(
        &mut self,
        tab: u64,
        split: bool,
        address: &dyn Fn(u64) -> SharedString,
        cx: &mut Context<Self>,
    ) -> Vec<u64> {
        let mut panes = match split {
            true => self.browser.split(tab, cx),
            false => Vec::new(),
        };
        if !panes.contains(&tab) {
            panes.insert(0, tab);
        }
        panes.retain(|&pane| !self.close_returns(pane, address, cx));
        panes
    }

    pub fn move_returns(
        &mut self,
        tab: u64,
        address: &dyn Fn(u64) -> SharedString,
        cx: &mut Context<Self>,
    ) -> bool {
        self.close_returns(tab, address, cx)
    }

    pub(in crate::agents) fn close_gives_back(
        &mut self,
        agent: &str,
        tab: u64,
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.return_tab(agent, tab, By::Thread, cx) {
            return false;
        }
        self.went(tab, agent, Gone::Itself);
        _ = reply.send(ToolResult::text(format!("Closed tab {tab}.")));
        true
    }

    pub(in crate::agents) fn archives_handed(&self, agent: &str, tab: u64) -> bool {
        self.is_handed(agent, tab) && self.task(agent).is_some_and(|task| task.tier >= Tier::Work)
    }

    pub(in crate::agents) fn archive_handed(
        &mut self,
        tab: u64,
        closing: Closing,
        discard: bool,
        cx: &mut Context<Self>,
    ) {
        let held = &self.tasks.handed.held;
        let Some(at) = held
            .iter()
            .position(|each| each.tab == tab && each.agent == closing.agent)
        else {
            return;
        };
        let record = self.tasks.handed.held.remove(at);
        let closed = self
            .browser
            .archive_handed(&closing.agent, tab, discard, cx);
        let (agent, site) = (closing.agent.clone(), closing.site.clone());
        let gone = |agents: &mut Self, entry: &str, cx: &mut Context<Self>| {
            agents.let_go(tab, held::Event::GivenBack { stopped: false }, cx);
            agents.forget_page(tab);
            agents.went(tab, &agent, Gone::Itself);
            agents.note_page(&agent, (0, tab), entry, &site, "");
            cx.notify();
        };
        let answer = match closed {
            Closed::Closed => {
                self.tasks.handed.waiting.retain(|each| each.tab != tab);
                gone(self, ARCHIVED, cx);
                match discard {
                    true => format!("Archived tab {tab} without saving."),
                    false => format!("Archived tab {tab}."),
                }
            }
            Closed::Returned => {
                gone(self, GIVEN_BACK, cx);
                self.into_folder(record, cx);
                format!("Closed tab {tab}.")
            }
            _ => {
                let held = &mut self.tasks.handed.held;
                held.insert(at.min(held.len()), record);
                if closed == Closed::Refused {
                    self.close_gives_back(&closing.agent, tab, &closing.reply, cx);
                } else {
                    _ = self.close_came_to(tab, closing, closed, cx);
                }
                return;
            }
        };
        _ = closing.reply.send(ToolResult::text(answer));
    }

    pub(in crate::agents) fn put_in_folder(
        &mut self,
        (agent, connection, call): (&str, u64, u64),
        arguments: &Value,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let name = (arguments.get("folder").and_then(Value::as_str)).map_or("", str::trim);
        if !broom::name_fits(name) {
            _ = reply.send(ToolResult::error(FOLDER_NAME));
            return;
        }
        let tabs: Option<Vec<u64>> = (arguments.get("tabs").and_then(Value::as_array))
            .filter(|tabs| !tabs.is_empty())
            .and_then(|tabs| tabs.iter().map(Value::as_u64).collect());
        let handed = |tabs: &Vec<u64>| tabs.iter().all(|&tab| self.is_handed(agent, tab));
        let Some(tabs) = tabs.filter(handed) else {
            _ = reply.send(ToolResult::error(FOLDER_TABS));
            return;
        };
        let tier = self.task(agent).map_or(Tier::default(), |task| task.tier);
        if !tier.allows(Why::Folder) {
            let site = site(&self.browser.tab(tabs[0], cx).url);
            let act = Act {
                action: "put_in_folder",
                what: format!("put tabs in the folder \u{201c}{name}\u{201d}"),
                ..act_of(agent, connection, call, tabs[0], reply)
            };
            return self.stopped(act, site, Why::Folder, tier, cx);
        }
        let mut named: Vec<String> = (self.tasks.handed.held.iter())
            .filter(|each| each.agent == agent)
            .filter_map(|each| each.folder.as_ref().map(|name| name.to_lowercase()))
            .collect();
        named.sort();
        named.dedup();
        if !named.contains(&name.to_lowercase()) && named.len() >= broom::MOST_NEW {
            _ = reply.send(ToolResult::error(FOLDER_MOST));
            return;
        }
        for &tab in &tabs {
            let held = self.tasks.handed.held.iter_mut();
            if let Some(record) = held.into_iter().find(|each| each.tab == tab) {
                record.folder = Some(name.to_string());
            }
            let site = site(&self.browser.tab(tab, cx).url);
            let entry = ("", Vec::new(), "");
            self.note_entry(agent, (0, tab), FOLDERED, &site, name, "", entry);
        }
        cx.notify();
        let named: Vec<String> = tabs.iter().map(u64::to_string).collect();
        let (named, go) = match named.len() {
            1 => (format!("Tab {}", named[0]), "goes into the folder"),
            _ => (format!("Tabs {}", named.join(", ")), "go into the folder"),
        };
        _ = reply.send(ToolResult::text(format!(
            "{named} {go} \u{201c}{name}\u{201d} when it's back with the user: at your task's end, or when they take it back. A folder of that name the user has takes it; a new one is made once two tabs are back for it."
        )));
    }

    fn returned_by_user(&mut self, agent: &str, tab: u64, cx: &mut Context<Self>) {
        self.tab_event(tab, crate::agents::tool::wait::Event::TabTaken, "", cx);
        self.went(tab, agent, Gone::Returned);
        for reply in self.cancel_calls(|of| of.tab == Some(tab)) {
            _ = reply.send(ToolResult::error(RETURNED));
        }
    }

    pub(in crate::agents) fn handed_left(
        &mut self,
        space: u64,
        tabs: &[u64],
        cx: &mut Context<Self>,
    ) {
        let left: Vec<(String, u64)> = (self.tasks.handed.held.iter())
            .filter(|each| !tabs.contains(&each.tab))
            .filter(|each| {
                self.task(&each.agent)
                    .is_some_and(|task| task.space == space)
            })
            .map(|each| (each.agent.clone(), each.tab))
            .collect();
        for (agent, tab) in left {
            if self.browser.space_of(tab, cx) == 0 {
                continue;
            }
            let record = self.forget_handed_of(&agent, tab);
            let site = site(&self.browser.tab(tab, cx).url);
            self.let_go(tab, held::Event::GivenBack { stopped: false }, cx);
            self.forget_page(tab);
            self.note_page(&agent, (0, tab), GIVEN_BACK, &site, "");
            if let Some(record) = record {
                self.into_folder(record, cx);
            }
            cx.notify();
        }
    }

    fn into_folder(&mut self, record: Handed, cx: &mut Context<Self>) {
        let Some(name) = &record.folder else { return };
        if self.browser.space_of(record.tab, cx) != record.from {
            return;
        }
        let waiting = &mut self.tasks.handed.waiting;
        waiting.retain(|each| each.tab != record.tab);
        let with: Vec<u64> = (waiting.iter())
            .filter(|each| each.from == record.from && each.folder == record.folder)
            .map(|each| each.tab)
            .collect();
        match self
            .browser
            .put_in_today_folder(record.tab, &with, name, cx)
        {
            true => (self.tasks.handed.waiting)
                .retain(|each| !(each.from == record.from && each.folder == record.folder)),
            false => self.tasks.handed.waiting.push(record),
        }
    }

    fn returned_from(&self, agent: &str, tab: u64) -> bool {
        matches!(self.gone.get(&tab), Some((whose, Gone::Returned)) if whose == agent)
    }

    pub(super) fn waits_on_a_hold(&self, agent: &str) -> bool {
        let mut held = self.held.values().filter(|held| held.agent == agent);
        held.any(|held| held.reply.is_some())
    }

    pub(in crate::agents) fn names_returned(&self, agent: &str, arguments: &Value) -> bool {
        let named = tools::tabs_named(arguments);
        named.iter().any(|tab| self.returned_from(agent, *tab))
    }

    fn forget_page(&mut self, tab: u64) {
        self.pins.remove(&tab);
        self.refs.remove(&tab);
        self.current.retain(|_, last| *last != tab);
    }

    fn forget_handed_of(&mut self, agent: &str, tab: u64) -> Option<Handed> {
        let held = &mut self.tasks.handed.held;
        let at = (held.iter()).position(|each| each.tab == tab && each.agent == agent)?;
        Some(held.remove(at))
    }

    pub(in crate::agents) fn forget_handed(&mut self, tab: u64) {
        self.tasks.handed.waiting.retain(|each| each.tab != tab);
        let held = &self.tasks.handed.held;
        let whose = (held.iter().find(|each| each.tab == tab)).map(|each| each.agent.clone());
        if let Some(agent) = whose {
            self.forget_handed_of(&agent, tab);
        }
    }

    pub fn protects_tab(&self, tab: u64) -> bool {
        let f = &self.in_flight;
        self.held.contains_key(&tab)
            || self.tasks.handed.held.iter().any(|h| h.tab == tab)
            || self.tasks.handed.waiting.iter().any(|h| h.tab == tab)
            || f.reading.values().any(|r| r.tab == tab)
            || f.attached.values().any(|r| r.tab == tab)
            || f.closing.contains_key(&tab)
            || f.acting.values().any(|r| r.tab == tab)
            || f.describing.values().any(|r| r.tab == tab)
            || f.pointing.values().any(|r| r.tab == tab)
            || f.sending.values().any(|r| r.tab == tab)
            || f.putting.values().any(|r| r.act.tab == tab)
            || f.runs.iter().any(|r| r.tab == tab)
            || f.watching.values().any(|r| r.tab == Some(tab))
    }

    pub fn is_handed(&self, agent: &str, tab: u64) -> bool {
        let held = &self.tasks.handed.held;
        held.iter()
            .any(|each| each.tab == tab && each.agent == agent)
    }
}
