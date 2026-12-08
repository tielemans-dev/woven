use gpui::Context;

use super::{AgentTool, Called};
use crate::agents::{Agents, ToolResult, task, tools};
use crate::sort_by_site;

pub(super) struct ListTabs;

impl AgentTool for ListTabs {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(ListTabs)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        agents.space(&agent, cx);
        let tabs = agents.tabs_listed(&agent, cx);
        agents.note(&agent, connection, "list_tabs", "", "");
        cx.notify();
        let mine: Vec<u64> = (agents.pins.iter())
            .filter(|(tab, by)| **by == agent && !agents.withheld(&agent, **tab))
            .map(|(&tab, _)| tab)
            .collect();
        let current = (agents.current.get(&(agent.clone(), connection)).copied())
            .filter(|tab| !agents.withheld(&agent, *tab));
        let profiles = agents.browser.profiles();
        let profile = |tab: u64| agents.tab_profile(tab, &profiles, cx);
        let list = tools::tab_list_in(&tabs, current, &mine, profile);
        _ = reply.send(ToolResult::text(list));
    }
}

pub(super) struct YourTabs;

impl AgentTool for YourTabs {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(YourTabs)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let (listed, count) = agents.look_at_your_tabs(&agent, cx);
        agents.note_on(&agent, connection, "your_tabs", "", &count.to_string(), "");
        cx.notify();
        _ = reply.send(ToolResult::text(listed));
    }
}

pub(super) struct ListProfiles;

impl AgentTool for ListProfiles {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(ListProfiles)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let names = agents.profile_names(&agent);
        agents.note(&agent, connection, "list_profiles", "", "");
        cx.notify();
        _ = reply.send(ToolResult::text(names));
    }
}

pub(super) struct SortTabsBySite;

impl AgentTool for SortTabsBySite {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(SortTabsBySite)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let today = (agents.browser.agent_tabs(&agent, cx).into_iter()).filter(|tab| {
            !tab.pinned
                && agents.browser.off_limits(tab.id, cx).is_none()
                && !agents.held.contains_key(&tab.id)
                && !agents.withheld(&agent, tab.id)
        });
        let mut rows: Vec<(u64, usize, Option<String>)> = Vec::new();
        for tab in today {
            let split = agents.browser.split(tab.id, cx);
            if split.first().is_some_and(|&first| first != tab.id) {
                continue;
            }
            let alone = split.len() <= 1 && agents.came_to(tab.id, cx).is_none();
            let site = alone.then(|| agents.browser.url_site(&tab.url)).flatten();
            rows.push((tab.id, split.len().max(1), site));
        }
        let sites: Vec<_> = (rows.iter())
            .map(|(row, _, site)| (*row, site.clone()))
            .collect();
        let order = sort_by_site::sorted(&sites);
        let counts: Vec<_> = (rows.iter()).map(|&(row, tabs, _)| (row, tabs)).collect();
        let moves = sort_by_site::moves(&counts, &order);
        agents.note(&agent, connection, "sort_tabs_by_site", "", "");
        cx.notify();
        for &(row, index) in &moves {
            agents.browser.move_today(row, index, cx);
        }
        let answer = match moves.is_empty() {
            true => "Your Today tabs are together by site already.".to_string(),
            false => format!(
                "Sorted your Today tabs by site, each site's tabs together at its first tab's \
                 place: {}.",
                (order.iter().map(u64::to_string))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        _ = reply.send(ToolResult::text(answer));
    }
}

pub(super) struct Done;

impl AgentTool for Done {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(Done)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id,
            agent,
            connection,
            reply,
            ..
        } = called;
        let said = agents.said_done(&agent, id, cx);
        match &said {
            task::SaidDone::Ended | task::SaidDone::CarriesOn => {
                agents.note(&agent, connection, "done", "", "")
            }
            task::SaidDone::UnderWay(why) => agents.note(&agent, connection, "done", "", why),
            task::SaidDone::NoTask => {}
        }
        cx.notify();
        _ = reply.send(said.answer());
    }
}

pub(super) struct Title;

impl AgentTool for Title {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(Title)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id,
            agent,
            connection,
            arguments,
            reply,
            at,
            ..
        } = called;
        agents.name_task(&agent, connection, id, &arguments, at, reply, cx);
    }
}

pub(super) struct PutInFolder;

impl AgentTool for PutInFolder {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(PutInFolder)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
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
        agents.put_in_folder((&agent, connection, id), &arguments, reply, cx);
    }
}

pub(super) struct TaskTool;

impl AgentTool for TaskTool {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(TaskTool)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            tool,
            arguments,
            reply,
            ..
        } = called;
        agents.task_tool(&agent, &tool, &arguments, reply, cx)
    }
}

pub(super) struct GiveToUser;

impl AgentTool for GiveToUser {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(GiveToUser)
    }

    fn check(self, _: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, _: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        agents.refuse_give(&agent, connection, &arguments, &reply)
    }
}
