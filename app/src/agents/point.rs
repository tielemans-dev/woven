use std::sync::mpsc;

use gpui::Context;
use serde_json::Value;

use super::{Agents, Failure, PageAction, Show, ToolResult, page, site, tools};

pub(super) struct Pointing {
    pub(super) agent: String,
    pub(super) connection: u64,
    pub(super) call: u64,
    pub(super) tool: String,
    pub(super) tab: u64,
    pub(super) target: Option<(u64, String, String)>,
    pub(super) arguments: Value,
    pub(super) show: Show,
    pub(super) searched: bool,
    pub(super) strand: String,
    pub(super) points: Vec<tools::Point>,
    pub(super) reply: mpsc::Sender<ToolResult>,
}

pub(super) struct At {
    pub(super) points: Vec<tools::Point>,
    pub(super) found: Vec<Option<page::Element>>,
}

pub(super) fn logged(tool: &str) -> &str {
    match tool {
        "click_at" => "click",
        "type_at" => "type",
        tool => tool,
    }
}

pub(super) fn found(
    text: &str,
    known: impl Fn(i64) -> Option<page::Element>,
) -> Vec<Option<page::Element>> {
    let answer: Value = serde_json::from_str(text).unwrap_or_default();
    let hits = answer.get("at").and_then(Value::as_array);
    (hits.into_iter().flatten())
        .map(|hit| {
            let node = hit.get("element").and_then(Value::as_f64).unwrap_or(0.0) as i64;
            let string = |name: &str| {
                hit.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let password = hit.get("password").and_then(Value::as_bool) == Some(true);
            (node != 0).then(|| {
                let mut element = known(node).unwrap_or_else(|| page::Element {
                    node,
                    role: string("role"),
                    name: string("name"),
                    password: false,
                    form: None,
                    secret: None,
                    card: None,
                    autofilled: None,
                });
                let label = string("name");
                if !label.is_empty()
                    && label != element.name
                    && (element.name.is_empty() || page::risk("", &label, true, false).is_some())
                {
                    element.name = label;
                }
                element.password |= password;
                element
            })
        })
        .collect()
}

impl Agents {
    pub(super) fn point(
        &mut self,
        (agent, connection, call, tool, tab): (&str, u64, u64, &str, u64),
        arguments: &Value,
        show: Show,
        reply: mpsc::Sender<ToolResult>,
        cx: &gpui::App,
    ) {
        let points = match tools::points(tool, arguments) {
            Ok(points) => points,
            Err(why) => {
                _ = reply.send(ToolResult::error(why));
                return;
            }
        };
        if tool == "type_at" && arguments.get("text").and_then(Value::as_str).is_none() {
            _ = reply.send(ToolResult::error("type_at needs x, y and text."));
            return;
        }
        self.current.insert((agent.into(), connection), tab);
        let request = self.next_request;
        self.next_request += 1;
        let text = tools::point_text(&points);
        let space = self.browser.space_of(tab, cx);
        let pointing = Pointing {
            target: Some((
                space,
                self.browser.space_profile(space),
                self.browser.tab(tab, cx).url.to_string(),
            )),
            agent: agent.into(),
            connection,
            call,
            tool: tool.into(),
            tab,
            arguments: arguments.clone(),
            show,
            searched: std::mem::take(&mut self.ctx.searched),
            strand: self.ctx.strand.clone().unwrap_or_default(),
            points,
            reply,
        };
        self.in_flight.pointing.insert(request, pointing);
        self.act_in_page(agent, tab, request, PageAction::Hit, 0, &text);
    }

    pub(super) fn pointed(
        &mut self,
        pointing: Pointing,
        text: String,
        error: Option<Failure>,
        cx: &mut Context<Self>,
    ) {
        let Pointing {
            target,
            agent,
            connection,
            call,
            tool,
            tab,
            arguments,
            show,
            searched,
            strand,
            points,
            reply,
        } = pointing;
        let refs = self.refs.get(&tab);
        let known = |node| refs.and_then(|refs| refs.of_node(node)).cloned();
        let found = found(&text, known);
        let still_here = target.is_some_and(|(space, profile, url)| {
            space != 0
                && self.browser.space_of(tab, cx) == space
                && self.browser.space_profile(space) == profile
                && self.browser.tab(tab, cx).url.as_ref() == url
        });
        let failed = match error {
            _ if !still_here
                || self.held.contains_key(&tab)
                || self.in_field.contains(&tab)
                || self.came_to(tab, cx).is_some()
                || self.may_act(&agent, tab, logged(&tool), cx).is_err() =>
            {
                Some((
                    Some(tools::Kind::Outside),
                    "The page or its permissions changed. Check the page again.".into(),
                ))
            }
            Some(failure) => Some((failure.kind(), text)),
            None if found.len() != points.len() => Some((
                None,
                "The page couldn't be checked at that point. Try again.".into(),
            )),
            None => None,
        };
        self.as_strand(&strand, |agents| {
            agents.as_call(call, |agents| {
                agents.searching(searched, |agents| {
                    if let Some((kind, why)) = failed {
                        let host = site(&agents.browser.tab(tab, cx).url);
                        agents.note_page(&agent, (connection, tab), logged(&tool), &host, &why);
                        cx.notify();
                        _ = reply.send(ToolResult {
                            kind,
                            ..ToolResult::error(why)
                        });
                        return;
                    }
                    agents.aimed(
                        &agent,
                        connection,
                        call,
                        tools::aimed(&tool, &points, &found),
                    );
                    let at = At { points, found };
                    let by = (agent.as_str(), connection, call, tool.as_str(), tab);
                    agents.page_tool_at(by, &arguments, show, reply, Some(at), cx)
                })
            })
        })
    }

    pub(super) fn click_risk(
        &self,
        tab: u64,
        host: &str,
        element: &page::Element,
        sensitive: bool,
    ) -> Option<&'static str> {
        let outline = self.outlines.get(&tab);
        let message = outline.is_some_and(|outline| outline.sends_message(element.form));
        match page::moves_money(outline, element) {
            true => Some(page::ORDER),
            false => page::risk(host, &element.name, message, sensitive).or_else(|| {
                outline
                    .filter(|o| o.unclear_activation(element, self.unkept.edits(tab).any()))
                    .map(|_| page::UNVERIFIED_FORM)
            }),
        }
    }
}
