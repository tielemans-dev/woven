use std::collections::HashSet;

use gpui::Context;
use serde_json::Value;

use super::{AgentTool, Called};
use crate::agents::{
    Agents, Closed, Closing, Gone, Held, NOT_HELD, Refused, Step, ToolResult, Waiter, act_of,
    handed_off_now, held, is_task, off_limits_refused, page, site, task, tools,
};

pub(super) struct CloseTab {
    tab: u64,
    discard: bool,
}

impl AgentTool for CloseTab {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        let discard = called.arguments.get("discard").and_then(Value::as_bool) == Some(true);
        Some(CloseTab { tab, discard })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            id,
            agent,
            connection,
            reply,
            ..
        } = called;
        let site = site(&agents.browser.tab(self.tab, cx).url);
        if let Err(refused) = agents.may_act(agent, self.tab, "close_tab", cx) {
            let act = act_of(agent, *connection, *id, self.tab, reply.clone());
            agents.refuse(act, &site, refused, cx);
            return None;
        }
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id: call,
            agent,
            connection,
            reply,
            ..
        } = called;
        let (agent, CloseTab { tab, discard }) = (agent.as_str(), self);
        let site = site(&agents.browser.tab(tab, cx).url);
        if agents.archives_handed(agent, tab) {
            let closing = Closing {
                agent: agent.into(),
                connection,
                call,
                discard,
                site,
                reply,
            };
            return agents.archive_handed(tab, closing, false, cx);
        }
        if agents.close_gives_back(agent, tab, &reply, cx) {
            return;
        }
        let asked = discard && agents.in_flight.closing.contains_key(&tab);
        let stuck = agents.dialogs.contains_key(&tab);
        let held = agents.unkept.edits(tab).user;
        if agents.opened.contains(&tab) && !held && (asked || stuck) {
            let closed = agents.browser.close_tab(agent, tab, true, cx);
            return agents.closed(
                agent, connection, call, tab, discard, closed, &site, reply, cx,
            );
        }
        let closing = Closing {
            agent: agent.into(),
            connection,
            call,
            discard,
            site,
            reply,
        };
        if stuck {
            agents.close_came_to(tab, closing, Closed::Asks, cx);
            return;
        }
        match agents.browser.close_tab(agent, tab, false, cx) {
            Closed::Pending => agents
                .in_flight
                .closing
                .entry(tab)
                .or_default()
                .push(closing),
            closed => _ = agents.close_came_to(tab, closing, closed, cx),
        }
    }
}

pub(super) struct Pin {
    tab: u64,
}

impl AgentTool for Pin {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(Pin { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            tool: action,
            reply,
            ..
        } = called;
        let (action, tab) = (action.as_str(), self.tab);
        let pinned = agents.browser.tab(tab, cx).pinned;
        let theirs = pinned && agents.pins.get(&tab).is_none_or(|by| by != agent);
        let checked =
            agents
                .may_act(agent, tab, action, cx)
                .and_then(|()| match (action, pinned, theirs) {
                    ("pin_tab", _, _) => Ok(()),
                    (_, false, _) => Err(Refused::new(format!("Tab {tab} isn't pinned."))),
                    (_, true, true) => Err(Refused::new(format!(
                        "The user pinned tab {tab}, so only they {} it.",
                        action.trim_end_matches("_tab")
                    ))),
                    (_, true, false) => Ok(()),
                });
        let site = site(&agents.browser.tab(tab, cx).url);
        let refused = checked.as_ref().err().map_or(String::new(), |refused| {
            agents.log_words(tab, &refused.why, cx)
        });
        agents.note_page(agent, (*connection, tab), action, &site, &refused);
        cx.notify();
        if let Err(refused) = checked {
            _ = reply.send(refused.into());
            return None;
        }
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            tool: action,
            reply,
            ..
        } = called;
        let (agent, action, tab) = (agent.as_str(), action.as_str(), self.tab);
        let pinned = agents.browser.tab(tab, cx).pinned;
        if action == "remove_tab" && agents.close_gives_back(agent, tab, &reply, cx) {
            return;
        }
        agents.current.insert((agent.into(), connection), tab);
        let answer = match (action, pinned) {
            ("pin_tab", true) => format!("Tab {tab} is pinned already."),
            ("pin_tab", false) => {
                agents.browser.set_pinned(tab, true, cx);
                agents.pins.insert(tab, agent.into());
                format!(
                    "Pinned tab {tab} at the page it's at. It stays in your pinned tabs, even \
                     closed, until you unpin or remove it."
                )
            }
            ("unpin_tab", _) => {
                agents.browser.set_pinned(tab, false, cx);
                agents.pins.remove(&tab);
                format!("Unpinned tab {tab}. It's at the top of your Today tabs.")
            }
            _ => {
                let split = agents.browser.split(tab, cx);
                for &each in split.iter().filter(|&&each| each != tab) {
                    agents.return_tab(agent, each, task::handed::By::Thread, cx);
                }
                for &each in &split {
                    agents.went(each, agent, Gone::Removed(tab));
                }
                agents.browser.remove_pinned(tab, cx);
                agents.pins.remove(&tab);
                let spaces = agents.browser.agent_spaces(agent).into_iter();
                let still: Vec<u64> = spaces
                    .flat_map(|space| agents.browser.space_tab_ids(space, cx))
                    .collect();
                for each in split.iter().filter(|each| still.contains(each)) {
                    agents.gone.remove(each);
                }
                let open = still.contains(&tab);
                match open {
                    true => format!(
                        "Tab {tab} is unpinned but stays open: its page asks the user before it's \
                         left."
                    ),
                    false => {
                        format!("Removed tab {tab}. The user can still find it in the archive.")
                    }
                }
            }
        };
        _ = reply.send(ToolResult::text(answer));
    }
}

#[cfg(test)]
impl Agents {
    pub(in crate::agents) fn pin(
        &mut self,
        agent: &str,
        connection: u64,
        action: &str,
        tab: u64,
        reply: std::sync::mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let called = Called {
            id: 0,
            agent: agent.into(),
            connection,
            tool: action.into(),
            arguments: Value::Null,
            reply,
            at: std::time::Instant::now(),
        };
        if let Some(pin) = (Pin { tab }).check(self, &called, cx) {
            pin.run(self, called, cx);
        }
    }
}

pub(super) struct SplitTabs {
    tabs: Vec<u64>,
}

impl AgentTool for SplitTabs {
    fn parse(_: &mut Agents, called: &Called, _: &mut Context<Agents>) -> Option<Self> {
        let tabs = called.arguments.get("tabs").and_then(Value::as_array);
        let tabs: Option<Vec<u64>> = tabs.and_then(|tabs| tabs.iter().map(tools::tab_id).collect());
        let tabs = tabs.filter(|tabs| {
            let distinct = tabs.iter().collect::<HashSet<_>>().len();
            (2..=tools::SPLIT_TABS).contains(&tabs.len()) && distinct == tabs.len()
        });
        let Some(tabs) = tabs else {
            _ = called.reply.send(ToolResult::error(
                "tabs is two or three different tabs' ids, from list_tabs or open_tab.",
            ));
            return None;
        };
        Some(SplitTabs { tabs })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        for &tab in &self.tabs {
            if !agents.act(agent, *connection, tab, "split_tabs", reply, cx) {
                return None;
            }
        }
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let (tabs, reply) = (self.tabs, called.reply);
        let first = tabs[0];
        if let Some(&full) =
            (tabs[1..].iter()).find(|&&tab| !agents.browser.split_with(tab, first, cx))
        {
            _ = reply.send(ToolResult::error(format!(
                "Tab {full} couldn't join tab {first}: a split view holds {} tabs at most.",
                tools::SPLIT_TABS
            )));
            return;
        }
        let split = agents.browser.split(first, cx);
        _ = reply.send(ToolResult::text(tools::split_list(first, &split)));
    }
}

pub(super) struct AddToSplit {
    tab: u64,
    split: u64,
}

impl AgentTool for AddToSplit {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        let Some(split) = called.arguments.get("split").and_then(tools::tab_id) else {
            _ = called.reply.send(ToolResult::error(
                "split is a tab of the split view, a number from list_tabs.",
            ));
            return None;
        };
        Some(AddToSplit { tab, split })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let acts = |agents: &mut Agents, tab, cx: &mut Context<Agents>| {
            agents.act(agent, *connection, tab, "add_to_split", reply, cx)
        };
        (acts(agents, self.split, cx) && acts(agents, self.tab, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let (AddToSplit { tab, split }, reply) = (self, called.reply);
        if agents.browser.split(split, cx).len() < 2 {
            _ = reply.send(ToolResult::error(format!(
                "Tab {split} is in no split view. Make one with split_tabs."
            )));
            return;
        }
        if !agents.browser.split(split, cx).contains(&tab)
            && !agents.browser.split_with(tab, split, cx)
        {
            _ = reply.send(ToolResult::error(format!(
                "Tab {split}'s split view holds {} tabs already.",
                tools::SPLIT_TABS
            )));
            return;
        }
        let split = agents.browser.split(tab, cx);
        _ = reply.send(ToolResult::text(tools::split_list(tab, &split)));
    }
}

pub(super) struct SeparateTab {
    tab: u64,
}

impl AgentTool for SeparateTab {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(SeparateTab { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        (agents.act(agent, *connection, self.tab, "separate_tab", reply, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let (tab, reply) = (self.tab, called.reply);
        if agents.browser.split(tab, cx).len() < 2 {
            _ = reply.send(ToolResult::error(format!("Tab {tab} is in no split view.")));
            return;
        }
        agents.browser.separate(tab, cx);
        _ = reply.send(ToolResult::text(format!(
            "Tab {tab} is out of its split view."
        )));
    }
}

pub(super) struct ListSplit {
    tab: u64,
}

impl AgentTool for ListSplit {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(ListSplit { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        (agents.act(agent, *connection, self.tab, "list_split", reply, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let (tab, reply) = (self.tab, called.reply);
        let split = agents.browser.split(tab, cx);
        _ = reply.send(ToolResult::text(tools::split_list(tab, &split)));
    }
}

pub(super) struct HandOff {
    tab: u64,
    why: String,
}

impl AgentTool for HandOff {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        let why = (called.arguments.get("reason").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        if why.is_empty() {
            _ = called.reply.send(ToolResult::error(
                "reason is what the user is to do, in a short sentence.",
            ));
            return None;
        }
        let why = why.to_string();
        Some(HandOff { tab, why })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        (agents.act(agent, *connection, self.tab, "hand_off", reply, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id,
            agent,
            connection,
            reply,
            ..
        } = called;
        let HandOff { tab, why } = self;
        let (life, actions) = agents.held_step(tab, held::Event::HandOff);
        if life != held::Life::HandedOff || !agents.browser.hand_off(&agent, tab) {
            _ = reply.send(ToolResult::failed(
                tools::Kind::Yours,
                "The tab is the user's already.",
            ));
            return;
        }
        log!("browser: agent {agent} hands off {tab}");
        let question = agents.next_request;
        agents.next_request += 1;
        let why = page::clip(&why, 200);
        let wait = match is_task(&agent) && !agents.explicit_return(&agent) {
            true => {
                _ = reply.send(ToolResult::text(handed_off_now(tab)));
                Waiter::Thread
            }
            false => Waiter::Call(reply),
        };
        let held = Held {
            guard: Default::default(),
            agent,
            connection,
            call: id,
            why,
            question,
            back: None,
            reply: Some(wait),
            timer: None,
            step: Step::HandOff,
        };
        agents.hold(tab, held, cx);
        agents.carry(tab, held::Event::HandOff, life, actions, cx);
    }
}

pub(super) struct AskForTab {
    tab: u64,
}

impl AgentTool for AskForTab {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(AskForTab { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let tab = self.tab;
        if agents
            .held
            .get(&tab)
            .is_some_and(|h| h.guard.popup() || h.agent != *agent)
        {
            _ = reply.send(ToolResult::failed(tools::Kind::Yours, NOT_HELD));
            return None;
        }
        if let Some(why) = (agents.held.contains_key(&tab))
            .then(|| agents.off_limits(agent, tab, cx))
            .flatten()
        {
            let site = site(&agents.browser.tab(tab, cx).url);
            agents.note_page(agent, (*connection, tab), "ask_for_tab", &site, why);
            _ = reply.send(off_limits_refused(why).into());
            return None;
        }
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id,
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        let tab = self.tab;
        let why = (arguments.get("reason").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        if why.is_empty() {
            _ = reply.send(ToolResult::error(
                "reason is why you need the tab, in a short sentence.",
            ));
            return;
        }
        let site = site(&agents.browser.tab(tab, cx).url);
        let holder = agents
            .held
            .get(&tab)
            .is_some_and(|held| held.agent == agent);
        let (life, actions) = agents.held_step(tab, held::Event::Ask { holder });
        let (refused, kind) = if actions.has(held::Actions::NOT_HELD) {
            (NOT_HELD, Some(tools::Kind::Yours))
        } else if actions.has(held::Actions::WAITING) {
            ("You're waiting on the user for this tab already.", None)
        } else {
            ("", None)
        };
        agents.note_page(&agent, (connection, tab), "ask_for_tab", &site, refused);
        if !refused.is_empty() {
            _ = reply.send(ToolResult {
                kind,
                ..ToolResult::error(refused)
            });
            return;
        }
        log!("browser: agent {agent} asks for {tab} back");
        let question = agents.next_request;
        agents.next_request += 1;
        let held = agents.held.get_mut(&tab).expect("held, as matched");
        (held.question, held.back) = (question, Some(page::clip(why, 200)));
        (held.connection, held.call, held.reply) = (connection, id, Some(Waiter::Call(reply)));
        agents.carry(tab, held::Event::Ask { holder }, life, actions, cx);
    }
}
