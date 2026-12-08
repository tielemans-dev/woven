use std::collections::HashSet;
use std::sync::mpsc;
use std::time::Duration;

use gpui::{Context, Task};
use serde_json::Value;

use super::{AgentTool, Called};
use crate::agents::{Agents, NOT_ITS_SPACE, Refused, ToolResult, site, tools};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agents) enum Event {
    TabLoaded,
    TabNavigated,
    TabClosed,
    DownloadFinished,
    QuestionAnswered,
    QuestionRefused,
    TabTaken,
    TabReturned,
}

impl Event {
    const ALL: [Event; 8] = [
        Event::TabLoaded,
        Event::TabNavigated,
        Event::TabClosed,
        Event::DownloadFinished,
        Event::QuestionAnswered,
        Event::QuestionRefused,
        Event::TabTaken,
        Event::TabReturned,
    ];

    fn name(self) -> &'static str {
        tools::EVENTS[self as usize]
    }

    fn named(name: &str) -> Option<Event> {
        let at = tools::EVENTS.iter().position(|each| *each == name)?;
        Some(Event::ALL[at])
    }

    fn of_task(self) -> bool {
        matches!(self, Event::QuestionAnswered | Event::QuestionRefused)
    }

    fn words(self, tab: u64) -> String {
        match self {
            Event::TabLoaded => format!("tab {tab} to load"),
            Event::TabNavigated => format!("tab {tab} to go to another page"),
            Event::TabClosed => format!("tab {tab} to close"),
            Event::DownloadFinished => format!("a download in tab {tab} to end"),
            Event::QuestionAnswered => "an answer to its question".into(),
            Event::QuestionRefused => "an answer to its question".into(),
            Event::TabTaken => format!("you to take tab {tab}"),
            Event::TabReturned => format!("you to hand tab {tab} back"),
        }
    }
}

pub(in crate::agents) struct Watch {
    pub agent: String,
    pub connection: u64,
    pub tab: Option<u64>,
    tabs: HashSet<u64>,
    lost: HashSet<u64>,
    events: Vec<Event>,
    entry: u64,
    pub reply: mpsc::Sender<ToolResult>,
    timer: Task<()>,
}

pub(super) struct WaitForEvent {
    events: Vec<Event>,
    tab: Option<u64>,
    seconds: f64,
}

fn parsed(arguments: &Value) -> Result<WaitForEvent, String> {
    let names = arguments.get("events").and_then(Value::as_array);
    let events: Option<Vec<Event>> = names.filter(|names| !names.is_empty()).and_then(|names| {
        (names.iter())
            .map(|name| Event::named(name.as_str()?))
            .collect()
    });
    let Some(mut events) = events else {
        return Err(format!(
            "events is one or more of: {}.",
            tools::EVENTS.join(", ")
        ));
    };
    events.dedup();
    let tab = tools::tab_argument(arguments)?;
    let seconds = match arguments.get("timeout_seconds") {
        None | Some(Value::Null) => tools::EVENT_WAIT,
        Some(seconds) => match seconds.as_f64() {
            Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
                seconds.min(tools::MAX_EVENT_WAIT)
            }
            _ => {
                return Err(format!(
                    "timeout_seconds is how long to wait, more than 0 and {} at most.",
                    tools::MAX_EVENT_WAIT
                ));
            }
        },
    };
    Ok(WaitForEvent {
        events,
        tab,
        seconds,
    })
}

impl AgentTool for WaitForEvent {
    fn parse(_: &mut Agents, called: &Called, _: &mut Context<Agents>) -> Option<Self> {
        parsed(&called.arguments)
            .inspect_err(|why| _ = called.reply.send(ToolResult::error(why.clone())))
            .ok()
    }

    fn check(self, agents: &mut Agents, called: &Called, cx: &mut Context<Agents>) -> Option<Self> {
        let Called {
            agent,
            connection,
            reply,
            ..
        } = called;
        let Some(tab) = self.tab else {
            return Some(self);
        };
        let refused = match agents.watchable(agent, tab, cx) {
            true => return Some(self),
            false => (agents.may_act(agent, tab, tools::WAIT_FOR_EVENT, cx).err())
                .unwrap_or_else(|| Refused::new(NOT_ITS_SPACE)),
        };
        let site = site(&agents.browser.tab(tab, cx).url);
        let words = agents.log_words(tab, &refused.why, cx);
        agents.note_page(
            agent,
            (*connection, tab),
            tools::WAIT_FOR_EVENT,
            &site,
            &words,
        );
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
        let WaitForEvent {
            events,
            tab,
            seconds,
        } = self;
        let tabs = match tab {
            Some(_) => HashSet::new(),
            None => (agents.agent_tabs_seen(&agent, cx).into_iter())
                .map(|seen| seen.id)
                .filter(|&each| !agents.withheld(&agent, each))
                .collect(),
        };
        agents.note_on(&agent, connection, tools::WAIT_FOR_EVENT, "", "", "");
        cx.notify();
        let id = agents.next_request;
        agents.next_request += 1;
        let after = Duration::from_secs_f64(seconds);
        let timer = cx.spawn(async move |agents, cx| {
            cx.background_executor().timer(after).await;
            _ = agents.update(cx, |agents, _| agents.waited_out(id, seconds));
        });
        let watch = Watch {
            agent,
            connection,
            tab,
            tabs,
            lost: HashSet::new(),
            events,
            entry: agents.logged,
            reply,
            timer,
        };
        agents.in_flight.watching.insert(id, watch);
    }
}

impl Agents {
    fn watchable(&self, agent: &str, tab: u64, cx: &gpui::App) -> bool {
        self.owns(agent, tab, cx)
            && !self.withheld(agent, tab)
            && self.browser.off_limits(tab, cx).is_none()
    }

    fn watches(&self, watch: &Watch, tab: u64, event: Event, cx: &gpui::App) -> bool {
        if watch.lost.contains(&tab) || !watch.events.contains(&event) {
            return false;
        }
        let named = match watch.tab {
            Some(only) => only == tab,
            None => watch.tabs.contains(&tab) || self.watchable(&watch.agent, tab, cx),
        };
        let seen = match event {
            Event::TabLoaded | Event::TabNavigated => {
                self.watchable(&watch.agent, tab, cx) && !self.held.contains_key(&tab)
            }
            _ => true,
        };
        named && seen
    }

    pub(in crate::agents) fn watch_lost(&mut self, tab: u64) {
        for watch in self.in_flight.watching.values_mut() {
            watch.lost.insert(tab);
        }
    }

    fn waited_out(&mut self, id: u64, seconds: f64) {
        let Some(watch) = self.in_flight.watching.remove(&id) else {
            return;
        };
        watch.timer.detach();
        let names: Vec<&str> = watch.events.iter().map(|event| event.name()).collect();
        _ = watch.reply.send(ToolResult::text(format!(
            "No event in {seconds} s: none of {} happened.",
            names.join(", ")
        )));
    }

    pub(in crate::agents) fn tab_event(
        &mut self,
        tab: u64,
        event: Event,
        how: &str,
        cx: &mut Context<Self>,
    ) {
        if event == Event::TabReturned {
            for watch in self.in_flight.watching.values_mut() {
                watch.lost.remove(&tab);
            }
        }
        let woken: Vec<u64> = (self.in_flight.watching.iter())
            .filter(|(_, watch)| self.watches(watch, tab, event, cx))
            .map(|(&id, _)| id)
            .collect();
        self.wake(woken, event, tab, how, cx);
        if event == Event::TabTaken {
            self.watch_lost(tab);
        }
    }

    pub(in crate::agents) fn agent_event(
        &mut self,
        agent: &str,
        tab: u64,
        event: Event,
        how: &str,
        cx: &mut Context<Self>,
    ) {
        let woken: Vec<u64> = (self.in_flight.watching.iter())
            .filter(|(_, watch)| watch.agent == agent && watch.events.contains(&event))
            .filter(|(_, watch)| event.of_task() || watch.tab.is_none_or(|only| only == tab))
            .map(|(&id, _)| id)
            .collect();
        self.wake(woken, event, tab, how, cx);
    }

    fn wake(&mut self, woken: Vec<u64>, event: Event, tab: u64, how: &str, cx: &mut Context<Self>) {
        for id in woken {
            let Some(watch) = self.in_flight.watching.remove(&id) else {
                continue;
            };
            let line = match (tab, how) {
                (0, _) => format!("{}.", event.name()),
                (_, "") => format!("{} on tab {tab}.", event.name()),
                (_, how) => format!("{} on tab {tab}: {how}.", event.name()),
            };
            if let Some(entry) = self.logged_mut(watch.entry) {
                entry.target = event.words(tab).into();
            }
            _ = watch.reply.send(ToolResult::text(line));
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, parsed, tools};
    use serde_json::json;

    #[test]
    fn each_listed_event_has_its_own_kind() {
        for name in tools::EVENTS {
            assert_eq!(Event::named(name).map(Event::name), Some(name));
        }
        assert_eq!(Event::named("page_text"), None);
    }

    #[test]
    fn a_wait_names_its_events_and_keeps_to_its_time() {
        let wait = parsed(&json!({ "events": ["tab_loaded", "tab_closed"] })).unwrap();
        assert_eq!(wait.events, [Event::TabLoaded, Event::TabClosed]);
        assert_eq!((wait.tab, wait.seconds), (None, tools::EVENT_WAIT));
        let long = json!({ "events": ["tab_taken"], "tab": 20, "timeout_seconds": 9000 });
        let wait = parsed(&long).unwrap();
        assert_eq!((wait.tab, wait.seconds), (Some(20), tools::MAX_EVENT_WAIT));
        for wrong in [
            json!({}),
            json!({ "events": [] }),
            json!({ "events": ["page_changed"] }),
            json!({ "events": ["tab_loaded"], "timeout_seconds": 0 }),
            json!({ "events": ["tab_loaded"], "timeout_seconds": "soon" }),
            json!({ "events": ["tab_loaded"], "tab": "first" }),
        ] {
            assert!(parsed(&wrong).is_err(), "{wrong}");
        }
    }
}
