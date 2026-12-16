use super::{
    Agents, Call, Context, DISABLED, Decision, Duration, Error, IDLE, INVALID, PROFILE, Plan,
    Resume, Value, json, safe,
};
use crate::agents::{
    library::routines::Model,
    task::{Mode, Start, State, Task},
    tier::Tier,
};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::SystemTime;
use woven_agents::local::jobs::{self, Request};

mod messages;
pub(super) use messages::Channel;

const NO_MODEL: Error = "Choose a connected chat model in Settings › Models. Command clients need a model that supports text-only tasks.";
const CLOSE: Error = "This task isn’t available to this client.";
const CHANGED: Error =
    "The task or its model changed. Check its status and review the request again.";
const PRIVATE: Error = "This text is sensitive or too long to share.";
const ACTIVE: Error = "Stop the active task or wait for it to finish first.";
const MAX_JOBS: usize = 32;
const MAX_WAITERS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskAccess {
    pub save: bool,
    model: Model,
    effort: Option<String>,
}
impl TaskAccess {
    fn with_effort(&self) -> String {
        let label = self.label();
        self.effort.as_ref().map_or_else(
            || label.clone(),
            |level| format!("{label} · {level} effort"),
        )
    }
    pub fn label(&self) -> String {
        let place = self
            .model
            .origin
            .split_once(' ')
            .and_then(|(_, base)| url::Url::parse(base).ok())
            .map(|url| url.origin().ascii_serialization());
        match place {
            Some(place) => format!("{} · {place}", self.model.label),
            None => self.model.label.clone(),
        }
    }
}

#[derive(Default)]
pub(super) struct Jobs {
    pub(super) items: Vec<Job>,
    waiting: HashMap<u64, Wait>,
}
#[derive(Clone)]
pub(super) struct Job {
    pub(super) handle: String,
    access: TaskAccess,
    digest: [u8; 32],
    task: String,
    started: SystemTime,
}
struct Wait {
    call: Call,
    handle: String,
    _observer: gpui::Subscription,
    _timeout: gpui::Task<()>,
}

fn handle(client: &str, key: &str) -> String {
    let hash = Sha256::digest(format!("{}-{client}-{key}", crate::product::format_id::JOB));
    format!("job-{}", &format!("{hash:x}")[..32])
}

fn checked(text: &str) -> bool {
    !text.trim().is_empty()
        && !text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                || crate::agents::request::invisible(c)
        })
        && safe(text)
}
fn active(task: &Task) -> bool {
    task.copying || matches!(task.state, State::Working | State::Asking { .. })
}
fn state(task: &Task) -> &'static str {
    if task.dismissed {
        return "archived";
    }
    match task.state {
        State::Working => "working",
        State::Asking { .. } => "asking",
        State::Done { .. } => "done",
        State::Limit { .. } => "limited",
        State::Stopped => "stopped",
        State::Failed { .. } => "failed",
    }
}
fn status(job: &Job, task: &Task) -> Value {
    let state = state(task);
    let outcome = match state {
        "failed" | "limited" => "failed",
        "stopped" => "cancelled",
        other => other,
    };
    json!({"id":job.handle,"state":state,"outcome":outcome,"queued":task.queued.len(),"saved":!task.temporary})
}
fn conflict(handle: &str, reason: &str) -> Value {
    json!({"id":handle,"outcome":"conflict","message":reason})
}

struct Prepared {
    value: Value,
    review: Option<(&'static str, String)>,
    command: Change,
}

enum Change {
    None,
    NotRun,
    Submit {
        access: TaskAccess,
        handle: String,
        digest: [u8; 32],
    },
    Wait(String, u64),
    Update(Job),
}

impl Prepared {
    fn reply(value: Value) -> Self {
        Self {
            value,
            review: None,
            command: Change::None,
        }
    }
    fn not_run(value: Value) -> Self {
        Self {
            value,
            review: None,
            command: Change::NotRun,
        }
    }
    fn digest(&self, call: &Call) -> [u8; 32] {
        if call.tool == "task_wait" {
            return Sha256::digest(json!([call.tool, call.arguments]).to_string()).into();
        }
        Sha256::digest(json!([self.value, self.review]).to_string()).into()
    }
}

impl Agents {
    pub fn task_access_choice(&self, save: bool) -> Result<TaskAccess, Error> {
        let (source, model) = self.connections().preferred.as_ref().ok_or(NO_MODEL)?;
        self.loop_road(source, Some(model)).ok_or(NO_MODEL)?;
        let model = self
            .routine_models()
            .into_iter()
            .find(|m| &m.source == source && &m.model == model)
            .ok_or(NO_MODEL)?;
        Ok(TaskAccess {
            model,
            save,
            effort: None,
        })
    }

    pub(in crate::agents) fn local_active(&self, id: &str) -> bool {
        self.local_remaining(id).is_some_and(|left| !left.is_zero())
    }

    pub(super) fn local_remaining(&self, id: &str) -> Option<Duration> {
        let grant = self.local_access.grants.get(id)?;
        if let super::AccessKey::Paired(peer) = &grant.key {
            return Some(peer.remaining());
        }
        if let Some(trigger) = &grant.trigger {
            return Some(trigger.remaining());
        }
        let mut idle = grant.last.elapsed();
        for job in &grant.jobs.items {
            let Some(task) = self.job_task(job) else {
                continue;
            };
            if active(task) {
                return Some(IDLE);
            }
            if let Some(since) = task.ended_at {
                idle = idle.min(since.elapsed());
            }
        }
        Some(IDLE.saturating_sub(idle))
    }

    pub(super) fn job_task(&self, job: &Job) -> Option<&Task> {
        self.task(&job.task).filter(|t| {
            t.started == job.started
                && t.labels.restricted
                && !t.private
                && !t.deleted
                && t.session.is_none()
        })
    }

    pub(super) fn end_local_jobs(&mut self, mut jobs: Jobs, cx: &mut Context<Self>) {
        for (_, wait) in jobs.waiting.drain() {
            self.deny_local(wait.call, DISABLED, cx);
        }
        for job in jobs.items {
            let Some(task) = self
                .task(&job.task)
                .filter(|t| t.started == job.started && t.labels.restricted)
            else {
                continue;
            };
            let temporary = task.temporary;
            self.stop_job(&job.task, cx);
            if temporary {
                self.tasks.dismissed.retain(|id| id != &job.task);
                self.drop_task(&job.task, cx);
            }
        }
    }

    fn stop_job(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(agent) {
            task.queued.clear();
        }
        self.stop_task(agent, cx);
    }

    pub(super) fn reset_peer_waits(&mut self, client: &str) {
        if let Some(grant) = self.local_access.grants.get_mut(client) {
            grant.jobs.waiting.clear();
        }
    }

    pub(in crate::agents) fn cancel_local_wait(&mut self, client: &str, connection: u64) {
        if let Some(grant) = self.local_access.grants.get_mut(client) {
            grant
                .jobs
                .waiting
                .retain(|_, wait| wait.call.connection != connection);
        }
    }

    fn wait_job(&mut self, call: Call, handle: String, seconds: u64, cx: &mut Context<Self>) {
        let Some(grant) = self.local_access.grants.get_mut(&call.agent) else {
            return;
        };
        let id = call.id;
        if grant.jobs.waiting.len() >= MAX_WAITERS || grant.jobs.waiting.contains_key(&id) {
            return self.deny_local(call, "Too many pending waits for this client.", cx);
        }
        let client = call.agent.clone();
        let event = client.clone();
        let observer = cx.observe(&cx.entity(), move |me, _, cx| {
            me.finish_job_wait(&event, id, false, cx);
        });
        let timeout = cx.spawn(async move |me, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            _ = me.update(cx, |me, cx| me.finish_job_wait(&client, id, true, cx));
        });
        grant.jobs.waiting.insert(
            id,
            Wait {
                call,
                handle,
                _observer: observer,
                _timeout: timeout,
            },
        );
    }

    fn finish_job_wait(&mut self, client: &str, id: u64, expired: bool, cx: &mut Context<Self>) {
        let Some(grant) = self.local_access.grants.get(client) else {
            return;
        };
        let Some(wait) = grant.jobs.waiting.get(&id) else {
            return;
        };
        let result = self.client_for(&wait.call).and_then(|g| {
            let job = g
                .jobs
                .items
                .iter()
                .find(|j| j.handle == wait.handle)
                .ok_or(CLOSE)?;
            let task = self.job_task(job).ok_or(CLOSE)?;
            if !self.task_in_profile(&job.task, self.browser.front_space()) {
                return Err(PROFILE);
            }
            if active(task) && !expired {
                return Ok(None);
            }
            let mut answer = status(job, task);
            if active(task) {
                answer["outcome"] = json!("timeout");
            }
            Ok(Some(answer))
        });
        if matches!(result, Ok(None)) {
            return;
        }
        let Some(wait) = self
            .local_access
            .grants
            .get_mut(client)
            .and_then(|g| g.jobs.waiting.remove(&id))
        else {
            return;
        };
        match result {
            Ok(Some(value)) => self.answer_local(wait.call, value.to_string(), cx),
            Err(why) => self.deny_local(wait.call, why, cx),
            Ok(None) => {}
        }
    }

    fn prepare_job(
        &self,
        call: &Call,
        req: Request<'_>,
        choice: Option<&TaskAccess>,
    ) -> Result<Prepared, Error> {
        let grant = self.client_for(call)?;
        let bound = grant.client.tasks.as_ref().ok_or(CLOSE)?;
        let access = if call.tool == "task_submit" {
            choice.unwrap_or(bound)
        } else {
            grant
                .jobs
                .items
                .iter()
                .find(|job| job.handle == req.id)
                .map(|job| &job.access)
                .unwrap_or(bound)
        };
        let space = self.browser.front_space();
        let name = call.tool.as_str();
        let items = &grant.jobs.items;
        let pending = self
            .in_flight
            .approvals
            .iter()
            .filter(|p| p.call.agent == call.agent && p.starts_local_task());
        let running = items.iter().any(|j| self.job_task(j).is_some_and(active))
            || pending.clone().next().is_some();
        if req.text.is_some_and(|text| !checked(text)) {
            return Err(PRIVATE);
        }
        let current = || {
            if self.task_access_choice(bound.save).as_ref() != Ok(bound)
                || (access != bound && !self.channel_model_current(grant, access))
            {
                return Err(CHANGED);
            }
            Ok(())
        };
        let available = |j: &Job| {
            self.job_task(j)
                .filter(|_| self.task_in_profile(&j.task, space))
        };
        let profile = self.local_profile_name(&grant.profile);
        let destination = format!(
            "{} · {profile} profile · {}",
            access.with_effort(),
            if access.save {
                concat!("Saved in ", env!("PRODUCT_TITLE"))
            } else {
                "Temporary"
            }
        );
        if name == "task_list" {
            let rows = items
                .iter()
                .filter_map(|j| available(j).map(|t| status(j, t)))
                .collect::<Vec<_>>();
            return Ok(Prepared::reply(json!({"tasks":rows})));
        }
        if name == "task_submit" {
            let text = req.text.ok_or(INVALID)?;
            let digest: [u8; 32] = Sha256::digest(text.as_bytes()).into();
            let id = handle(&call.agent, req.id);
            if let Some(job) = items.iter().find(|j| j.handle == id) {
                if job.digest != digest {
                    return Ok(Prepared::not_run(conflict(
                        &id,
                        "Use a new key for a new prompt.",
                    )));
                }
                let result = available(job).map_or_else(
                    || json!({"id":id,"outcome":"deleted","state":"deleted"}),
                    |t| status(job, t),
                );
                return Ok(Prepared::reply(result));
            }
            if let Some(pending) = pending
                .map(|p| &p.call)
                .find(|p| p.tool == name && p.arguments["key"] == req.id)
            {
                if pending.arguments["text"] != text {
                    return Ok(Prepared::not_run(conflict(
                        &id,
                        "Use a new key for a new prompt.",
                    )));
                }
                return Ok(Prepared::not_run(
                    json!({"id":id,"state":"review","outcome":"review"}),
                ));
            }
            if running {
                return Ok(Prepared::not_run(
                    json!({"outcome":"active","message":ACTIVE}),
                ));
            }
            if items.len() >= MAX_JOBS {
                return Err("This grant has reached its task limit. Revoke it and create another.");
            }
            current()?;
            return Ok(Prepared {
                value: json!({"id":id}),
                review: Some((
                    "Start task",
                    format!("Start a text-only task with {destination}.\n\n{text}"),
                )),
                command: Change::Submit {
                    access: access.clone(),
                    handle: id,
                    digest,
                },
            });
        }
        let job = items.iter().find(|j| j.handle == req.id).ok_or(CLOSE)?;
        let task = available(job).ok_or(CLOSE)?;
        let mut value = status(job, task);
        match name {
            "task_status" => return Ok(Prepared::reply(value)),
            "task_wait" if !active(task) => return Ok(Prepared::reply(value)),
            "task_wait" if req.seconds == 0 => {
                value["outcome"] = json!("timeout");
                return Ok(Prepared::reply(value));
            }
            "task_wait" => {
                return Ok(Prepared {
                    value,
                    review: None,
                    command: Change::Wait(req.id.into(), req.seconds),
                });
            }
            "task_read" => {
                let State::Done { result, .. } = &task.state else {
                    return Err("Only a completed task has an answer to share.");
                };
                if task.dismissed {
                    return Err("Restore this task before requesting its answer.");
                }
                if result.len() > 64 * 1024 || !checked(result) {
                    return Err(PRIVATE);
                }
                value["text"] = json!(result.as_ref());
                return Ok(Prepared {
                    value,
                    review: Some(("Share once", format!("Share this answer once?\n\n{result}"))),
                    command: Change::None,
                });
            }
            "task_stop" if !active(task) => return Ok(Prepared::reply(value)),
            "task_stop" => {
                return Ok(Prepared {
                    value,
                    review: None,
                    command: Change::Update(job.clone()),
                });
            }
            "task_archive" | "task_delete" | "task_resume" if active(task) => {
                value["outcome"] = json!("active");
                value["message"] = json!(ACTIVE);
                return Ok(Prepared::not_run(value));
            }
            _ => {}
        }
        let (confirm, action) = match name {
            "task_archive" if !task.dismissed => ("Archive task", "Archive"),
            "task_delete" if task.dismissed => (
                "Delete task",
                if task.temporary {
                    "Permanently delete the temporary conversation for"
                } else {
                    "Permanently delete the saved conversation and its task files for"
                },
            ),
            "task_resume" if task.dismissed && req.text.is_none() => ("Restore task", "Restore"),
            "task_resume"
                if !task.dismissed
                    && (req.text.is_some()
                        || matches!(task.state, State::Failed { .. } | State::Limit { .. })) =>
            {
                if running {
                    return Ok(Prepared::not_run(
                        json!({"outcome":"active","message":ACTIVE}),
                    ));
                }
                current()?;
                if req.text.is_some() {
                    ("Send reply", "Send a follow-up to")
                } else {
                    ("Retry task", "Continue the previous conversation for")
                }
            }
            "task_queue" | "task_steer" if task.mid_turn() && !task.dismissed => {
                current()?;
                if task.queued.len() >= 8 {
                    return Err("Wait for queued messages to finish first.");
                }
                if name == "task_queue" {
                    ("Queue reply", "Queue a reply to")
                } else {
                    ("Send now", "Steer")
                }
            }
            _ => {
                return Err(
                    "This operation isn’t available in the task’s current state. Check its status first.",
                );
            }
        };
        let mut detail = format!("{action} “{}” · {destination}.", task.title);
        if let Some(text) = req.text {
            detail.push_str("\n\n");
            detail.push_str(text);
        } else if name == "task_resume" && !task.dismissed {
            detail.push_str("\n\nLast message:\n");
            let previous = task
                .messages
                .iter()
                .rev()
                .find(|m| m.who == crate::agents::task::Who::User)
                .map_or(task.asked.as_ref(), |m| m.text.as_ref());
            if !checked(previous) {
                return Err(PRIVATE);
            }
            detail.push_str(previous);
        }
        value["version"] = json!([task.end_entry, task.messages.len(), task.orders, task.sent]);
        Ok(Prepared {
            value,
            review: Some((confirm, detail)),
            command: Change::Update(job.clone()),
        })
    }

    fn perform_job(
        &mut self,
        call: &Call,
        req: Request<'_>,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<Value, Error> {
        let job = match change {
            Change::Submit {
                access,
                handle,
                digest,
            } => {
                let route = self
                    .loop_road(&access.model.source, Some(&access.model.model))
                    .ok_or(NO_MODEL)?;
                let start = Start {
                    tier: Tier::Look,
                    effort: access.effort.clone(),
                    ..Start::default()
                };
                let space = self.browser.front_space();
                let id = self
                    .start_scoped(
                        route,
                        req.text.ok_or(INVALID)?,
                        None,
                        space,
                        start,
                        "",
                        Mode::Client { save: access.save },
                        cx,
                    )
                    .ok_or("Couldn’t start a task.")?;
                let started = self.task(&id).ok_or(CLOSE)?.started;
                let job = Job {
                    handle,
                    access,
                    digest,
                    task: id,
                    started,
                };
                self.local_access
                    .grants
                    .get_mut(&call.agent)
                    .ok_or(CLOSE)?
                    .jobs
                    .items
                    .push(job.clone());
                job
            }
            Change::Update(job) => {
                let t = self.job_task(&job).ok_or(CLOSE)?;
                let agent = &job.task;
                match call.tool.as_str() {
                    "task_stop" => self.stop_job(agent, cx),
                    "task_archive" => self.dismiss_task(agent, cx),
                    "task_delete" => {
                        self.erase_archive(self.browser.front_space(), agent, job.started, cx)?;
                        return Ok(json!({"id":job.handle,"state":"deleted","outcome":"deleted"}));
                    }
                    "task_resume" if t.dismissed => {
                        self.restore_task(Some(agent), cx).ok_or(CHANGED)?;
                    }
                    "task_resume" if req.text.is_none() => self.retry_task(agent, cx),
                    "task_resume" | "task_queue" | "task_steer" => {
                        let (queued, messages) = (t.queued.len(), t.messages.len());
                        self.send_from_composer(
                            agent,
                            req.text.ok_or(INVALID)?,
                            "",
                            Vec::new(),
                            call.tool == "task_steer",
                            cx,
                        )?;
                        let after = self.job_task(&job).ok_or(CLOSE)?;
                        if after.queued.len() == queued && after.messages.len() == messages {
                            return Err(CHANGED);
                        }
                    }
                    _ => return Err(INVALID),
                }
                job
            }
            _ => return Err(INVALID),
        };
        self.job_task(&job).map(|t| status(&job, t)).ok_or(CLOSE)
    }

    pub(super) fn local_job(&mut self, call: Call, approved: Option<Plan>, cx: &mut Context<Self>) {
        let Some(request) = jobs::parse(&call.tool, &call.arguments) else {
            return self.deny_local(call, INVALID, cx);
        };
        let prep = match self.prepare_job(&call, request.clone(), None) {
            Ok(prep) => prep,
            Err(error) => return self.deny_local(call, error, cx),
        };
        if let Some(plan) = approved {
            if plan.digest != prep.digest(&call) {
                return self.deny_local(call, CHANGED, cx);
            }
        } else if matches!(prep.command, Change::NotRun) {
            return self.answer_local(call, prep.value.to_string(), cx);
        } else if prep.review.is_some()
            || self
                .matched_rule(&call.tool)
                .is_some_and(|r| r.decision == Decision::Ask)
        {
            let digest = prep.digest(&call);
            let starts_task = matches!(prep.command, Change::Submit { .. })
                || (call.tool == "task_resume"
                    && matches!(prep.command, Change::Update(_))
                    && prep.value["state"] != "archived");
            let (confirm, detail) = prep.review.unwrap_or_else(|| {
                if call.tool == "task_wait" {
                    (
                        "Allow once",
                        format!(
                            "Share status only. Wait for up to {} seconds for the task to finish.",
                            request.seconds
                        ),
                    )
                } else {
                    ("Allow once", prep.value.to_string())
                }
            });
            let Some(grant) = self.local_access.grants.get(&call.agent) else {
                return self.deny_local(call, CLOSE, cx);
            };
            let source = grant.client.label();
            let plan = Plan {
                source,
                detail,
                confirm,
                starts_task,
                digest,
            };
            return self.enqueue_review(
                call,
                Resume::Local(plan),
                if grant.client.paired {
                    "Text-only task for this paired sender"
                } else {
                    "Text-only task for this client"
                }
                .into(),
                cx,
            );
        }
        let value = match prep.command {
            Change::None | Change::NotRun => prep.value,
            Change::Wait(id, seconds) => return self.wait_job(call, id, seconds, cx),
            change => match self.perform_job(&call, request, change, cx) {
                Ok(result) => {
                    if matches!(
                        call.tool.as_str(),
                        "task_submit" | "task_queue" | "task_steer" | "task_resume"
                    ) {
                        self.peer_sent(&call.agent);
                    }
                    result
                }
                Err(error) => return self.deny_local(call, error, cx),
            },
        };
        self.answer_local(call, value.to_string(), cx);
    }
}
