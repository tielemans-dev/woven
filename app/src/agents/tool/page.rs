use std::sync::mpsc;

use gpui::{App, Context};
use serde_json::Value;

use super::{AgentTool, Called};
use crate::agents::{
    Act, Agents, CHANGES_ASK, COLOR_SHUT, FENCED, Fenced, PASSWORDS, PageAction, Reading, Refused,
    Run, Show, ToolResult, WEB_ONLY, WaitText, act_of, fence, is_web, next_entry_id,
    off_limits_refused, page, point, request, site, tools, wait_text,
};

pub(super) struct ReadPage {
    tab: u64,
    from: usize,
    before: u64,
}

impl AgentTool for ReadPage {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        let tab = agents.call_tab(agent, *connection, arguments, reply, cx)?;
        let from = match arguments.get("from") {
            None | Some(Value::Null) => 0,
            Some(from) => match from.as_u64() {
                Some(from) => from as usize,
                None => {
                    _ = reply.send(ToolResult::error(
                        "from is a character of the page's text to start at, from 0.",
                    ));
                    return None;
                }
            },
        };
        Some(ReadPage {
            tab,
            from,
            before: 0,
        })
    }

    fn check(
        mut self,
        agents: &mut Agents,
        called: &Called,
        cx: &mut Context<Agents>,
    ) -> Option<Self> {
        let Called {
            id,
            agent,
            connection,
            reply,
            ..
        } = called;
        let mut reading = act_of(agent, *connection, *id, self.tab, reply.clone());
        reading.action = "read_page";
        agents.read_or_stop(reading, cx)?;
        self.before = next_entry_id();
        (agents.act(agent, *connection, self.tab, "read_page", reply, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, _: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let ReadPage { tab, from, before } = self;
        let note = String::new();
        agents.read_page(Reading {
            agent,
            connection,
            entry: Some(agents.logged)
                .filter(|entry| *entry >= before)
                .unwrap_or(0),
            tab,
            reply,
            note,
            from,
        });
    }
}

pub(super) struct PageLog {
    tab: u64,
}

impl AgentTool for PageLog {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        let tab = agents.call_tab(agent, *connection, arguments, reply, cx)?;
        Some(PageLog { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let tab = self.tab;
        let Err(refused) = agents.may_act(agent, tab, "read_page", cx) else {
            let mut act = act_of(agent, *connection, called.id, tab, reply.clone());
            act.action = tools::PAGE_LOG_FAILED;
            agents.read_or_stop(act, cx)?;
            return Some(self);
        };
        let site = site(&agents.browser.tab(tab, cx).url);
        let why = agents.log_words(tab, &refused.why, cx);
        let action = tools::PAGE_LOG_FAILED;
        agents.note_page(agent, (*connection, tab), action, &site, &why);
        cx.notify();
        _ = reply.send(refused.into());
        None
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let tab = self.tab;
        let (log, developer_mode) = agents.browser.page_log(&agent, tab);
        let action = match developer_mode {
            true => tools::CONSOLE,
            false => tools::PAGE_LOG_FAILED,
        };
        let text = tools::page_log_answer(log, developer_mode);
        let site = site(&agents.browser.tab(tab, cx).url);
        agents.note_page(&agent, (connection, tab), action, &site, "");
        cx.notify();
        agents.current.insert((agent, connection), tab);
        _ = reply.send(ToolResult::text(text));
    }
}

pub(super) struct OpenTab {
    url: String,
    wait: Option<WaitText>,
    show: Show,
}

impl OpenTab {
    fn act(self, agents: &mut Agents, called: &Called, reply: mpsc::Sender<ToolResult>) -> Act {
        let host = site(&self.url);
        Act {
            action: "open_tab",
            searched: std::mem::take(&mut agents.ctx.searched),
            strand: agents.ctx.strand.clone().unwrap_or_default(),
            what: format!("open {host}"),
            url: self.url,
            page: PageAction::Quiet,
            show: self.show,
            wait: self.wait,
            ..act_of(&called.agent, called.connection, called.id, 0, reply)
        }
    }
}

impl AgentTool for OpenTab {
    fn parse(agents: &mut Agents, called: &Called, _: &mut Context<Agents>) -> Option<Self> {
        let Called {
            arguments, reply, ..
        } = called;
        let url = agents.url_argument(arguments, reply)?;
        let wait = wait_text(arguments, reply)?;
        let show = match Show::answer(arguments) {
            Ok(show) => show.whole(),
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                return None;
            }
        };
        Some(OpenTab { url, wait, show })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        if is_web(&self.url) {
            return Some(self);
        }
        let host = site(&self.url);
        let act = self.act(agents, called, called.reply.clone());
        let refused = Refused::of(tools::Kind::NotWebPage, WEB_ONLY);
        agents.refuse(act, &host, refused, cx);
        None
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let host = site(&self.url);
        let act = self.act(agents, &called, called.reply.clone());
        agents.open_in_profile(act, host, &called.arguments, cx);
    }
}

pub(super) struct PageTool {
    tab: u64,
    show: Show,
}

impl AgentTool for PageTool {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            tool,
            arguments,
            reply,
            ..
        } = called;
        let tab = match tools::tab_argument(arguments) {
            Ok(Some(tab)) => tab,
            Ok(None) => match agents.default_tab(agent, *connection, cx) {
                Ok(tab) => tab,
                Err(refused) => {
                    _ = reply.send(refused.into());
                    return None;
                }
            },
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                return None;
            }
        };
        let show = match tool.as_str() {
            "navigate" => Show::answer(arguments),
            _ => Show::argument(arguments),
        };
        let show = match show {
            Ok(show) => show,
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                return None;
            }
        };
        Some(PageTool { tab, show })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let by = (called.agent.as_str(), called.connection, called.id);
        let by = (by.0, by.1, by.2, called.tool.as_str(), self.tab);
        (!agents.page_off_limits(by, &called.reply, cx)).then_some(self)
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id,
            agent,
            connection,
            tool,
            arguments,
            reply,
            ..
        } = called;
        let by = (agent.as_str(), connection, id, tool.as_str(), self.tab);
        agents.page_tool_on(by, &arguments, self.show, reply, None, cx);
    }
}

pub(super) struct RunSteps {
    tab: u64,
    steps: Vec<Value>,
    show: Show,
}

impl AgentTool for RunSteps {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        let Called {
            arguments, reply, ..
        } = called;
        let steps = arguments.get("steps").and_then(Value::as_array).cloned();
        let steps = steps.unwrap_or_default();
        let action = |step: &Value| {
            step.get("action")
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let wrong = steps.iter().position(|step| {
            !action(step).is_some_and(|action| tools::STEPS.contains(&action.as_str()))
        });
        if steps.is_empty() || steps.len() > tools::MAX_STEPS || wrong.is_some() {
            _ = reply.send(ToolResult::error(format!(
                "steps is 1 to {} steps, each with an action: {}.",
                tools::MAX_STEPS,
                tools::STEPS.join(", ")
            )));
            return None;
        }
        let pictures = steps.iter().rev().skip(1);
        if pictures
            .filter_map(action)
            .any(|action| action == "screenshot")
        {
            _ = reply.send(ToolResult::error(
                "A screenshot is only the last step, as its picture is the run's answer.",
            ));
            return None;
        }
        let show = match Show::argument(arguments) {
            Ok(show) => show,
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                return None;
            }
        };
        Some(RunSteps { tab, steps, show })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        for step in &self.steps {
            let action = step["action"].as_str()?;
            if let Some(reason) = agents.block_batch(action) {
                agents.note_on(
                    &called.agent,
                    called.connection,
                    "Tool policy",
                    "",
                    action,
                    reason,
                );
                let _ = called.reply.send(ToolResult::error(reason));
                cx.notify();
                return None;
            }
        }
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
        let RunSteps { tab, steps, show } = self;
        let host = site(&agents.browser.tab(tab, cx).url);
        agents.note_page(&agent, (connection, tab), "run_steps", &host, "");
        let (_, step) = mpsc::channel();
        let (steps, done, wait) = (steps.into(), Vec::new(), None);
        let run = Run {
            agent,
            connection,
            call: id,
            tab,
            steps,
            done,
            step,
            reply,
            wait,
            show,
        };
        agents.next_step(run, cx);
        agents.advance(cx);
    }
}

pub(super) struct Upload {
    tab: u64,
}

impl AgentTool for Upload {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(Upload { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let tab = self.tab;
        let host = site(&agents.browser.tab(tab, cx).url);
        let Err(refused) = agents.may_act(agent, tab, "upload", cx) else {
            let mut act = act_of(agent, *connection, called.id, tab, reply.clone());
            act.action = "upload";
            act.what = format!("choose files on {host}");
            agents.read_or_stop(act, cx)?;
            return Some(self);
        };
        let logged = agents.log_words(tab, &refused.why, cx);
        agents.note_page(agent, (*connection, tab), "upload", &host, &logged);
        cx.notify();
        _ = reply.send(refused.into());
        None
    }

    fn run(self, agents: &mut Agents, called: Called, cx: &mut Context<Agents>) {
        let Called {
            id: call,
            agent,
            connection,
            arguments,
            reply,
            ..
        } = called;
        let (agent, tab) = (agent.as_str(), self.tab);
        let Some(name) = arguments.get("ref").and_then(Value::as_str) else {
            _ = reply.send(ToolResult::error("upload needs a ref."));
            return;
        };
        #[cfg(unix)]
        let give = match agents.upload_files(agent, &arguments) {
            None => Vec::new(),
            Some(Ok(files)) => files,
            Some(Err(told)) => {
                _ = reply.send(ToolResult::error(told));
                return;
            }
        };
        #[cfg(not(unix))]
        let give = Vec::new();
        let Some(element) = agents.refs.get(&tab).and_then(|refs| refs.get(name)) else {
            _ = reply.send(ToolResult::error(format!(
                "There's no element {name} in tab {tab}. Use a ref from its latest outline."
            )));
            return;
        };
        let node = element.node;
        agents.current.insert((agent.into(), connection), tab);
        let request = agents.next_request;
        agents.next_request += 1;
        let mut act = act_of(agent, connection, call, tab, reply);
        (act.action, act.page, act.element) = ("upload", PageAction::FileField, node);
        act.give = give;
        let space = agents.browser.space_of(tab, cx);
        act.upload_scope = Some((space, agents.browser.space_profile(space)));
        act.url = agents.browser.tab(tab, cx).url.to_string();
        agents.in_flight.describing.insert(request, act);
        agents.act_in_page(agent, tab, request, PageAction::FileField, node, "");
    }
}

#[cfg(unix)]
pub(super) struct ReadFile;

#[cfg(unix)]
impl AgentTool for ReadFile {
    fn parse(_: &mut Agents, _: &Called, _: &mut Context<Agents>) -> Option<Self> {
        Some(ReadFile)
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
        if called.tool != "read_file" {
            let _ = reply.send(ToolResult::error(
                "Open the folder review in Ask before editing a file.",
            ));
            return;
        }
        agents.read_file(&agent, connection, id, &arguments, reply, cx)
    }
}

pub(super) struct Request {
    tab: u64,
}

impl AgentTool for Request {
    fn parse(agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let tab = agents.called_tab(called, cx)?;
        Some(Request { tab })
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let tab = self.tab;
        let host = site(&agents.browser.tab(tab, cx).url);
        if let Some(why) = agents.off_limits(agent, tab, cx) {
            agents.note_page(agent, (*connection, tab), "request", &host, why);
            cx.notify();
            _ = reply.send(off_limits_refused(why).into());
            return None;
        }
        if !agents.owns(agent, tab, cx) {
            if let Err(refused) = agents.may_act(agent, tab, "request", cx) {
                let logged = agents.log_words(tab, &refused.why, cx);
                agents.note_page(agent, (*connection, tab), "request", &host, &logged);
                cx.notify();
                _ = reply.send(refused.into());
                return None;
            }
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
        let host = site(&agents.browser.tab(tab, cx).url);
        let requests = match request::parse(&arguments, &agents.browser.tab(tab, cx).url) {
            Ok(requests) => requests,
            Err(request::Wrong::Refused(why)) => {
                agents.note_page(&agent, (connection, tab), "request", &host, &why);
                cx.notify();
                _ = reply.send(ToolResult::error(why));
                return;
            }
            Err(request::Wrong::Malformed(why)) => {
                _ = reply.send(ToolResult::error(why));
                return;
            }
        };
        let fenced = agents.fence_of(tab, &host, cx).is_some();
        let what = match requests.iter().filter(|each| each.changes()).count() {
            0 if fenced => fence::requests(requests.len(), &host),
            0 => String::new(),
            1 => format!("make a change on {host}"),
            changes => format!("make {changes} changes on {host}"),
        };
        let act = Act {
            action: "request",
            strand: agents.ctx.strand.clone().unwrap_or_default(),
            what,
            requests,
            ..act_of(&agent, connection, id, tab, reply)
        };
        match (act.what.is_empty(), fenced) {
            (true, _) => {
                let mut act = act;
                act.what = fence::requests(act.requests.len(), &host);
                if let Some(mut act) = agents.read_or_stop(act, cx) {
                    act.what.clear();
                    agents.run(act, cx);
                }
            }
            (false, true) => agents.check(act, host, Some(FENCED), cx),
            (false, false) => agents.check(act, host, Some(CHANGES_ASK), cx),
        }
    }
}

impl Agents {
    pub(in crate::agents) fn page_tool(
        &mut self,
        agent: &str,
        connection: u64,
        call: u64,
        tool: &str,
        tab: u64,
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) {
        let by = (agent, connection, call, tool, tab);
        self.page_tool_at(by, arguments, show, reply, None, cx)
    }

    pub(in crate::agents) fn page_tool_at(
        &mut self,
        by: (&str, u64, u64, &str, u64),
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        at: Option<point::At>,
        cx: &mut Context<Self>,
    ) {
        if !self.page_off_limits(by, &reply, cx) {
            self.page_tool_on(by, arguments, show, reply, at, cx)
        }
    }

    fn page_off_limits(
        &mut self,
        (agent, connection, _, tool, tab): (&str, u64, u64, &str, u64),
        reply: &mpsc::Sender<ToolResult>,
        cx: &mut Context<Self>,
    ) -> bool {
        let host = site(&self.browser.tab(tab, cx).url);
        let Some(why) = self.off_limits(agent, tab, cx) else {
            return false;
        };
        self.note_page(agent, (connection, tab), point::logged(tool), &host, why);
        _ = reply.send(off_limits_refused(why).into());
        true
    }

    fn page_tool_on(
        &mut self,
        (agent, connection, call, tool, tab): (&str, u64, u64, &str, u64),
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        at: Option<point::At>,
        cx: &mut Context<Self>,
    ) {
        let host = site(&self.browser.tab(tab, cx).url);
        if at.is_none() && tools::POSITION.contains(&tool) {
            let by = (agent, connection, call, tool, tab);
            return self.point(by, arguments, show, reply, cx);
        }
        let string = |name: &str| {
            arguments
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let element = match (&at, string("ref")) {
            (Some(at), _) => at.found.first().cloned().flatten(),
            (None, Some(name)) => match self.refs.get(&tab).and_then(|refs| refs.get(&name)) {
                Some(element) => Some(element.clone()),
                None => {
                    _ = reply.send(ToolResult::failed(
                        tools::Kind::NotFound,
                        format!(
                            "There's no element {name} in tab {tab}. Use a ref from its latest \
                             outline."
                        ),
                    ));
                    return;
                }
            },
            (None, None) => None,
        };
        let point = at.as_ref().map(|at| at.points[0]);
        let at_point = point.map_or(String::new(), |point| format!(" at {point}"));
        let label = |element: &page::Element| match element.name.is_empty() {
            true => element.role.clone(),
            false => page::curly(&element.name, 60),
        };
        let mut act = Act {
            action: "snapshot",
            searched: std::mem::take(&mut self.ctx.searched),
            strand: self.ctx.strand.clone().unwrap_or_default(),
            element: element.as_ref().map_or(0, |element| element.node),
            show,
            ..act_of(agent, connection, call, tab, reply)
        };
        let mut risk = None;
        let mut sends = false;
        let edited = self.unkept.edits(tab).any();
        let sensitive = self.sensitive_why(&act, &host, cx).is_some();
        match tool {
            "navigate" => {
                act.show = show.whole();
                let Some(wait) = wait_text(arguments, &act.reply) else {
                    return;
                };
                act.wait = wait;
                let url = string("url").unwrap_or_default();
                match url.trim() {
                    "back" => {
                        (act.action, act.page, act.note) =
                            ("back", PageAction::Back, "Went back.".into())
                    }
                    "forward" => {
                        (act.action, act.page, act.note) =
                            ("forward", PageAction::Forward, "Went forward.".into())
                    }
                    _ => {
                        let Some(url) = self.url_argument(arguments, &act.reply) else {
                            return;
                        };
                        let to = site(&url);
                        act.action = "navigate";
                        act.page = PageAction::Quiet;
                        act.what = format!("open {to}");
                        act.url = url;
                        if !is_web(&act.url) {
                            let refused = Refused::of(tools::Kind::NotWebPage, WEB_ONLY);
                            return self.refuse(act, &to, refused, cx);
                        }
                        let risk = self.opening(&mut act, &to, cx);
                        return self.check(act, to, risk, cx);
                    }
                }
            }
            "snapshot" => {
                act.show = match (show, &element) {
                    (Show::Nothing, _) => Show::Nothing,
                    (_, Some(element)) => Show::Element(element.node),
                    (_, None) => Show::Full,
                };
                act.element = 0;
            }
            "screenshot" => (act.action, act.page) = ("screenshot", PageAction::Screenshot),
            "click" | "click_at" => {
                act.action = "click";
                act.page = PageAction::Click;
                sends = true;
                match (&element, point) {
                    (Some(element), _) => {
                        act.note =
                            format!("Clicked {} {}{at_point}.", element.role, label(element));
                        act.say(&host, |on| format!("click {}{on}", label(element)));
                        risk = self.click_risk(tab, &host, element, sensitive);
                    }
                    (None, Some(point)) => {
                        act.note =
                            format!("Clicked at {point}, where nothing on the page is named.");
                        act.say(&host, |on| format!("click at {point}{on}"));
                    }
                    (None, None) => {
                        _ = act.reply.send(ToolResult::error("click needs a ref."));
                        return;
                    }
                }
                if let Some(at) = &at {
                    act.page = PageAction::ClickAt;
                    act.text = tools::point_text(&at.points);
                }
            }
            "drag" => {
                let Some(at) = &at else {
                    _ = act.reply.send(ToolResult::error("drag needs two points."));
                    return;
                };
                act.action = "drag";
                act.page = PageAction::Drag;
                sends = true;
                let to = at.found.get(1).cloned().flatten();
                let end = |found: &Option<page::Element>, point: &tools::Point| match found {
                    Some(element) => label(element),
                    None => point.to_string(),
                };
                let (from, to_words) = (end(&element, &at.points[0]), end(&to, &at.points[1]));
                act.note = format!("Dragged {from} to {to_words}.");
                act.say(&host, |on| format!("drag {from} to {to_words}{on}"));
                risk = [&element, &to]
                    .into_iter()
                    .flatten()
                    .find_map(|element| self.click_risk(tab, &host, element, sensitive));
                let to = to.as_ref().map_or(0, |element| element.node);
                act.text = format!("{} {to}", tools::point_text(&at.points));
            }
            "type" | "type_at" => {
                let Some(text) = string("text").filter(|_| element.is_some() || at.is_some())
                else {
                    _ = act
                        .reply
                        .send(ToolResult::error("type needs a ref and text."));
                    return;
                };
                act.action = "type";
                if element.as_ref().is_some_and(|element| element.password) {
                    let refused = Refused::of(tools::Kind::Password, PASSWORDS);
                    return self.refuse(act, &host, refused, cx);
                }
                if element
                    .as_ref()
                    .is_some_and(|element| element.role == "ColorWell")
                {
                    _ = act.reply.send(ToolResult::error(COLOR_SHUT));
                    return;
                }
                let submit = arguments
                    .get("submit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                act.page = match (at.is_some(), submit) {
                    (false, true) => PageAction::TypeSubmit,
                    (false, false) => PageAction::Type,
                    (true, true) => PageAction::TypeAtSubmit,
                    (true, false) => PageAction::TypeAt,
                };
                let entered = if submit { " and pressed Enter" } else { "" };
                act.note = match (&element, point) {
                    (Some(element), _) => {
                        format!("Typed into {}{at_point}{entered}.", label(element))
                    }
                    (None, point) => format!(
                        "Typed at {}{entered}, where nothing on the page is named.",
                        point.map_or(String::new(), |point| point.to_string())
                    ),
                };
                act.say(&host, |on| format!("send {}{on}", page::curly(&text, 60)));
                let outline = self.outlines.get(&tab);
                let broken = text.contains(['\n', '\r'])
                    && (element.as_ref()).is_some_and(|element| {
                        outline.is_some_and(|outline| outline.is_editor(element.node))
                    });
                let enter = submit || broken;
                sends = enter;
                let pressing = (enter.then(|| {
                    page::pressing_risk(&host, sensitive, outline, "Enter", element.as_ref())
                }))
                .flatten();
                let into = element.as_ref().map_or(at_point.trim().to_string(), label);
                self.unkept.entered(tab, &into);
                risk = match pressing {
                    Some(pressing) => {
                        let control = label(&pressing.control);
                        let typed = format!("{} into {into}", page::curly(&text, 60));
                        act.say(&host, |on| match pressing.surely {
                            true => {
                                format!("press Enter to click {control}{on} after typing {typed}")
                            }
                            false => format!(
                                "press Enter, which may click {control}{on}, after typing {typed}"
                            ),
                        });
                        Some(pressing.why)
                    }
                    None if enter => page::risk(&host, "submit", false, sensitive).or_else(|| {
                        outline
                            .is_none_or(|o| o.unclear_key("Enter", element.as_ref(), true))
                            .then_some(page::UNVERIFIED_FORM)
                    }),
                    None => None,
                };
                match &element {
                    Some(element) => self.unshown(&mut act, element, tab, cx),
                    None => {
                        self.unkept.mark(tab);
                        act.asks.clear();
                    }
                }
                act.text = match &at {
                    Some(at) => format!("{}\n{text}", tools::point_text(&at.points)),
                    None => text,
                };
            }
            "select" => {
                let option = string("option").unwrap_or_default().trim().to_string();
                let Some(element) = element.as_ref().filter(|_| !option.is_empty()) else {
                    _ = act
                        .reply
                        .send(ToolResult::error("select needs a ref and an option."));
                    return;
                };
                act.action = "select_option";
                act.page = PageAction::Select;
                sends = true;
                act.field = match element.name.is_empty() {
                    true => element.role.clone(),
                    false => format!("{} {}", element.role, label(element)),
                };
                let chose = page::curly(&page::one_line(&option), 60);
                act.note = format!("Chose {chose} in the {}.", act.field);
                act.say(&host, |on| {
                    format!("choose {chose} in {}{on}", label(element))
                });
                let outline = self.outlines.get(&tab);
                let message = outline.is_some_and(|outline| outline.sends_message(element.form));
                risk = page::risk(&host, &element.name, message, sensitive)
                    .or_else(|| page::risk(&host, &option, message, sensitive));
                self.unkept.entered(tab, &act.field);
                self.unshown(&mut act, element, tab, cx);
                act.text = option;
            }
            "press_key" => {
                let key = string("key").unwrap_or_default();
                if !page::KEYS.contains(&key.as_str()) {
                    let keys = page::KEYS.join(", ");
                    _ = act
                        .reply
                        .send(ToolResult::error(format!("key is one of {keys}.")));
                    return;
                }
                act.action = "press_key";
                act.page = PageAction::Key;
                self.unkept.entered(tab, "");
                sends = true;
                act.note = format!("Pressed {key}.");
                act.say(&host, |on| {
                    format!("press Enter, which may send a form{on}")
                });
                let outline = self.outlines.get(&tab);
                risk = match page::pressing_risk(&host, sensitive, outline, &key, None) {
                    Some(pressing) => {
                        let control = label(&pressing.control);
                        act.say(&host, |on| match pressing.surely {
                            true => format!("press {key} to click {control}{on}"),
                            false => format!("press {key}, which may click {control}{on}"),
                        });
                        Some(pressing.why)
                    }
                    None => (key == "Enter")
                        .then(|| page::risk(&host, "submit", false, sensitive))
                        .flatten()
                        .or_else(|| {
                            let uncertain = outline.map_or(key == "Enter" && edited, |o| {
                                o.unclear_key(&key, None, edited)
                            });
                            uncertain.then_some(page::UNVERIFIED_FORM)
                        }),
                };
                act.text = key;
            }
            _ => {
                let direction = string("direction");
                let up = direction.as_deref() == Some("up");
                let way = if up { "up" } else { "down" };
                act.action = "scroll";
                act.page = if up {
                    PageAction::ScrollUp
                } else {
                    PageAction::ScrollDown
                };
                act.note = match (&element, direction) {
                    (Some(element), None) => {
                        act.page = PageAction::ScrollTo;
                        format!("Scrolled to {}.", label(element))
                    }
                    (Some(element), Some(_)) => format!("Scrolled {way} in {}.", label(element)),
                    (None, _) => format!("Scrolled {way}."),
                };
            }
        }
        if risk.is_none()
            && let Some(at) = at.as_ref()
            && at
                .found
                .iter()
                .any(|hit| hit.as_ref().is_none_or(|e| e.name.trim().is_empty()))
            && (tool == "type_at"
                || edited
                || sensitive
                || self
                    .outlines
                    .get(&tab)
                    .is_none_or(|o| o.needs_named_target(&host)))
            && self.sensitive_page(&act, cx).is_none()
            && (self
                .entry_tier(agent, connection, tab)
                .allows(crate::agents::tier::Why::Act)
                || self.said_always(agent, &host, crate::agents::tier::Why::Act))
        {
            return self.refuse(act,&host,Refused::new("This control could not be identified safely. Use a named control or hand the tab to the user."),cx);
        }
        if sends
            && risk != Some(page::ORDER)
            && self
                .fence_in(&self.fence_profile(&act, cx), &host)
                .is_some()
        {
            risk = Some(FENCED);
        }
        if matches!(
            act.action,
            "snapshot" | "screenshot" | "scroll" | "back" | "forward"
        ) {
            let Some(looked) = self.read_or_stop(act, cx) else {
                return;
            };
            act = looked;
        }
        self.check(act, host, risk, cx);
    }

    pub(in crate::agents) fn opening(
        &self,
        act: &mut Act,
        site: &str,
        cx: &App,
    ) -> Option<&'static str> {
        match self.fence_in(&self.fence_profile(act, cx), site) {
            Some(entry) => {
                act.fenced = Fenced::Open(entry);
                Some(FENCED)
            }
            None if self.said_never(&act.agent, site) => Some(page::SENSITIVE),
            None => (self.sensitive_why(act, site, cx)).map(|_| page::SENSITIVE),
        }
    }
}
