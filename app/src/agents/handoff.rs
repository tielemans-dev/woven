use super::{
    Agents, Held, HeldPage, Step, TabInfo, ToolResult, held, site, strand_parent, task, tools,
};
use gpui::{App, Context};
use std::hash::{DefaultHasher, Hash, Hasher};

const STALE: &str = "The page or the request changed. Review it again.";
const HELD: &str = "The user took control of the tab. Do not act on it until the user returns it.";

fn address(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

fn key(url: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    hasher.finish()
}

#[derive(Default)]
pub(super) struct Guard {
    start: Option<String>,
    parent: Option<u64>,
    key: u64,
    page: HeldPage,
    revision: u64,
    loading: bool,
}

impl Guard {
    pub(super) fn popup(&self) -> bool {
        self.parent.is_some()
    }
    pub(super) fn begin(&mut self, url: &str, loading: bool) {
        self.loading = loading;
        self.start = address(url);
        self.key = key(url);
    }
    pub(super) fn update(&mut self, url: &str, loading: bool) -> bool {
        let now = key(url);
        if self.key == now && self.loading == loading {
            return false;
        }
        self.key = now;
        self.loading = loading;
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub(super) fn observed(&mut self, page: HeldPage) -> bool {
        if self.page == page || self.page.document > page.document {
            return false;
        }
        self.page = page;
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct TabControl {
    pub tab: u64,
    pub origin: Option<String>,
    pub started: Option<String>,
    pub waiting: bool,
    pub popup: bool,
    pub inactive: bool,
    pub child: Option<u64>,
    pub blocked: Option<&'static str>,
    pub step: Step,
    agent: String,
    home: u64,
    profile: String,
    owner: u64,
    request: Option<u64>,
    revision: u64,
    page: u64,
    holder: String,
}

pub(super) struct Preview {
    pub(super) agent: String,
    owner: u64,
    space: u64,
    page: u64,
    stop: Box<dyn FnOnce()>,
}

impl TabControl {
    pub fn same_hold(&self, other: &Self) -> bool {
        self.protected()
            && self.request == other.request
            && self.home == other.home
            && self.agent == other.agent
            && self.profile == other.profile
            && self.tab == other.tab
            && self.holder == other.holder
            && self.owner == other.owner
    }
    pub fn protected(&self) -> bool {
        self.request.is_some()
    }
    pub fn agent(&self) -> &str {
        &self.agent
    }
    pub fn home(&self) -> u64 {
        self.home
    }
}

impl Agents {
    pub(super) fn for_tool(&self, mut info: TabInfo) -> TabInfo {
        if self.unkept.edits(info.id).user {
            let origin = address(&info.url).unwrap_or_default();
            info.title = site(&origin).into();
            info.url = origin.into();
        }
        info
    }

    pub fn private_tab(
        &self,
        agent: &str,
        home: u64,
        which: Option<u64>,
        cx: &App,
    ) -> Option<TabControl> {
        let task = self.task(agent)?;
        if task.private
            || task.labels.restricted
            || task.deleted
            || task.dismissed
            || task.session.is_some()
            || !self.explicit_return(agent)
            || !self.task_in_profile(agent, home)
        {
            return None;
        }
        let tab = match which {
            Some(tab) => tab,
            None => self
                .held
                .iter()
                .filter(|(_, h)| strand_parent(&h.agent).unwrap_or(&h.agent) == agent)
                .min_by_key(|(_, h)| (h.reply.is_none(), h.question))
                .map(|(&tab, _)| tab)?,
        };
        let held = self.held.get(&tab);
        let holder = held.map_or(agent, |h| h.agent.as_str());
        if strand_parent(holder).unwrap_or(holder) != agent || tab == 0 {
            return None;
        }
        let owner = self.browser.space_of(tab, cx);
        if owner == 0
            || !self.browser.agent_spaces(holder).contains(&owner)
            || self.browser.private_space(owner)
        {
            return None;
        }
        let profile = self.browser.space_profile(home);
        if profile.is_empty() || self.browser.space_profile(owner) != profile {
            return None;
        }
        let info = self.browser.tab(tab, cx);
        let origin = address(&info.url);
        if held.is_none() && (origin.is_none() || self.browser.off_limits(tab, cx).is_some()) {
            return None;
        }
        let popup = held.is_some_and(|h| h.guard.popup());
        let inactive = !matches!(
            task.state,
            task::State::Working | task::State::Asking { .. }
        );
        let child = self
            .held
            .iter()
            .filter(|(_, h)| h.guard.parent == Some(tab) && h.agent == holder)
            .min_by_key(|(_, h)| h.question)
            .map(|(&id, _)| id);
        let blocked = if child.is_some() {
            Some("Finish and close the new private tab before continuing here.")
        } else if popup {
            Some("This tab was opened during your private step. Close it once you’re done.")
        } else if origin.is_none() || self.browser.off_limits(tab, cx).is_some() {
            Some("Open a regular web page before giving the tab back.")
        } else if self.dialogs.contains_key(&tab) || held.is_some_and(|h| h.guard.loading) {
            Some("Finish the browser prompt or wait for the page to load.")
        } else if held.is_some_and(|h| h.guard.page.users_step()) {
            Some("Finish verification on the website first.")
        } else if self.fence_in(&profile, &site(&info.url)).is_some() {
            Some("This site is blocked for agents.")
        } else {
            None
        };
        Some(TabControl {
            tab,
            origin,
            started: held.and_then(|h| h.guard.start.clone()),
            agent: agent.to_string(),
            home,
            profile,
            owner,
            holder: holder.to_string(),
            popup,
            child,
            inactive,
            waiting: held.is_some_and(|h| h.reply.is_some()),
            request: held.map(|h| h.question),
            revision: held.map_or(0, |h| h.guard.revision),
            page: key(&info.url),
            step: held.map_or(Step::HandOff, |h| {
                if h.back.is_some() { Step::Back } else { h.step }
            }),
            blocked,
        })
    }

    fn confirms_tab(&self, control: &TabControl, home: u64, cx: &App) -> bool {
        home == control.home
            && self
                .private_tab(&control.agent, home, Some(control.tab), cx)
                .as_ref()
                == Some(control)
    }

    pub(crate) fn current_task_tab(&self, convo: &task::Conversation) -> Option<u64> {
        convo
            .on
            .or_else(|| self.on(self.task(&convo.agent)?))
            .filter(|&tab| convo.tabs.iter().any(|&(id, _)| id == tab))
            .or_else(|| convo.tabs.first().map(|&(tab, _)| tab))
    }

    pub(crate) fn preview_allowed(&self, control: &TabControl, cx: &App) -> bool {
        !control.protected()
            && control.blocked.is_none()
            && !self.threads_exclude(&control.profile)
            && self.confirms_tab(control, control.home, cx)
            && self.keeps_picture(control.tab, cx)
            && self
                .private_tab(control.agent(), control.home(), None, cx)
                .is_none()
    }

    pub(crate) fn preview_address(&self, control: &TabControl, cx: &App) -> Option<String> {
        if !self.threads()
            || !self.preview_allowed(control, cx)
            || self.browser.tab_loading(control.tab, cx)
        {
            return None;
        }
        let task = self.task(control.agent())?;
        let tabs = self.pages(task, cx);
        let current = self
            .on(task)
            .filter(|tab| tabs.contains(tab))
            .or_else(|| tabs.first().copied());
        if current != Some(control.tab) {
            return None;
        }
        let url = self.browser.tab(control.tab, cx).url;
        (key(&url) == control.page).then(|| url.to_string())
    }

    pub(crate) fn preview_current(&self, control: &TabControl, owner: u64, cx: &App) -> bool {
        if !self
            .task_previews
            .get(&control.tab)
            .is_some_and(|view| view.agent == control.agent() && view.owner == owner)
        {
            return false;
        }
        let Some(mut page) =
            self.private_tab(control.agent(), control.home(), Some(control.tab), cx)
        else {
            return false;
        };
        let allowed = self.preview_allowed(&page, cx);
        page.inactive = control.inactive;
        allowed && page == *control
    }

    #[cfg(test)]
    pub(crate) fn begin_preview(
        &mut self,
        control: &TabControl,
        owner: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        self.show_preview(control, owner, || {}, cx)
    }

    pub(crate) fn show_preview(
        &mut self,
        control: &TabControl,
        owner: u64,
        stop: impl FnOnce() + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.task_previews.contains_key(&control.tab)
            || self
                .task_previews
                .values()
                .any(|view| view.agent == control.agent())
            || self.task(control.agent()).is_none()
            || !self.preview_allowed(control, cx)
        {
            return false;
        }
        self.task_previews.insert(
            control.tab,
            Preview {
                agent: control.agent.clone(),
                owner,
                space: control.owner,
                page: control.page,
                stop: Box::new(stop),
            },
        );
        self.sync_tab_cleanup();
        true
    }

    pub(crate) fn end_preview(&mut self, agent: &str, tab: u64, owner: u64) {
        if self
            .task_previews
            .get(&tab)
            .is_some_and(|view| view.agent == agent && view.owner == owner)
        {
            self.stop_preview(tab);
        }
    }

    pub(super) fn stop_preview(&mut self, tab: u64) -> bool {
        let Some(preview) = self.task_previews.remove(&tab) else {
            return false;
        };
        (preview.stop)();
        self.sync_tab_cleanup();
        true
    }

    pub(super) fn preview_at(&mut self, tab: u64, url: &str, cx: &mut Context<Self>) {
        if self
            .task_previews
            .get(&tab)
            .is_some_and(|view| view.page != key(url) || self.unkept.marked(tab))
        {
            self.stop_preview(tab);
            cx.notify();
        }
    }

    pub(super) fn check_preview_space(&mut self, space: u64, tabs: &[u64], cx: &mut Context<Self>) {
        if self.task_previews.is_empty() {
            return;
        }
        let moved: Vec<_> = self
            .task_previews
            .iter()
            .filter_map(|(&tab, view)| {
                ((view.space == space) != tabs.contains(&tab)).then_some(tab)
            })
            .collect();
        for tab in moved {
            self.stop_preview(tab);
            cx.notify();
        }
    }

    pub(crate) fn mute_task_tab(&mut self, control: &TabControl, muted: bool, cx: &App) -> bool {
        if control.protected() || !self.confirms_tab(control, control.home, cx) {
            return false;
        }
        self.pending_mutes.insert(control.tab);
        self.browser.set_muted(control.tab, muted);
        true
    }

    pub fn take_tab(
        &mut self,
        control: &TabControl,
        home: u64,
        cx: &mut Context<Self>,
    ) -> Result<TabControl, &'static str> {
        if !self.confirms_tab(control, home, cx) {
            return Err(STALE);
        }
        if control.protected() {
            return Ok(control.clone());
        }
        let tab = control.tab;
        let agent = &control.agent;
        let (life, actions) = self.held_step(tab, held::Event::Take);
        if !actions.has(held::Actions::CARD) || !self.browser.hand_off(agent, tab) {
            return Err(STALE);
        }
        self.take_for_user(tab, agent, None, life, actions, cx);
        self.private_tab(agent, home, Some(tab), cx).ok_or(STALE)
    }

    pub fn hold_popup(
        &mut self,
        tab: u64,
        opener: u64,
        owner: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.held.contains_key(&tab) || tab == 0 || opener == tab {
            return;
        }
        let Some(agent) = self.held.get(&opener).map(|p| p.agent.as_str()).or(owner) else {
            return;
        };
        let agent = agent.to_owned();
        if !self.owns(&agent, tab, cx) {
            return;
        }
        let (life, actions) = self.held_step(tab, held::Event::Take);
        if !actions.has(held::Actions::CARD) {
            return;
        }
        if !self.browser.tab_held(tab) && !self.browser.hand_off(&agent, tab) {
            self.browser.close_user_tab(tab, cx);
            return;
        }
        self.take_for_user(tab, &agent, Some(opener), life, actions, cx);
    }

    pub(super) fn reparent_popups(&mut self, tab: u64, previous: &Held) {
        let Some(parent) = previous.guard.parent else {
            return;
        };
        for h in self.held.values_mut() {
            if h.guard.parent == Some(tab) && h.agent == previous.agent {
                h.guard.parent = Some(parent);
                h.guard.revision = h.guard.revision.wrapping_add(1);
            }
        }
    }

    pub fn close_popup(
        &mut self,
        control: &TabControl,
        home: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !control.popup
            || !control.protected()
            || control.child.is_some()
            || !self.confirms_tab(control, home, cx)
        {
            return Err(STALE);
        }
        self.browser.close_user_tab(control.tab, cx);
        Ok(())
    }

    fn take_for_user(
        &mut self,
        tab: u64,
        agent: &str,
        parent: Option<u64>,
        life: held::Life,
        actions: held::Actions,
        cx: &mut Context<Self>,
    ) {
        let question = self.next_request;
        self.next_request += 1;
        let held = Held {
            guard: Guard {
                parent,
                ..Default::default()
            },
            agent: agent.to_owned(),
            connection: self.holder(agent, tab),
            call: 0,
            why: "You took control of this tab.".into(),
            question,
            back: None,
            reply: None,
            timer: None,
            step: Step::HandOff,
        };
        self.hold(tab, held, cx);
        self.tab_event(tab, super::tool::wait::Event::TabTaken, "", cx);
        self.clear_tool_reviews(Some(tab), cx);
        for reply in self.cancel_calls(|of| of.tab == Some(tab)) {
            _ = reply.send(ToolResult::failed(tools::Kind::Yours, HELD));
        }
        self.carry(tab, held::Event::Take, life, actions, cx);
    }

    pub fn resolve_tab(
        &mut self,
        control: &TabControl,
        home: u64,
        give_back: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if give_back && control.inactive {
            return Err("Confirm whether this task can use the page when it resumes.");
        }
        self.finish_handoff(control, home, give_back, cx)
    }

    pub fn allow_when_resumed(
        &mut self,
        control: &TabControl,
        home: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !control.inactive {
            return Err(STALE);
        }
        self.finish_handoff(control, home, true, cx)
    }

    fn finish_handoff(
        &mut self,
        control: &TabControl,
        home: u64,
        give_back: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if !control.protected()
            || !self.confirms_tab(control, home, cx)
            || !self.browser.tab_held(control.tab)
        {
            return Err(STALE);
        }
        let tab = control.tab;
        let event = if give_back {
            if let Some(reason) = control.blocked {
                return Err(reason);
            }
            held::Event::HandBack
        } else {
            if !control.waiting {
                return Err(STALE);
            }
            if control.step == Step::Back {
                held::Event::Keep
            } else {
                held::Event::NotNow
            }
        };
        self.let_go(tab, event, cx);
        if give_back
            && !control.waiting
            && self
                .task(&control.agent)
                .is_some_and(task::Task::running_cli)
        {
            self.tell_back(&control.agent, super::answer_of(tab, event).text, cx);
        }
        Ok(())
    }
}
