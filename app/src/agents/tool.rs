use std::sync::mpsc;
use std::time::Instant;

use gpui::Context;
use serde_json::Value;

use super::{Agents, Call, Refused, ToolResult, is_task, task, tools};

mod offered;
mod own;
mod page;
mod sign_in;
mod tabs;
pub(super) mod wait;

pub(super) struct Called {
    pub id: u64,
    pub agent: String,
    pub connection: u64,
    pub tool: String,
    pub arguments: Value,
    pub reply: mpsc::Sender<ToolResult>,
    pub at: Instant,
}

pub(super) trait AgentTool: Sized {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self>;

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self>;

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>);
}

pub(super) type Runs = fn(&mut Agents, Called, &mut Context<Agents>);

pub(super) fn named(tool: &str, task: bool) -> Option<Runs> {
    use offered::*;
    use own::*;
    use page::*;
    use tabs::*;
    use wait::*;
    Some(match tool {
        "list_tabs" => Agents::run_tool::<ListTabs>,
        "your_tabs" => Agents::run_tool::<YourTabs>,
        "read_page" => Agents::run_tool::<ReadPage>,
        "page_log" => Agents::run_tool::<PageLog>,
        super::offered::LIST => Agents::run_tool::<OfferedTools>,
        super::offered::USE => Agents::run_tool::<UseOffered>,
        "open_tab" => Agents::run_tool::<OpenTab>,
        "list_profiles" => Agents::run_tool::<ListProfiles>,
        "navigate" | "snapshot" | "click" | "type" | "select" | "press_key" | "scroll"
        | "screenshot" | "click_at" | "type_at" | "drag" => Agents::run_tool::<PageTool>,
        "run_steps" => Agents::run_tool::<RunSteps>,
        "upload" => Agents::run_tool::<Upload>,
        tools::SIGN_IN => Agents::run_tool::<sign_in::SignIn>,
        #[cfg(unix)]
        "read_file" | "edit_file" => Agents::run_tool::<ReadFile>,
        "hand_off" => Agents::run_tool::<HandOff>,
        "sort_tabs_by_site" if !task => Agents::run_tool::<SortTabsBySite>,
        "done" if !task => Agents::run_tool::<Done>,
        "pin_tab" | "unpin_tab" | "remove_tab" if !task => Agents::run_tool::<Pin>,
        "close_tab" => Agents::run_tool::<CloseTab>,
        "split_tabs" => Agents::run_tool::<SplitTabs>,
        "add_to_split" => Agents::run_tool::<AddToSplit>,
        "separate_tab" => Agents::run_tool::<SeparateTab>,
        "list_split" => Agents::run_tool::<ListSplit>,
        super::keep::GIVE_TO_USER => Agents::run_tool::<GiveToUser>,
        "ask_for_tab" => Agents::run_tool::<AskForTab>,
        "request" => Agents::run_tool::<Request>,
        "title" => Agents::run_tool::<Title>,
        tools::WAIT_FOR_EVENT => Agents::run_tool::<WaitForEvent>,
        "put_in_folder" if task => Agents::run_tool::<PutInFolder>,
        "ask" | "finish" if task => Agents::run_tool::<TaskTool>,
        _ => return None,
    })
}

impl Agents {
    pub(super) fn dispatch(&mut self, call: Call, cx: &mut Context<Self>) {
        self.guard_tool(call, super::tool_policy::Resume::Dispatch, cx)
    }
    pub(super) fn dispatch_checked(&mut self, call: Call, cx: &mut Context<Self>) {
        if call.tool == tools::SEARCHED {
            return self.search(call, cx);
        }
        if call.tool == tools::STRAND {
            return self.strand(call, cx);
        }
        let Some(called) = self.ready_call(call, cx) else {
            return;
        };
        let Some(runs) = named(&called.tool, is_task(&called.agent)) else {
            _ = called.reply.send(ToolResult::error(format!(
                "There's no tool {}.",
                called.tool
            )));
            return;
        };
        runs(self, called, cx);
    }

    fn ready_call(&mut self, call: Call, cx: &mut Context<Self>) -> Option<Called> {
        let Call {
            id,
            agent,
            connection,
            tool,
            arguments,
            reply,
            at,
            ..
        } = call;
        if self.names_returned(&agent, &arguments) {
            _ = reply.send(Refused::new(task::handed::RETURNED).into());
            return None;
        }
        if self.in_use_call((&agent, connection, id), &tool, &arguments, &reply, cx) {
            return None;
        }
        Some(Called {
            id,
            agent,
            connection,
            tool,
            arguments,
            reply,
            at,
        })
    }

    pub(super) fn run_tool<T: AgentTool>(&mut self, called: Called, cx: &mut Context<Self>) {
        let Some(tool) = T::parse(self, &called, cx) else {
            return;
        };
        let Some(tool) = tool.check(self, &called, cx) else {
            return;
        };
        tool.run(self, called, cx);
    }

    fn called_tab(&mut self, called: &Called, cx: &mut Context<Self>) -> Option<u64> {
        let Called {
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        self.tab_for(agent, *connection, arguments, reply, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_task, named, tools};

    const BEFORE: [&str; 3] = [tools::SEARCHED, tools::STRAND, tools::YOUR_TABS[1]];

    #[test]
    fn every_listed_tool_has_a_type() {
        for agent in ["claude-code", "task-1", "task-1-2"] {
            for name in tools::names(agent) {
                if BEFORE.contains(&name.as_str()) {
                    continue;
                }
                assert!(named(&name, is_task(agent)).is_some(), "{agent}: {name}");
            }
        }
    }

    #[test]
    fn a_tool_of_tasks_or_outside_agents_alone_is_theirs_alone() {
        for name in ["put_in_folder", "ask", "finish"] {
            assert!(named(name, true).is_some(), "{name}");
            assert!(named(name, false).is_none(), "{name}");
        }
        for name in [
            "pin_tab",
            "unpin_tab",
            "remove_tab",
            "sort_tabs_by_site",
            "done",
        ] {
            assert!(named(name, false).is_some(), "{name}");
            assert!(named(name, true).is_none(), "{name}");
        }
        assert!(named("sum_the_receipts", false).is_none());
        assert!(named("sum_the_receipts", true).is_none());
    }

    #[test]
    fn page_tools_share_one_type_and_others_their_own() {
        let runs = |name: &str| named(name, false).map(|runs| runs as usize);
        let page = runs("click");
        for name in [
            "navigate",
            "snapshot",
            "type",
            "select",
            "press_key",
            "scroll",
        ] {
            assert_eq!(runs(name), page, "{name}");
        }
        for name in ["screenshot", "click_at", "type_at", "drag"] {
            assert_eq!(runs(name), page, "{name}");
        }
        for name in [
            "read_page",
            "open_tab",
            "request",
            "run_steps",
            "upload",
            "close_tab",
        ] {
            assert_ne!(runs(name), page, "{name}");
        }
        assert_eq!(runs("pin_tab"), runs("remove_tab"));
        assert_ne!(runs("pin_tab"), runs("close_tab"));
    }
}
