use super::{Agents, Context, Mode, Start, SystemTime, Tier};
use crate::agents::{local_access, snapshots};

pub(crate) const CHANGED: &str = "The original task changed. Open Side chat again.";
const UNAVAILABLE: &str = "That model is unavailable. Your draft is still here.";
const MAX_QUESTION: usize = 16 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Topic {
    agent: String,
    started: SystemTime,
    profile: String,
}

pub(crate) struct Discussion {
    agent: String,
    started: SystemTime,
    road: super::Road,
}

impl Agents {
    pub(crate) fn side_topic(&self, space: u64, agent: &str) -> Option<Topic> {
        if !self.threads() || !self.task_access(agent, space) {
            return None;
        }
        let profile = self.library_profile(space).ok()?;
        let task = self.task(agent)?;
        (!task.temporary && !self.threads_exclude(&profile)).then(|| Topic {
            agent: agent.into(),
            started: task.started,
            profile,
        })
    }

    pub(crate) fn side_question(&self, space: u64, topic: &Topic) -> Result<String, &'static str> {
        if self.side_topic(space, &topic.agent).as_ref() != Some(topic) {
            return Err(CHANGED);
        }
        let question = &self.task(&topic.agent).ok_or(CHANGED)?.asked;
        if question.len() > MAX_QUESTION {
            return Err("The original question is over 16 KB. Type a shorter question here.");
        }
        let text = snapshots::redact(question);
        let text = text.trim();
        if text.len() > MAX_QUESTION
            || text
                .replace("[line hidden]", "")
                .replace("[hidden]", "")
                .trim()
                .is_empty()
            || !local_access::safe(text)
        {
            return Err(
                "There’s no question that can be shared safely. You can still ask your own.",
            );
        }
        Ok(text.into())
    }

    pub(crate) fn start_discussion(
        &mut self,
        space: u64,
        topic: &Topic,
        model: (&str, &str),
        prompt: &str,
        question: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Discussion, &'static str> {
        if self.side_topic(space, &topic.agent).as_ref() != Some(topic) {
            return Err(CHANGED);
        }
        if prompt.trim().is_empty() {
            return Err("Enter a question first.");
        }
        if model.0.is_empty() || model.1.is_empty() {
            return Err(UNAVAILABLE);
        }
        let road = self.loop_road(model.0, Some(model.1)).ok_or(UNAVAILABLE)?;
        let reference = if let Some(text) = question {
            if self.side_question(space, topic)? != text {
                return Err("The question changed. Remove it and review it again.");
            }
            serde_json::json!([{"document":"Original question","text":text}]).to_string()
        } else {
            String::new()
        };
        let agent = self
            .start_scoped(
                road.clone(),
                prompt,
                None,
                space,
                Start::from(Tier::Look),
                &reference,
                Mode::Discussion,
                cx,
            )
            .ok_or("Couldn’t start a side chat. Your draft is still here.")?;
        let started = self.task(&agent).ok_or(CHANGED)?.started;
        self.note(&agent, 0, "side_chat", "", "");
        if question.is_some() {
            self.note(&topic.agent, 0, "side_question", "", "");
        }
        cx.notify();
        Ok(Discussion {
            agent,
            started,
            road,
        })
    }

    pub(crate) fn discussion<'a>(&self, space: u64, chat: &'a Discussion) -> Option<&'a str> {
        let task = self.task(&chat.agent)?;
        (self.task_in_profile(&chat.agent, space)
            && task.started == chat.started
            && task.road.as_ref() == Some(&chat.road)
            && task.labels.restricted
            && !task.worker_run()
            && task.session.is_none()
            && !task.deleted
            && !task.dismissed
            && !task.temporary)
            .then_some(chat.agent.as_str())
    }

    pub(crate) fn discuss(
        &mut self,
        space: u64,
        topic: &Topic,
        chat: &Discussion,
        prompt: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.side_topic(space, &topic.agent).as_ref() != Some(topic) {
            return Err(CHANGED);
        }
        let id = self
            .discussion(space, chat)
            .ok_or("This side chat is no longer available.")?;
        if self
            .task(id)
            .is_some_and(|task| task.mid_turn() || task.copying)
        {
            return Err("Wait for this reply or stop it first.");
        }
        if prompt.trim().is_empty() {
            return Err("Enter a question first.");
        }
        self.send_from_composer(id, prompt.trim(), "", Vec::new(), false, cx)
    }
}
