use gpui::Context;
use serde_json::Value;

use super::lines::Happened;
use super::tool::wait::Event;
use super::{Agents, Gone, ToolResult, site};

pub use woven_agents::keep::*;

const GIVEN: &str = "given";
const NOT_MOVED: &str = "the core didn't move the tab";

impl Agents {
    fn acting_as(&self, key: &str) -> Option<(String, u64)> {
        let task = self.task(key)?;
        Some(match &task.session {
            Some(session) => (session.agent.clone(), session.connection),
            None => (task.agent.clone(), 0),
        })
    }

    pub(super) fn keep_as_mine(&mut self, key: &str, tab: u64, cx: &mut Context<Self>) {
        let Some(task) = self.task(key) else {
            return;
        };
        if !self.pages(task, cx).contains(&tab) {
            return;
        }
        let (space, private) = (task.space, task.private);
        let home = match private {
            true => (self.browser.private_space(task.home)).then_some(task.home),
            false => Some(self.browser.user_space(task.space)),
        };
        let Some((agent, connection)) = self.acting_as(key) else {
            return;
        };
        let page = self.browser.tab(tab, cx);
        let title = match page.title.is_empty() {
            true => site(&page.url),
            false => page.title.to_string(),
        };
        self.went(tab, &agent, Gone::Kept);
        if let Some(home) = home {
            self.browser.move_tab(tab, home, cx);
        }
        let Some(home) = home.filter(|_| !self.browser.space_tab_ids(space, cx).contains(&tab))
        else {
            self.gone.remove(&tab);
            self.note_on(&agent, connection, KEPT, &site(&page.url), "", NOT_MOVED);
            log!("browser: task {key} keeps {tab}, refused");
            return;
        };
        if let Some(task) = self.task_mut(key).filter(|_| !private) {
            task.kept_tabs.retain(|each| *each != tab);
            task.kept_tabs.push(tab);
        }
        self.browser.set_muted(tab, false);
        self.place_in(
            key,
            Happened::KeptTab {
                title: title.into(),
            },
        );
        self.note_on(&agent, connection, KEPT, &site(&page.url), "", "");
        self.tab_event(tab, Event::TabTaken, "", cx);
        log!("browser: task {key} keeps {tab} as the user's in space {home}");
        cx.notify();
    }

    pub(super) fn give_back(&mut self, key: &str, tab: u64, cx: &mut Context<Self>) {
        let Some(task) = self.task(key).filter(|task| task.kept_tabs.contains(&tab)) else {
            return;
        };
        let space = task.space;
        let Some((agent, connection)) = self.acting_as(key) else {
            return;
        };
        if !self.browser.give_tab(tab, space, cx) {
            return;
        }
        self.gone.remove(&tab);
        if let Some(task) = self.task_mut(key) {
            task.kept_tabs.retain(|each| *each != tab);
            if let Some(session) = &mut task.session
                && !session.tabs.contains(&tab)
            {
                session.tabs.push(tab);
            }
        }
        let url = self.browser.tab(tab, cx).url;
        self.note_on(&agent, connection, GIVEN, &site(&url), "", "");
        self.tab_event(tab, Event::TabReturned, "", cx);
        log!("browser: task {key} takes {tab} back in space {space}");
        cx.notify();
    }

    pub(super) fn refuse_give(
        &mut self,
        agent: &str,
        connection: u64,
        _: &Value,
        reply: &std::sync::mpsc::Sender<ToolResult>,
    ) {
        self.note_on(agent, connection, GIVE_TO_USER, "", "", ONLY_THE_USER);
        _ = reply.send(ToolResult::error(ONLY_THE_USER));
    }
}
