use super::*;
use gpui::{Subscription, Task};
use std::time::SystemTime;

pub(in crate::agents::library) struct Running {
    owner: String,
    routine: String,
    run: String,
    started: SystemTime,
    grant: Option<String>,
    worker: bool,
    until: i64,
    _observer: Subscription,
    _timeout: Task<()>,
}

impl Agents {
    pub(super) fn unattended(&self, owner: &str, id: &str) -> Result<u64, Error> {
        let preferred = self.browser.profile_space(owner);
        let space = if self.library_profile(preferred).as_deref() == Ok(owner) {
            preferred
        } else {
            self.browser
                .user_spaces(owner)
                .into_iter()
                .find(|space| self.library_profile(*space).as_deref() == Ok(owner))
                .ok_or(CHANGED)?
        };
        let book = self.library.data()?.profiles.get(owner).ok_or(CHANGED)?;
        let (entry, project) = book.routine(id)?;
        let schedule = book.schedules.get(id).ok_or(CHANGED)?;
        if schedule.attention
            || !schedule.limits.valid()
            || schedule.version != entry.current.number
            || schedule.project != project.map(|p| p.current.number)
        {
            return Err(CHANGED);
        }
        if !self.available(owner, &schedule.model) {
            return Err(MISSING);
        }
        if self.rules().1 {
            return Err("Review the tool rules before running a routine.");
        }
        Ok(space)
    }

    pub(super) fn busy_routine(&self, space: u64, owner: &str, id: &str) -> bool {
        self.library
            .running
            .values()
            .any(|r| r.owner == owner && r.routine == id)
            || self.routine_runs(space, id).iter().any(|r| r.can_stop)
    }

    pub(super) fn run_claimed(
        &mut self,
        space: u64,
        owner: &str,
        id: &str,
        run: &Run,
        worker: Option<workers::Launch<'_>>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let book = self.library.data()?.profiles.get(owner).ok_or(CHANGED)?;
        let (entry, project) = book.routine(id)?;
        let schedule = book.schedules.get(id).ok_or(CHANGED)?;
        let model = &schedule.model;
        let duration = Duration::from_secs(u64::from(schedule.limits.minutes) * 60);
        let on_worker = worker.is_some();
        let grant = worker
            .as_ref()
            .map(|c| c.device.id.clone())
            .or_else(|| schedule.trigger.as_ref().map(|t| t.id.clone()));
        let until = run.time.saturating_add(duration.as_secs() as i64);

        let name = entry.current.name.chars().take(80).collect::<String>();
        let prompt = entry.current.body.clone();
        let project_id = entry.current.project.clone();
        let origin = entry.pick();
        let project_pick = project.map(|p| p.pick());
        let context = if worker.is_some() {
            workers::reference(entry, project)
        } else {
            run_context(entry, project)
        };
        let (route, model_id, previous) = if let Some(launch) = worker {
            let road = crate::agents::task::Road::Loop {
                account: launch.account.id.clone(),
                model: launch.device.status.model.clone(),
            };
            self.local_access.worker_account = Some(launch.account);
            (road, launch.device.status.model.clone(), launch.previous)
        } else {
            (
                self.loop_road(&model.source, Some(&model.model))
                    .ok_or(MISSING)?,
                model.model.clone(),
                None,
            )
        };
        let start = Start {
            tier: Tier::Look,
            model: Some(model_id),
            ..Default::default()
        };
        let task = self.start_scoped(
            route,
            &prompt,
            None,
            space,
            start,
            &context,
            crate::agents::task::Mode::Routine,
            cx,
        );
        if on_worker {
            self.local_access.worker_account = None;
            if task.is_none() {
                self.library.apply(|data| {
                    let book = data.profiles.get_mut(owner).ok_or(CHANGED)?;
                    if book.schedules.get(id).and_then(|s| s.runs.first()) != Some(run) {
                        return Err(CHANGED);
                    }
                    match previous {
                        Some(s) => book.schedules.insert(id.to_owned(), s),
                        None => book.schedules.remove(id),
                    };
                    Ok(())
                })?;
            }
        }
        let task = task.ok_or("Couldn’t start a text-only task.")?;
        let started = self.task(&task).ok_or(CHANGED)?.started;
        self.record_material(&task, &origin, cx);
        if let Some(item) = &project_pick {
            self.record_material(&task, item, cx);
        }
        _ = self.organize(space, &task, Organization::Move(project_id), cx);
        _ = self.organize(space, &task, Organization::Rename(name), cx);
        let card = self
            .tasks
            .kept
            .of(&task)
            .map(|k| k.card.as_str().to_string());
        if let Err(why) = self.library.apply(|d| {
            let row = d
                .profiles
                .get_mut(owner)
                .and_then(|b| b.schedules.get_mut(id))
                .and_then(|s| s.runs.iter_mut().find(|r| r.id == run.id))
                .ok_or(CHANGED)?;
            row.card = card;
            Ok(())
        }) {
            self.stop_task(&task, cx);
            return Err(why);
        }
        let watch = task.clone();
        let observer = cx.observe(&cx.entity(), move |me, _, cx| {
            me.finish_routine(&watch, false, cx)
        });
        let expire = task.clone();
        let timeout = cx.spawn(async move |me, cx| {
            cx.background_executor().timer(duration).await;
            _ = me.update(cx, |me, cx| me.finish_routine(&expire, true, cx));
        });
        self.library.running.insert(
            task,
            Running {
                owner: owner.to_owned(),
                routine: id.to_owned(),
                run: run.id.clone(),
                started,
                grant,
                worker: on_worker,
                until,
                _observer: observer,
                _timeout: timeout,
            },
        );
        cx.notify();
        Ok(())
    }

    fn finish_routine(&mut self, agent: &str, expired: bool, cx: &mut Context<Self>) {
        let Some(active) = self.library.running.get(agent) else {
            return;
        };
        let state = self
            .task(agent)
            .filter(|task| task.started == active.started)
            .map(|t| &t.state);
        let working = matches!(state, Some(State::Working));
        if working && !expired {
            return;
        }
        let attention =
            !active.worker && !matches!(state, Some(State::Done { .. } | State::Stopped));
        let Some(active) = self.library.running.remove(agent) else {
            return;
        };
        if working {
            self.stop_task(agent, cx);
            self.note("Routines", 0, "Stopped at the routine time limit", "", "");
        }
        if active.worker {
            if let Some(id) = &active.grant {
                self.worker_audit(id, "worker_finished", "");
            }
            cx.notify();
            return;
        }
        let updated = self.library.apply(|d| {
            let Some(s) = d
                .profiles
                .get_mut(&active.owner)
                .and_then(|b| b.schedules.get_mut(&active.routine))
            else {
                return Ok(false);
            };
            let Some(row) = s.runs.iter_mut().find(|r| r.id == active.run) else {
                return Ok(false);
            };
            row.pending = false;
            if attention {
                s.pause(true);
            }
            Ok(attention)
        });
        if updated != Ok(false) {
            self.note("Routines", 0, "Automatic runs need attention", "", "");
            self.reconcile_triggers(cx);
            self.rearm(cx);
        }
        cx.notify();
    }

    pub(super) fn enforce_routine_timeouts(&mut self, now: i64, cx: &mut Context<Self>) {
        let expired = self
            .library
            .running
            .iter()
            .filter(|(_, r)| r.until <= now)
            .map(|(agent, _)| agent.clone())
            .collect::<Vec<_>>();
        for agent in expired {
            self.finish_routine(&agent, true, cx);
        }
    }

    pub(crate) fn worker_busy(&self, grant: &str) -> bool {
        self.library
            .running
            .values()
            .any(|r| r.worker && r.grant.as_deref() == Some(grant))
    }

    pub(in crate::agents) fn stop_worker_runs(&mut self, grant: &str, cx: &mut Context<Self>) {
        let tasks = self
            .library
            .running
            .iter()
            .filter(|(_, r)| r.worker && r.grant.as_deref() == Some(grant))
            .map(|(agent, r)| (agent.clone(), r.started))
            .collect::<Vec<_>>();
        for (agent, started) in tasks {
            if self.task(&agent).is_some_and(|t| t.started == started) {
                self.stop_task(&agent, cx);
            }
            self.finish_routine(&agent, false, cx);
        }
    }

    pub(super) fn stop_trigger_run(
        &mut self,
        owner: &str,
        id: &str,
        grant: &str,
        cx: &mut Context<Self>,
    ) {
        let tasks = self
            .library
            .running
            .iter()
            .filter(|(_, r)| {
                r.owner == owner && r.routine == id && r.grant.as_deref() == Some(grant)
            })
            .map(|(agent, r)| (agent.clone(), r.started))
            .collect::<Vec<_>>();
        for (agent, started) in tasks {
            if self.task(&agent).is_some_and(|t| t.started == started) {
                self.stop_task(&agent, cx);
            }
            self.finish_routine(&agent, false, cx);
        }
    }
}
