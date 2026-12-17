use super::*;
use crate::agents::local_access::{DISABLED, Scope, client_name};
use sha2::{Digest, Sha256};

pub(in crate::agents) enum EventPlan {
    Answer(Delivery),
    Ready { detail: String, digest: [u8; 32] },
}

#[derive(Clone)]
pub struct Automation {
    pub rule: Rule,
    pub model: Model,
    pub project: Option<u64>,
    pub limits: Limits,
}

impl Agents {
    pub fn set_schedule(
        &mut self,
        space: u64,
        entry: &Pick,
        choice: Option<Automation>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let owner = self.library_profile(space)?;
        let data = self.library.data()?;
        let book = data.profiles.get(&owner).ok_or(CHANGED)?;
        book.check(entry)?;
        let previous = book
            .schedules
            .get(&entry.id)
            .and_then(|s| s.trigger.as_ref())
            .map(|t| t.id.clone());
        let Some(approval) = choice else {
            self.library.apply(|d| {
                let s = d
                    .profiles
                    .get_mut(&owner)
                    .and_then(|b| b.schedules.get_mut(&entry.id))
                    .ok_or(CHANGED)?;
                s.pause(s.attention);
                Ok(())
            })?;
            if let Some(id) = previous {
                self.suspend_trigger_calls(&id, cx);
            }
            self.note("Routines", 0, "Paused automatic runs", "", "");
            self.rearm(cx);
            cx.notify();
            return Ok(());
        };
        let Automation {
            rule,
            model,
            project,
            limits,
        } = approval;
        if !self.available(&owner, &model) {
            return Err(MISSING);
        }
        if !limits.valid() || self.rules().1 {
            return Err("Check the run limits and tool rules first.");
        }
        if self.busy_routine(space, &owner, &entry.id) {
            return Err("Stop the current run or wait for it to finish first.");
        }
        let (_, linked) = book.routine(&entry.id)?;
        if linked.map(|p| p.current.number) != project {
            return Err(CHANGED);
        }
        if data
            .profiles
            .iter()
            .flat_map(|(p, b)| b.schedules.iter().map(move |(id, s)| (p, id, s)))
            .filter(|(p, id, s)| (*p != &owner || *id != &entry.id) && !s.paused())
            .count()
            >= MAX_ACTIVE
        {
            return Err("Pause a routine before enabling more.");
        }
        let (next, trigger) = if rule.repeat == Repeat::Event {
            if self.check_local_scope(space, Scope::Trigger)? != owner
                || client_name(&rule.at)? != rule.at
            {
                return Err(CHANGED);
            }
            (
                None,
                Some(self.install_trigger(&owner, &entry.id, &rule.at, None, cx)?),
            )
        } else {
            (Some(rule.next(Utc::now().timestamp())?), None)
        };
        let new_id = trigger.as_ref().map(|t| t.id.clone());
        if let Err(why) = self.library.apply(|d| {
            let book = d.profiles.get_mut(&owner).ok_or(CHANGED)?;
            book.check(entry)?;
            let mut runs = book
                .schedules
                .remove(&entry.id)
                .map(|s| s.runs)
                .unwrap_or_default();
            if let Some(last) = runs.first_mut() {
                last.pending = false;
            }
            book.schedules.insert(
                entry.id.clone(),
                Schedule {
                    rule,
                    model,
                    next,
                    runs,
                    limits,
                    trigger,
                    attention: false,
                    version: entry.version,
                    project,
                    zone: offset(),
                },
            );
            Ok(())
        }) {
            if let Some(id) = new_id {
                self.end_client(&id, cx);
            }
            return Err(why);
        }
        if let Some(old) = previous {
            self.end_client(&old, cx);
        }
        if let Some(id) = new_id {
            self.trigger_granted(&id);
        }
        self.note("Routines", 0, "Updated automatic runs", "", "");
        self.rearm(cx);
        cx.notify();
        Ok(())
    }

    pub fn resume_event(
        &mut self,
        space: u64,
        entry: &Pick,
        grant: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let owner = self.check_local_scope(space, Scope::Trigger)?;
        self.unattended(&owner, &entry.id)?;
        if !self.local_active(grant) {
            return Err(DISABLED);
        }
        let now = Utc::now().timestamp();
        self.library.apply(|d| {
            let book = d.profiles.get_mut(&owner).ok_or(CHANGED)?;
            book.check(entry)?;
            let s = book.schedules.get_mut(&entry.id).ok_or(CHANGED)?;
            let t = s
                .trigger
                .as_mut()
                .filter(|t| t.id == grant && t.current(now))
                .ok_or(DISABLED)?;
            t.suspended = false;
            Ok(())
        })?;
        self.note("Routines", 0, "Resumed local event trigger", "", "");
        cx.notify();
        Ok(())
    }

    pub(in crate::agents) fn restore_triggers(&mut self, cx: &mut Context<Self>) {
        let Ok(data) = self.library.data() else {
            return;
        };
        let mut saved = Vec::new();
        let mut interrupted = Vec::new();
        for (profile, book) in &data.profiles {
            for (id, s) in &book.schedules {
                if s.interrupted() {
                    interrupted.push((profile.clone(), id.clone()));
                }
                if let Some(t) = &s.trigger {
                    saved.push((profile.clone(), id.clone(), s.rule.at.clone(), t.clone()));
                }
            }
        }
        for (owner, id) in interrupted {
            self.routine_attention(&owner, &id, cx);
        }
        for (owner, id, name, t) in saved {
            if self
                .trigger_bindings()
                .any(|(p, r, g)| p == owner && r == id && g == t.id)
            {
                continue;
            }
            if self
                .install_trigger(&owner, &id, &name, Some(&t), cx)
                .is_err()
            {
                self.trigger_removed(&owner, &id, &t.id, cx);
                self.routine_attention(&owner, &id, cx);
            }
        }
        self.reconcile_triggers(cx);
    }

    pub(in crate::agents) fn reconcile_triggers(&mut self, cx: &mut Context<Self>) {
        let Ok(data) = self.library.data() else {
            return;
        };
        let pending = self
            .trigger_bindings()
            .filter_map(|(owner, routine, grant)| {
                let t = data
                    .profiles
                    .get(owner)
                    .filter(|book| book.routine(routine).is_ok())
                    .and_then(|book| book.schedules.get(routine))
                    .and_then(|s| s.trigger.as_ref())
                    .filter(|t| t.id == grant);
                if t.is_some_and(|t| !t.suspended) {
                    return None;
                }
                Some((grant.to_owned(), t.is_none()))
            })
            .collect::<Vec<_>>();
        for (id, gone) in pending {
            if gone {
                self.end_client(&id, cx);
            } else {
                self.suspend_trigger_calls(&id, cx);
            }
        }
    }

    pub(in crate::agents) fn trigger_removed(
        &mut self,
        owner: &str,
        id: &str,
        grant: &str,
        cx: &mut Context<Self>,
    ) {
        let matches = self
            .library
            .data()
            .ok()
            .and_then(|d| d.profiles.get(owner))
            .and_then(|b| b.schedules.get(id))
            .and_then(|s| s.trigger.as_ref())
            .is_some_and(|t| t.id == grant);
        self.stop_trigger_run(owner, id, grant, cx);
        if !matches {
            return;
        }
        if self
            .library
            .apply(|d| {
                let s = d
                    .profiles
                    .get_mut(owner)
                    .and_then(|b| b.schedules.get_mut(id))
                    .ok_or(CHANGED)?;
                s.trigger = None;
                s.pause(s.attention);
                Ok(())
            })
            .is_err()
        {
            self.note(
                "Routines",
                0,
                "Event access revoked",
                "",
                "Couldn’t update the routine.",
            );
        }
        cx.notify();
    }

    fn routine_attention(&mut self, owner: &str, id: &str, cx: &mut Context<Self>) {
        if let Ok(Some(grant)) = self.library.apply(|d| {
            let s = d
                .profiles
                .get_mut(owner)
                .and_then(|b| b.schedules.get_mut(id))
                .ok_or(CHANGED)?;
            s.pause(true);
            if let Some(run) = s.runs.first_mut() {
                run.pending = false;
            }
            Ok(s.trigger.as_ref().map(|t| t.id.clone()))
        }) {
            self.suspend_trigger_calls(&grant, cx);
        }
        self.note("Routines", 0, "Automatic runs need attention", "", "");
        cx.notify();
    }

    pub(in crate::agents) fn prepare_event(
        &mut self,
        owner: &str,
        id: &str,
        grant: &str,
        hash: &str,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Result<EventPlan, Error> {
        let book = self.library.data()?.profiles.get(owner).ok_or(DISABLED)?;
        let schedule = book.schedules.get(id).ok_or(DISABLED)?;
        let busy = self.busy_routine(self.browser.profile_space(owner), owner, id);
        if let Some(reply) = schedule.event(grant, hash, now, busy)? {
            return Ok(EventPlan::Answer(reply));
        }
        if let Err(why) = self.unattended(owner, id) {
            self.routine_attention(owner, id, cx);
            return Err(why);
        }
        let (entry, project) = book.routine(id)?;
        let detail = format!(
            "{} · {}\n{}\nSend the approved prompt, routine memory and linked project instructions to this model. The event source receives only the run status.",
            entry.current.name,
            schedule.model.label,
            schedule.limits.describe()
        );
        let binding = serde_json::to_vec(&(
            owner,
            id,
            grant,
            hash,
            entry.current.number,
            project.map(|p| p.current.number),
            &schedule.model,
            schedule.limits,
            schedule.runs.first().map(|r| &r.id),
        ))
        .map_err(|_| CHANGED)?;
        Ok(EventPlan::Ready {
            detail,
            digest: Sha256::digest(binding).into(),
        })
    }

    pub(in crate::agents) fn start_event(
        &mut self,
        owner: &str,
        id: &str,
        grant: &str,
        hash: &str,
        now: i64,
        cx: &mut Context<Self>,
    ) -> Result<Delivery, Error> {
        let space = self.unattended(owner, id)?;
        let run = self.library.apply(|d| {
            d.profiles
                .get_mut(owner)
                .ok_or(CHANGED)?
                .fire(id, grant, hash, now)
        })?;
        if let Err(why) = self.run_claimed(space, owner, id, &run, None, cx) {
            self.routine_attention(owner, id, cx);
            return Err(why);
        }
        Ok(Delivery::Started(run.id))
    }
}
