use futures::StreamExt;
use gpui::Context;

use super::super::kept::{self, cards};
use super::super::model::{Item, Listed};
use super::super::turns::run::{self, Account, Looped, Start};
use super::super::{Agents, Event, tools};
use super::{Failure, State, runner};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Compact {
    agent: String,
    space: u64,
    run: u32,
    end: u64,
    pub(crate) model: String,
}

impl Agents {
    pub(crate) fn compact_target(
        &self,
        agent: &str,
        space: u64,
        cx: &gpui::App,
    ) -> Result<Compact, &'static str> {
        let task = self.task(agent).ok_or("The task is no longer available.")?;
        if !self.threads()
            || !self.task_in_profile(agent, space)
            || !self
                .allowed_profiles(super::super::profiles::THREADS)
                .iter()
                .any(|p| p.folder == self.browser.space_profile(space))
            || task.labels.restricted
            || task.deleted
            || task.dismissed
            || task.temporary
            || task.session.is_some()
            || !self.thread_keeps(agent, cx)
        {
            return Err("Only regular, saved tasks can be summarized.");
        }
        if !matches!(task.state, State::Done { .. })
            || self.reviewing_tool(task)
            || task.copying
            || !task.queued.is_empty()
            || self.task_question(task).is_some()
        {
            return Err("Wait for the task and any approvals to finish first.");
        }
        let Some(super::Road::Loop { account, model }) = &task.road else {
            return Err("This client manages its own conversation context.");
        };
        let Some(runner::Running::Loop(process)) = &task.process else {
            return Err("Send a message to resume this task before summarizing.");
        };
        let model = self
            .loop_accounts()
            .iter()
            .find(|a| a.id == *account)
            .and_then(|a| a.model(model).map(|m| format!("{} · {}", a.maker, m.name)))
            .ok_or("Reconnect the original model first.")?;
        Ok(Compact {
            agent: agent.to_owned(),
            space,
            run: process.run(),
            end: task.end_entry,
            model,
        })
    }

    pub(crate) fn compact_task(
        &self,
        target: &Compact,
        focus: &str,
        cx: &gpui::App,
    ) -> Result<futures::channel::oneshot::Receiver<Result<(), &'static str>>, &'static str> {
        if &self.compact_target(&target.agent, target.space, cx)? != target {
            return Err("The task or its model changed. Review it again.");
        }
        super::super::check_shared_text(focus)?;
        let Some(runner::Running::Loop(process)) =
            self.task(&target.agent).and_then(|t| t.process.as_ref())
        else {
            return Err("The task has stopped.");
        };
        Ok(process.compact(focus.to_owned()))
    }
}

impl Agents {
    pub fn loop_accounts(&self) -> &[Account] {
        match self.threads() {
            true => &self.tasks.accounts,
            false => &[],
        }
    }

    pub fn loop_road(&self, account: &str, model: Option<&str>) -> Option<super::Road> {
        let account = self
            .loop_accounts()
            .iter()
            .find(|each| each.id == account)?;
        let model = match model.filter(|id| !id.is_empty()) {
            Some(id) => account.model(id)?,
            None => account.models.first()?,
        };
        Some(super::Road::Loop {
            account: account.id.clone(),
            model: model.id.clone(),
        })
    }

    pub(super) fn loop_account(&self, id: &str) -> Option<&Account> {
        if id.starts_with("worker-") {
            return self
                .local_access
                .worker_account
                .as_ref()
                .filter(|account| account.id == id);
        }
        self.tasks.accounts.iter().find(|each| each.id == id)
    }

    pub(in crate::agents) fn loop_model(&self, account: &str, model: &str) -> Option<&Listed> {
        self.loop_account(account)?.model(model)
    }

    pub(super) fn accepts_speed(
        &self,
        id: &str,
        model: &str,
        speed: Option<&super::ServiceTier>,
    ) -> bool {
        self.loop_account(id).is_some_and(|account| {
            matches!(
                account.endpoint.key.as_ref(),
                Some(woven_agents::model::http::Key::Codex(_))
            ) && account
                .model(model)
                .is_some_and(|listed| speed.is_none_or(|value| value.applies_to(listed)))
        })
    }

    pub(super) fn launch_loop(
        &mut self,
        agent: &str,
        account: &str,
        model: &str,
        first: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(task) = self.task(agent) else {
            return false;
        };
        let card = (self.tasks.kept.of(agent))
            .filter(|_| task.transcript.is_none())
            .map(|record| record.card.clone());
        if let (Some(card), Some(root)) = (card, self.cards_root()) {
            let (answer, read) = futures::channel::oneshot::channel();
            let interrupted = task.from_before()
                && !task.private
                && !task.temporary
                && !task.labels.restricted
                && self.tasks.picked_up.get(agent) == Some(&State::Stopped);
            let job = if interrupted {
                cards::Job::ReadStopped(root, card, answer)
            } else {
                cards::Job::ReadTranscript(root, card, answer)
            };
            self.tasks.card_jobs.ask(job, cx.background_executor());
            if let Some(task) = self.task_mut(agent) {
                task.copying = true;
            }
            let (agent, account, model, first) = (
                agent.to_string(),
                account.to_string(),
                model.to_string(),
                first.to_string(),
            );
            cx.spawn(async move |agents, cx| {
                let items = read.await.ok().flatten();
                _ = agents.update(cx, |agents, cx| {
                    let Some(task) = agents.task_mut(&agent) else {
                        return;
                    };
                    task.copying = false;
                    task.transcript = Some(items.unwrap_or_default());
                    if task.state != State::Working || task.process.is_some() {
                        return;
                    }
                    let first = match task.told.take() {
                        Some(told) => format!("{first}\n\n{told}"),
                        None => first,
                    };
                    agents.launch_loop(&agent, &account, &model, &first, cx);
                });
            })
            .detach();
            return true;
        }
        let road = super::Road::Loop {
            account: account.into(),
            model: model.into(),
        };
        let other_road = (self.tasks.kept.of(agent)).map(|record| record.road != road);
        let keeps = self.kept_root().is_some()
            && self.task(agent).is_some_and(|t| !t.private && !t.temporary);
        if keeps && other_road != Some(false) {
            self.kept_started(agent, road, &kept::Keep::New(kept::Id::new()), cx);
        }
        let Some(task) = self.task(agent) else {
            return false;
        };
        let your_tabs = self.your_tabs();
        let instructions = if task.labels.restricted {
            super::TEXT_ONLY.to_owned()
        } else {
            format!(
                "{}\n\n{}",
                tools::INSTRUCTIONS,
                tools::task_instructions(task.tier, your_tabs)
            )
        };
        let effort = task.effort.clone();
        let history = task.transcript.clone().unwrap_or_default();
        let kept = (history, true);
        match self.start_looped(
            agent,
            (account, model),
            instructions,
            effort,
            kept,
            first,
            cx,
        ) {
            Ok(looped) => {
                if let Some(task) = self.task_mut(agent) {
                    task.process = Some(runner::Running::Loop(looped));
                }
                true
            }
            Err(why) => {
                self.fail(agent, Failure::Other(why), cx);
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_looped(
        &mut self,
        agent: &str,
        (account, model): (&str, &str),
        instructions: String,
        effort: Option<String>,
        (history, keeps): (Vec<Item>, bool),
        first: &str,
        cx: &mut Context<Self>,
    ) -> Result<Looped, String> {
        let events = self.task_events(cx);
        let couldnt = format!("{model} couldn't start.");
        let Some(account) = self.loop_account(account) else {
            return Err(couldnt);
        };
        let Some(listed) = account.model(model).cloned() else {
            return Err(couldnt);
        };
        let endpoint = match self.task_speed(agent) {
            None => account.endpoint.clone(),
            Some(speed) => speed.endpoint(&listed, &account.endpoint).ok_or_else(|| {
                "This Codex speed changed. Choose a speed again in Ask.".to_owned()
            })?,
        };
        let meter = self.meter(
            &account.id,
            &account.maker,
            model,
            Some(agent),
            "",
            false,
            events.clone(),
        );
        let mut available = if self.task(agent).is_some_and(|task| task.labels.restricted) {
            Vec::new()
        } else {
            run::tools(&tools::listed(agent, self.shown()))
        };
        if let Some(tool) = available.iter_mut().find(|tool| tool.name == "hand_off") {
            tool.description = "Give the user control of this tab for sign-in, a passkey, verification, payment confirmation or another private step. Never request a secret in chat. Wait for the user to explicitly return the tab. After a successful return, take a fresh snapshot. If refused or timed out, the tab stays with the user.".into();
        }
        let start = Start {
            meter,
            agent: agent.into(),
            maker: account.maker.clone(),
            wire: account.wire,
            endpoint,
            effort: (effort.filter(|level| listed.caps.efforts.contains(level)))
                .or_else(|| listed.caps.effort.clone()),
            model: listed,
            instructions,
            tools: available,
            history,
            keeps,
        };
        let pictures = self
            .task_mut(agent)
            .map(|task| std::mem::take(&mut task.pictures))
            .unwrap_or_default();
        let calls = self.loop_calls(cx);
        Looped::start(start, first, pictures, events, calls).map_err(|error| {
            log!("browser: {agent} couldn't start in the loop: {error}");
            couldnt
        })
    }

    pub(super) fn kept_transcript(
        &mut self,
        agent: &str,
        items: Vec<Item>,
        cx: &mut Context<Self>,
    ) {
        let card = (self.tasks.kept.of(agent)).map(|record| record.card.clone());
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        task.transcript = Some(items.clone());
        if let (Some(card), Some(root)) = (card, self.cards_root()) {
            let job = cards::Job::Transcript(root, card, items);
            self.tasks.card_jobs.ask(job, cx.background_executor());
        }
    }

    pub(in crate::agents) fn thread_keeps(&self, agent: &str, cx: &gpui::App) -> bool {
        let thread = super::super::strand_parent(agent).unwrap_or(agent);
        let Some(task) = self.task(thread).or_else(|| self.task(agent)) else {
            return true;
        };
        (self.pages(task, cx).into_iter()).all(|tab| self.keeps_picture(tab, cx))
    }

    fn loop_calls(
        &mut self,
        cx: &mut Context<Self>,
    ) -> futures::channel::mpsc::UnboundedSender<Event> {
        if let Some((calls, _)) = &self.tasks.calls {
            return calls.clone();
        }
        let (calls, mut handed) = futures::channel::mpsc::unbounded();
        let reading = cx.spawn(async move |agents, cx| {
            while let Some(event) = handed.next().await {
                if (agents.update(cx, |agents, cx| agents.handle(event, cx))).is_err() {
                    return;
                }
            }
        });
        self.tasks.calls = Some((calls.clone(), reading));
        calls
    }
}
