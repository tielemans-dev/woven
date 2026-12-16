use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::channel::oneshot;
use gpui::Context;
use serde_json::{Value, json};
use woven_agents::hooks::{self as runner, Payload};

use super::Agents;

pub use woven_agents::hooks::Event as HookEvent;

#[derive(Clone, Debug, PartialEq)]
pub enum Last {
    Ran(SystemTime),
    Failed(SystemTime, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hook {
    pub id: u64,
    pub event: HookEvent,
    pub command: String,
    pub last: Option<Last>,
    pub running: usize,
}

pub(super) type Ran = oneshot::Receiver<Result<(), String>>;

pub(super) struct Hooks {
    list: Vec<Hook>,
    next: u64,
    pub(super) start: fn(String, Payload) -> Ran,
}

impl Default for Hooks {
    fn default() -> Self {
        Hooks {
            list: Vec::new(),
            next: 1,
            start: started,
        }
    }
}

fn started(command: String, payload: Payload) -> Ran {
    let (ran, heard) = oneshot::channel();
    let thread = std::thread::Builder::new().name("hook".into());
    _ = thread.spawn(move || _ = ran.send(runner::run(&command, &payload, runner::TIMEOUT)));
    heard
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Hooks {
    pub(super) fn saved(&self) -> Value {
        (self.list.iter())
            .map(|hook| {
                let (ran, failed) = match &hook.last {
                    None => (None, None),
                    Some(Last::Ran(at)) => (Some(seconds(*at)), None),
                    Some(Last::Failed(at, why)) => (Some(seconds(*at)), Some(why.clone())),
                };
                json!({
                    "event": hook.event.id(),
                    "command": hook.command,
                    "ran": ran,
                    "failed": failed,
                })
            })
            .collect()
    }

    pub(super) fn read(&mut self, saved: Option<&Value>) {
        let saved = saved.and_then(Value::as_array).into_iter().flatten();
        self.list = (saved.filter_map(|hook| {
            let event = HookEvent::from_id(hook.get("event")?.as_str()?)?;
            let command = runner::command_of(hook.get("command")?.as_str()?)?;
            let at = (hook.get("ran").and_then(Value::as_u64))
                .map(|ran| UNIX_EPOCH + Duration::from_secs(ran));
            let failed = hook.get("failed").and_then(Value::as_str);
            let last = at.map(|at| match failed {
                Some(why) => Last::Failed(at, why.to_string()),
                None => Last::Ran(at),
            });
            Some((event, command, last))
        }))
        .zip(1..)
        .map(|((event, command, last), id)| Hook {
            id,
            event,
            command,
            last,
            running: 0,
        })
        .collect();
        self.next = self.list.len() as u64 + 1;
    }
}

impl Agents {
    pub fn hooks(&self) -> &[Hook] {
        &self.hooks.list
    }

    pub fn add_hook(&mut self, event: HookEvent, typed: &str, cx: &mut Context<Self>) -> bool {
        let Some(command) = runner::command_of(typed) else {
            return false;
        };
        let id = self.hooks.next;
        self.hooks.next += 1;
        self.hooks.list.push(Hook {
            id,
            event,
            command,
            last: None,
            running: 0,
        });
        crate::log!("browser: hook {id} added on {}", event.id());
        self.save();
        cx.notify();
        true
    }

    pub fn remove_hook(&mut self, id: u64, cx: &mut Context<Self>) {
        let before = self.hooks.list.len();
        self.hooks.list.retain(|hook| hook.id != id);
        if self.hooks.list.len() == before {
            return;
        }
        crate::log!("browser: hook {id} removed");
        self.save();
        cx.notify();
    }

    pub(super) fn hook(
        &mut self,
        event: HookEvent,
        agent: &str,
        (connection, call): (u64, u64),
        cx: &mut Context<Self>,
    ) {
        if agent.is_empty() || !self.hooks.list.iter().any(|hook| hook.event == event) {
            return;
        }
        let task = self.acting_task(agent, connection, call);
        if task.is_some_and(|task| task.private || task.labels.restricted) {
            return;
        }
        let (agent, title) = match task {
            Some(task) if task.session.is_some() && task.named.is_none() => {
                (task.name.to_string(), String::new())
            }
            Some(task) => (task.name.to_string(), task.shown_title().to_string()),
            None => (self.agent_name(agent).to_string(), String::new()),
        };
        let payload = Payload {
            event,
            agent,
            title,
        };
        let start = self.hooks.start;
        for hook in (self.hooks.list.iter_mut()).filter(|hook| hook.event == event) {
            if hook.running >= runner::MOST_RUNNING {
                crate::log!("browser: hook {} left out, it's still running", hook.id);
                continue;
            }
            hook.running += 1;
            let (id, ran) = (hook.id, start(hook.command.clone(), payload.clone()));
            crate::log!("browser: hook {id} runs on {}", event.id());
            cx.spawn(async move |agents, cx| {
                let ran = ran
                    .await
                    .unwrap_or_else(|_| Err("it couldn't start".into()));
                _ = agents.update(cx, |agents, cx| agents.hook_ran(id, ran, cx));
            })
            .detach();
        }
        cx.notify();
    }

    fn hook_ran(&mut self, id: u64, ran: Result<(), String>, cx: &mut Context<Self>) {
        let Some(hook) = self.hooks.list.iter_mut().find(|hook| hook.id == id) else {
            return;
        };
        hook.running = hook.running.saturating_sub(1);
        let at = SystemTime::now();
        hook.last = Some(match ran {
            Ok(()) => Last::Ran(at),
            Err(why) => {
                crate::log!("browser: hook {id} failed: {why}");
                Last::Failed(at, why)
            }
        });
        self.save();
        cx.notify();
    }
}
