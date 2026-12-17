use super::*;
use crate::agents::library::routines::{Delivery, EventPlan, Trigger};
use chrono::Utc;

pub(super) struct Binding {
    pub(super) routine: String,
    pub(super) expires: i64,
    deadline: Instant,
}

impl Binding {
    fn new(routine: &str, trigger: &Trigger) -> Result<Self, Error> {
        let now = Utc::now().timestamp();
        if !trigger.current(now) {
            return Err(DISABLED);
        }
        let expires = trigger.expires();
        Ok(Self {
            routine: routine.into(),
            expires,
            deadline: Instant::now() + Duration::from_secs((expires - now) as u64),
        })
    }

    pub(super) fn remaining(&self) -> Duration {
        let seconds = self.expires.saturating_sub(Utc::now().timestamp()).max(0);
        self.deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(seconds as u64))
    }
}

impl Agents {
    pub(in crate::agents) fn install_trigger(
        &mut self,
        profile: &str,
        routine: &str,
        name: &str,
        saved: Option<&Trigger>,
        cx: &mut Context<Self>,
    ) -> Result<Trigger, Error> {
        let root = self
            .path
            .as_deref()
            .and_then(|path| path.parent())
            .ok_or(DISABLED)?;
        let name = client_name(name)?;
        let (ticket, trigger) = if let Some(t) = saved {
            if self.local_access.grants.contains_key(&t.id) {
                return Err(INVALID);
            }
            let ticket = Ticket::reopen(root, &t.id, &self.socket).ok_or(DISABLED)?;
            (ticket, t.clone())
        } else {
            let ticket = Ticket::create(root, &self.socket, Scope::Trigger)?;
            let t = Trigger::new(ticket.id().into(), Utc::now().timestamp());
            (ticket, t)
        };
        let bound = Binding::new(routine, &trigger)?;
        if !self.threads() || self.threads_exclude(profile) || !self.browser.has_profile(profile) {
            return Err(DISABLED);
        }
        let client = Client {
            id: trigger.id.clone(),
            name,
            scope: Scope::Trigger,
            number: crate::agents::entry_id(),
            tasks: None,
            paired: false,
        };
        self.install_client(
            profile.into(),
            client,
            super::AccessKey::Local(ticket),
            Some(bound),
            cx,
        )?;
        Ok(trigger)
    }

    pub(in crate::agents) fn trigger_granted(&mut self, grant: &str) {
        if let Some(client) = self.local_access.grants.get(grant) {
            self.note(&client.client.audit(), 0, "local_granted", "", "");
        }
    }

    pub(in crate::agents) fn expire_triggers(&mut self, cx: &mut Context<Self>) {
        let expired = self
            .trigger_bindings()
            .filter(|(_, _, id)| !self.local_active(id))
            .map(|(_, _, id)| id.to_owned())
            .collect::<Vec<_>>();
        for id in expired {
            self.end_client(&id, cx);
        }
    }

    pub(in crate::agents) fn trigger_bindings(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.local_access.grants.values().filter_map(|g| {
            Some((
                g.profile.as_str(),
                g.trigger.as_ref()?.routine.as_str(),
                g.client.id.as_str(),
            ))
        })
    }

    pub(in crate::agents) fn suspend_trigger_calls(&mut self, id: &str, cx: &mut Context<Self>) {
        self.cancel_agent_reviews(id, cx);
        if let Some((server, _)) = &self.server {
            server.disconnect(id);
        }
    }

    pub(super) fn trigger_call(
        &mut self,
        call: Call,
        approved: Option<Plan>,
        cx: &mut Context<Self>,
    ) {
        let grant = match self.client_for(&call) {
            Ok(g) if call.tool == "routine_fire" => g,
            Ok(_) => return self.deny_local(call, INVALID, cx),
            Err(why) => return self.deny_local(call, why, cx),
        };
        let Some(key) = woven_agents::local::trigger::parse(&call.arguments) else {
            return self.deny_local(call, INVALID, cx);
        };
        let Some(binding) = &grant.trigger else {
            return self.deny_local(call, DISABLED, cx);
        };
        let owner = grant.profile.clone();
        let routine = binding.routine.clone();
        let source = grant.client.label();
        let hash = format!(
            "{:x}",
            Sha256::digest(format!(
                "{}-{}-{key}",
                crate::product::format_id::EVENT,
                call.agent
            ))
        );
        let now = Utc::now().timestamp();
        let ask = self
            .matched_rule(&call.tool)
            .is_some_and(|rule| rule.decision == Decision::Ask);
        if (ask || approved.is_some())
            && self.library_profile(self.browser.front_space()).as_ref() != Ok(&owner)
        {
            return self.deny_local(call, PROFILE, cx);
        }
        let (detail, digest) =
            match self.prepare_event(&owner, &routine, &call.agent, &hash, now, cx) {
                Ok(EventPlan::Answer(reply)) => return self.answer_local(call, reply.reply(), cx),
                Ok(EventPlan::Ready { detail, digest }) => (detail, digest),
                Err(why) => return self.deny_local(call, why, cx),
            };
        if let Some(plan) = approved {
            if plan.digest != digest {
                return self.deny_local(call, "The routine changed. Review it again.", cx);
            }
        } else if self
            .in_flight
            .approvals
            .iter()
            .any(|p| p.call.agent == call.agent && p.starts_local_task())
        {
            return self.answer_local(call, Delivery::Busy.reply(), cx);
        } else if ask {
            let plan = Plan {
                source,
                detail,
                confirm: "Start once",
                starts_task: true,
                digest,
            };
            return self.enqueue_review(
                call,
                Resume::Local(plan),
                "Run the saved routine once".into(),
                cx,
            );
        }
        match self.start_event(&owner, &routine, &call.agent, &hash, now, cx) {
            Ok(reply) => self.answer_local(call, reply.reply(), cx),
            Err(why) => self.deny_local(call, why, cx),
        }
    }
}
