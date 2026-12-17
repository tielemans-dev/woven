use super::*;
use crate::agents::model::{
    Caps, Listed, Steer,
    compat::Compat,
    http::{Endpoint, Key},
};
use crate::agents::tool_policy::Decision;
use crate::agents::turns::run::Account;
use std::sync::Arc;

const UNAVAILABLE: Error = "This worker is busy or unavailable. Check its status in Channels.";
const REVIEW: Error = "The worker or its pairing changed. Review the run again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerChoice {
    pub id: String,
    pub name: String,
    pub address: String,
    pub status: peer::Availability,
    pub expires: u64,
    pub profile: String,
    report: u64,
}

impl Agents {
    pub fn stop_worker(
        &mut self,
        space: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.peer_owner(space, id, cx)?;
        if !self.worker_busy(id) {
            return Err(UNAVAILABLE);
        }
        self.stop_worker_runs(id, cx);
        Ok(())
    }

    pub fn check_worker(
        &mut self,
        space: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.peer_owner(space, id, cx)?;
        if self.worker_busy(id) {
            return Err(UNAVAILABLE);
        }
        let p = self
            .local_access
            .grants
            .get_mut(id)
            .and_then(Grant::peer_mut)
            .ok_or(OFF)?;
        if !p.worker()
            || p.state != ConnectionState::Online
            || p.availability.as_ref().is_none_or(|s| s.busy)
            || !p.link.as_ref().is_some_and(Link::probe)
        {
            return Err(UNAVAILABLE);
        }
        p.availability = None;
        p.report = entry_id();
        cx.notify();
        Ok(())
    }

    pub fn ready_workers(&self, space: u64) -> Vec<WorkerChoice> {
        let Ok(owner) = self.check_local_scope(space, Scope::Tasks) else {
            return Vec::new();
        };
        if !self.local_access.remote.contains_key(&owner) {
            return Vec::new();
        }
        let mut choices = self
            .local_access
            .grants
            .values()
            .filter_map(|g| {
                let p = g.peer()?;
                if !p.worker()
                    || g.profile != owner
                    || !p.verified
                    || !self.local_active(&g.client.id)
                    || p.state != ConnectionState::Online
                    || self.worker_busy(&g.client.id)
                    || !p.link.as_ref().is_some_and(Link::worker_idle)
                    || p.host.role != Role::Owner
                {
                    return None;
                }
                let status = p.availability.as_ref().filter(|s| s.ready())?;
                Some(WorkerChoice {
                    id: g.client.id.clone(),
                    name: g.client.name.clone(),
                    address: p.pairing.offer.address.to_string(),
                    status: status.clone(),
                    expires: p.until(),
                    profile: p.host.profile.clone(),
                    report: p.report,
                })
            })
            .collect::<Vec<_>>();
        choices.sort_by(|a, b| a.name.cmp(&b.name));
        choices
    }

    pub(crate) fn worker_choice(&self, space: u64, id: &str) -> Result<WorkerChoice, Error> {
        if self.rules().1
            || self
                .matched_rule("worker_run")
                .is_some_and(|r| r.decision == Decision::Deny)
        {
            return Err("A tool rule blocks runs on a paired worker.");
        }
        self.ready_workers(space)
            .into_iter()
            .find(|c| c.id == id)
            .ok_or(UNAVAILABLE)
    }

    pub(in crate::agents) fn prepare_worker_account(
        &self,
        space: u64,
        choice: &WorkerChoice,
        run: &str,
        prompt: &str,
        duration: Duration,
    ) -> Result<Account, Error> {
        if self.worker_choice(space, &choice.id).as_ref() != Ok(choice) || !safe(prompt) {
            return Err(REVIEW);
        }
        let model = &choice.status.model;
        let link = self
            .local_access
            .grants
            .get(&choice.id)
            .and_then(Grant::peer)
            .and_then(|p| p.link.as_ref())
            .ok_or(OFF)?;
        let permit = link
            .permit(
                run,
                model,
                crate::agents::task::TEXT_ONLY,
                prompt,
                duration.as_secs(),
            )
            .ok_or(
                "The reviewed text exceeds the worker’s size limit or contains hidden characters.",
            )?;
        let caps = Caps {
            tools: false,
            parallel_tools: false,
            steer: Steer::QueueOnly,
            ..Caps::plain(choice.status.context.ok_or(UNAVAILABLE)?)
        };
        Ok(Account {
            id: format!("worker-{run}"),
            maker: "Paired worker".into(),
            wire: &Compat,
            models: vec![Listed {
                id: model.clone(),
                name: format!("{} · {}", choice.name, model),
                caps,
            }],
            endpoint: Arc::new(Endpoint {
                base: String::new(),
                key: Some(Key::Worker(permit)),
                patience: duration,
            }),
        })
    }

    pub(in crate::agents) fn worker_audit(&mut self, id: &str, action: &str, why: &str) {
        if let Some(g) = self
            .local_access
            .grants
            .get(id)
            .filter(|g| g.peer().is_some_and(Session::worker))
        {
            let alias = g.client.audit();
            self.note(&alias, 0, action, "", why);
        }
    }
}
