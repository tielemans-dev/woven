use super::super::Grant;
use super::{
    Agents, CHANGED, CLOSE, Call, Change, Context, Decision, Error, HashMap, INVALID, Model,
    PRIVATE, Plan, Prepared, Resume, TaskAccess, Value, checked, jobs, json, safe, status,
};
use sha2::{Digest, Sha256};
use woven_agents::peer::message::{Action, Follow, Kind, Message, TOOL};

const FULL: &str = "This pairing has reached its delivery limit. Pair again for new messages.";
const UNKNOWN: &str = "Choose a session in this conversation first.";
const CHOICE: &str = "That choice isn’t available. Check /model or /effort in this thread.";
const UNSUPPORTED: &str =
    "Check the message or use /status, /sessions, /usage, /model, /effort, /new or /stop.";
const MAX_ROUTES: usize = 64;
const MAX_DELIVERIES: usize = 256;

pub(in crate::agents::local_access) struct Channel {
    models: Vec<Model>,
    pub(in crate::agents::local_access) mentions: bool,
    threads: HashMap<String, Conversation>,
    seen: HashMap<String, Receipt>,
}

#[derive(Clone, Default)]
struct Conversation {
    revision: usize,
    model_index: usize,
    effort: Option<String>,
    sessions: Vec<String>,
    current: Option<String>,
}

struct Receipt {
    tool: String,
    digest: String,
    pending: Option<u64>,
    value: Value,
}

impl Channel {
    pub(in crate::agents::local_access) fn new(models: Vec<Model>, mentions: bool) -> Self {
        Self {
            models,
            mentions,
            threads: HashMap::new(),
            seen: HashMap::new(),
        }
    }
    pub(in crate::agents::local_access) fn names(&self) -> Vec<&str> {
        self.models.iter().map(|m| m.model.as_str()).collect()
    }
}
struct Proposal {
    state: Conversation,
    intent: Option<Call>,
    prepared: Prepared,
    remember: bool,
}

fn request(call: &Call, tool: &str, args: Value) -> Call {
    Call {
        agent: call.agent.clone(),
        id: call.id,
        connection: call.connection,
        at: call.at,
        tool: tool.to_owned(),
        arguments: args,
        reply: call.reply.clone(),
    }
}

fn public_option(name: &str) -> bool {
    name.len() <= 128 && !name.chars().any(char::is_whitespace) && checked(name)
}

impl TaskAccess {
    pub(in crate::agents::local_access) fn shareable_model(&self) -> bool {
        public_option(&self.model.model)
    }
    pub(in crate::agents::local_access) fn model(&self) -> &Model {
        &self.model
    }
}
impl Agents {
    pub(in crate::agents::local_access) fn message_models(
        &self,
        access: &TaskAccess,
    ) -> Vec<Model> {
        let mut models = vec![access.model.clone()];
        for model in self.routine_models() {
            if model.source == access.model.source
                && model.origin == access.model.origin
                && public_option(&model.model)
                && self.loop_model(&model.source, &model.model).is_some()
                && !models.iter().any(|m| m.model == model.model)
            {
                models.push(model);
                if models.len() == 8 {
                    break;
                }
            }
        }
        models
    }
    pub(super) fn channel_model_current(&self, grant: &Grant, access: &TaskAccess) -> bool {
        !access.save
            && grant
                .peer()
                .is_some_and(|s| s.messages.models.contains(&access.model))
            && self.routine_models().contains(&access.model)
            && self
                .loop_model(&access.model.source, &access.model.model)
                .is_some_and(|m| {
                    access
                        .effort
                        .as_ref()
                        .is_none_or(|level| m.caps.efforts.contains(level))
                })
    }
    fn channel(&mut self, agent: &str) -> Option<&mut Channel> {
        self.local_access
            .grants
            .get_mut(agent)?
            .peer_mut()
            .map(|p| &mut p.messages)
    }
    pub(in crate::agents::local_access) fn message_denied(&mut self, call: &Call) {
        if call.tool != TOOL {
            return;
        }
        if let Some(msg) = Message::parse(&call.arguments)
            && let Some(entry) = self
                .channel(&call.agent)
                .and_then(|c| c.seen.get_mut(&msg.delivery()))
            && entry.pending == Some(call.id)
            && entry.digest == msg.digest()
        {
            entry.pending = None;
            entry.value = json!({"outcome":"refused"});
        }
    }

    fn prepare_message(
        &self,
        grant: &Grant,
        call: &Call,
        message: &Message,
        action: Action<'_>,
    ) -> Result<Proposal, Error> {
        let channel = &grant.peer().ok_or(CLOSE)?.messages;
        let key = message.route();
        let mut state = channel.threads.get(&key).cloned().unwrap_or_default();
        let selected = channel.models.get(state.model_index).ok_or(CHOICE)?;
        let access = TaskAccess {
            model: selected.clone(),
            save: false,
            effort: state.effort.clone(),
        };
        let space = self.browser.front_space();
        let find = |id: &str| {
            grant
                .jobs
                .items
                .iter()
                .find(|job| job.handle == id)
                .and_then(|j| {
                    self.job_task(j)
                        .filter(|_| self.task_in_profile(&j.task, space))
                        .map(|t| (j, t))
                })
        };
        let current = state.current.as_deref().and_then(find);
        let mut intent = None;
        let mut remember = false;
        let value = match action {
            Action::Ignore => return Err(INVALID),
            Action::Status => current.map_or_else(|| json!({"state":"new"}), |(j, t)| status(j, t)),
            Action::Sessions(pick) => {
                if let Some(i) = pick {
                    let handle = state.sessions.get(i).ok_or(UNKNOWN)?;
                    let (job, _) = find(handle).ok_or(UNKNOWN)?;
                    state.current = Some(handle.clone());
                    state.model_index = channel
                        .models
                        .iter()
                        .position(|m| m == &job.access.model)
                        .ok_or(CHOICE)?;
                    state.effort = job.access.effort.clone();
                    remember = true;
                }
                let sessions = state
                    .sessions
                    .iter()
                    .enumerate()
                    .filter_map(|(i, id)| {
                        let (j, t) = find(id)?;
                        let mut row = status(j, t);
                        row["number"] = json!(i + 1);
                        row["selected"] = json!(state.current.as_ref() == Some(id));
                        Some(row)
                    })
                    .collect::<Vec<_>>();
                json!({"sessions":sessions})
            }
            Action::Usage => {
                let usage = current
                    .and_then(|(_, t)| t.client_usage.as_ref())
                    .map(|u| *u.lock().unwrap())
                    .unwrap_or_default();
                json!({"calls":usage.calls,"pending":usage.pending,"input_tokens":usage.input,"output_tokens":usage.output,
                    "missing_usage":usage.unknown.saturating_sub(usage.pending)})
            }
            Action::New => {
                state.current = None;
                remember = true;
                json!({"state":"new"})
            }
            Action::Model(model) => {
                if let Some(id) = model {
                    let index = channel
                        .models
                        .iter()
                        .position(|m| m.model == id)
                        .or_else(|| id.parse::<usize>().ok()?.checked_sub(1))
                        .ok_or(CHOICE)?;
                    let next = channel.models.get(index).ok_or(CHOICE)?;
                    if !self.channel_model_current(
                        grant,
                        &TaskAccess {
                            model: next.clone(),
                            effort: None,
                            save: false,
                        },
                    ) {
                        return Err(CHOICE);
                    }
                    if index != state.model_index {
                        state.model_index = index;
                        state.current = None;
                        state.effort = None;
                        remember = true;
                    }
                }
                let options = channel.names();
                json!({"models":options,"model":options[state.model_index],"next_is_new":state.current.is_none()})
            }
            Action::Effort(level) => {
                let model = self
                    .loop_model(&selected.source, &selected.model)
                    .ok_or(CHANGED)?;
                let available = model
                    .caps
                    .efforts
                    .iter()
                    .filter(|s| public_option(s))
                    .collect::<Vec<_>>();
                let default = model.caps.effort.as_ref().filter(|s| public_option(s));
                if let Some(level) = level {
                    let next = if level == "default" {
                        None
                    } else {
                        Some(
                            available
                                .iter()
                                .copied()
                                .find(|s| s.as_str() == level)
                                .cloned()
                                .ok_or(CHOICE)?,
                        )
                    };
                    if state.effort != next {
                        state.effort = next;
                        state.current = None;
                        remember = true;
                    }
                }
                json!({"levels":available,"effort":state.effort.as_ref().or(default),"next_is_new":state.current.is_none()})
            }
            Action::Stop => {
                if let Some((j, _)) = current {
                    intent = Some(request(call, "task_stop", json!({"id":j.handle})));
                }
                json!({"state":"new"})
            }
            Action::Send(text) => {
                if !checked(&text) {
                    return Err(PRIVATE);
                }
                let next = if let Some((j, t)) = current {
                    let name = if t.mid_turn() {
                        match message.follow_up {
                            Follow::Queue => "task_queue",
                            Follow::Steer => "task_steer",
                        }
                    } else {
                        "task_resume"
                    };
                    request(call, name, json!({"id":j.handle,"text":text}))
                } else {
                    let delivery = format!(
                        "{:x}",
                        Sha256::digest(format!("channel-1/{}/{}", call.agent, message.delivery()))
                    );
                    request(call, "task_submit", json!({"key":delivery,"text":text}))
                };
                intent = Some(next);
                remember = true;
                Value::Null
            }
        };
        if remember && !channel.threads.contains_key(&key) && channel.threads.len() >= MAX_ROUTES {
            return Err(FULL);
        }
        let prepared = if let Some(task) = &intent {
            let args = jobs::parse(&task.tool, &task.arguments).ok_or(INVALID)?;
            self.prepare_job(task, args, Some(&access))?
        } else {
            Prepared::reply(value)
        };
        Ok(Proposal {
            state,
            intent,
            prepared,
            remember,
        })
    }

    pub(in crate::agents::local_access) fn local_message(
        &mut self,
        call: Call,
        approved: Option<Plan>,
        cx: &mut Context<Self>,
    ) {
        let grant = match self.client_for(&call) {
            Ok(g) => g,
            Err(error) => return self.deny_local(call, error, cx),
        };
        let Some(message) = Message::parse(&call.arguments) else {
            return self.deny_local(call, INVALID, cx);
        };
        if grant.client.name != message.sender {
            return self.deny_local(call, CLOSE, cx);
        }
        let Some(channel) = grant.peer().map(|p| &p.messages) else {
            return self.deny_local(call, CLOSE, cx);
        };
        if !safe(&message.bot) || !safe(&message.thread) {
            return self.deny_local(call, INVALID, cx);
        }
        let route = message.route();
        let delivery = message.delivery();
        let hash = message.digest();
        if let Some(prior) = channel.seen.get(&delivery) {
            if prior.digest != hash {
                return self.answer_local(call, json!({"outcome":"conflict"}).to_string(), cx);
            }
            if let Err(why) = self.client_for_tool(&call.agent, &prior.tool) {
                return self.deny_local(call, why, cx);
            }
            if approved.is_none() || prior.pending != Some(call.id) {
                let mut value = if prior.pending.is_none()
                    && [TOOL, prior.tool.as_str()].iter().any(|name| {
                        self.matched_rule(name)
                            .is_some_and(|r| r.decision == Decision::Ask)
                    }) {
                    json!({"outcome": if prior.value["outcome"] == "refused" {"refused"} else {"duplicate"}})
                } else {
                    prior.value.clone()
                };
                value["duplicate"] = json!(true);
                return self.answer_local(call, value.to_string(), cx);
            }
        } else if approved.is_some() {
            return self.deny_local(call, CHANGED, cx);
        }
        let joined = channel
            .threads
            .get(&route)
            .is_some_and(|s| !s.sessions.is_empty());
        let Some(action) = message.action(joined, channel.mentions) else {
            return self.deny_local(call, UNSUPPORTED, cx);
        };
        if matches!(action, Action::Ignore) {
            let value = json!({"outcome":"ignored"});
            if message.kind == Kind::Group
                && !channel.mentions
                && !joined
                && message.author == woven_agents::peer::message::Author::Human
            {
                if channel.seen.len() >= MAX_DELIVERIES {
                    return self.deny_local(call, FULL, cx);
                }
                if let Some(channel) = self.channel(&call.agent) {
                    channel.seen.insert(
                        delivery,
                        Receipt {
                            tool: TOOL.to_owned(),
                            digest: hash,
                            pending: None,
                            value: value.clone(),
                        },
                    );
                }
            }
            return self.answer_local(call, value.to_string(), cx);
        }
        if approved.is_none() && channel.seen.len() >= MAX_DELIVERIES {
            return self.deny_local(call, FULL, cx);
        }
        let policy = match action {
            Action::Status | Action::Usage => "task_status",
            Action::Sessions(_) => "task_list",
            Action::Stop => "task_stop",
            _ => TOOL,
        };
        if policy != TOOL
            && let Err(why) = self.client_for_tool(&call.agent, policy)
        {
            return self.deny_local(call, why, cx);
        }
        let Proposal {
            mut state,
            intent,
            prepared,
            remember,
        } = match self.prepare_message(grant, &call, &message, action) {
            Ok(p) => p,
            Err(why) => return self.deny_local(call, why, cx),
        };
        let task = intent.as_ref().unwrap_or(&call);
        let policy = intent.as_ref().map_or(policy, |task| task.tool.as_str());
        let stamp = Sha256::digest(
            json!([
                hash,
                task.tool,
                prepared.digest(task),
                state.revision,
                state.current,
                state.model_index,
                state.effort
            ])
            .to_string(),
        )
        .into();
        if let Some(plan) = approved {
            if plan.digest != stamp {
                return self.deny_local(call, CHANGED, cx);
            }
        } else if matches!(prepared.command, Change::NotRun) {
            return self.answer_local(call, prepared.value.to_string(), cx);
        } else if prepared.review.is_some()
            || [TOOL, policy].iter().any(|name| {
                self.matched_rule(name)
                    .is_some_and(|r| r.decision == Decision::Ask)
            })
        {
            let source = grant.client.label();
            let starts_task =
                matches!(prepared.command, Change::Submit { .. }) || task.tool == "task_resume";
            let (confirm, body) = prepared
                .review
                .unwrap_or_else(|| ("Allow once", prepared.value.to_string()));
            let place = if message.kind == Kind::Group {
                "Group"
            } else {
                "Direct message"
            };
            let detail = format!("{place} · @{} · {}\n\n{body}", message.bot, message.thread);
            let plan = Plan {
                source,
                detail,
                confirm,
                starts_task,
                digest: stamp,
            };
            let receipt = Receipt {
                tool: policy.to_owned(),
                digest: hash,
                pending: Some(call.id),
                value: json!({"outcome":"review","id":prepared.value.get("id")}),
            };
            let Some(channel) = self.channel(&call.agent) else {
                return self.deny_local(call, CLOSE, cx);
            };
            channel.seen.insert(delivery, receipt);
            return self.enqueue_review(
                call,
                Resume::Local(plan),
                "Message from a paired sender".into(),
                cx,
            );
        }
        let value = match prepared.command {
            Change::None | Change::NotRun => prepared.value,
            Change::Wait(..) => return self.deny_local(call, INVALID, cx),
            command => {
                let Some(req) = jobs::parse(&task.tool, &task.arguments) else {
                    return self.deny_local(call, INVALID, cx);
                };
                let value = match self.perform_job(task, req, command, cx) {
                    Ok(result) => result,
                    Err(error) => return self.deny_local(call, error, cx),
                };
                if task.tool == "task_submit"
                    && let Some(handle) = value["id"].as_str()
                {
                    state.sessions.insert(0, handle.to_owned());
                    state.current = Some(handle.to_owned());
                }
                if task.tool != "task_stop" {
                    self.peer_sent(&call.agent);
                }
                value
            }
        };
        if let Some(channel) = self.channel(&call.agent) {
            if remember {
                state.revision += 1;
                channel.threads.insert(route, state);
            }
            channel.seen.insert(
                delivery,
                Receipt {
                    tool: policy.to_owned(),
                    digest: hash,
                    pending: None,
                    value: value.clone(),
                },
            );
        }
        self.answer_local(call, value.to_string(), cx);
    }
}
