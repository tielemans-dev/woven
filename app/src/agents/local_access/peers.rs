use super::{
    AccessKey, Agents, Client, Context, Duration, Error, Grant, PROFILE, Scope, Task, TaskAccess,
    client_name, json, safe,
};
use crate::agents::{entry_id, random_token, task::State};
use futures::StreamExt;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use woven_agents::peer::{self, Event, Host, Link, Notice, Pairing, Purpose, Role, Status};

mod workers;
pub use workers::WorkerChoice;

const OFF: Error = "Turn on pairing in Channels for this profile first.";
const NO_CONNECTION: Error =
    "Couldn’t start a private connection. Check the pairing and try again.";
const CHANGED: Error = "The profile, sender or model changed. Review pairing again.";
const EXPIRED: Error = "This request has expired. Start a new pairing on the other device.";
const MAX_BACKLOG: usize = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Off,
    Latest,
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteOptions {
    pub members: bool,
    pub route: Route,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Online,
    Offline,
}

#[derive(Clone)]
pub struct PeerReview {
    pairing: Pairing,
    owner: String,
    host: Host,
    access: Option<TaskAccess>,
    models: Vec<crate::agents::library::routines::Model>,
    pub allow_models: bool,
    pub require_mentions: bool,
}
impl PeerReview {
    pub fn worker(&self) -> bool {
        self.pairing.offer.purpose == Purpose::Worker
    }
    pub fn choices(&self) -> Vec<&str> {
        self.models
            .iter()
            .skip(1)
            .map(|m| m.model.as_str())
            .collect()
    }
    pub fn sender(&self) -> &str {
        &self.pairing.offer.name
    }
    pub fn address(&self) -> String {
        self.pairing.offer.address.to_string()
    }
    pub fn host(&self) -> &Host {
        &self.host
    }
    pub fn model(&self) -> String {
        self.access
            .as_ref()
            .map_or_else(String::new, TaskAccess::label)
    }
    pub fn verification(&self) -> String {
        self.pairing.verification()
    }
    pub fn answer(&self) -> String {
        self.pairing.answer()
    }
    pub fn until(&self) -> u64 {
        self.pairing.offer.until
    }
}

pub struct PeerRow {
    pub worker: bool,
    pub active: bool,
    pub availability: Option<peer::Availability>,
    pub id: String,
    pub name: String,
    pub address: String,
    pub host: Host,
    pub state: ConnectionState,
    pub model: String,
    pub models: String,
    pub require_mentions: bool,
    pub pending: usize,
    pub alerts: bool,
    pub until: u64,
    pub verified: bool,
}

pub(super) struct Session {
    availability: Option<peer::Availability>,
    report: u64,
    pub(super) messages: super::jobs::Channel,
    pairing: Pairing,
    host: Host,
    generation: u64,
    link: Option<Link>,
    events: Option<Task<()>>,
    state: ConnectionState,
    verified: bool,
    alerts: bool,
    recent: u64,
    pending: VecDeque<Notice>,
    sending: Option<String>,
    changes: HashMap<String, Option<Status>>,
}
impl Session {
    pub(super) fn worker(&self) -> bool {
        self.pairing.offer.purpose == Purpose::Worker
    }
    fn deliver(&mut self) {
        if self.alerts
            && self.state == ConnectionState::Online
            && self.sending.is_none()
            && let Some(next) = self.pending.front()
            && let Some(link) = &self.link
            && link.notify(next.clone())
        {
            self.sending = Some(next.id.clone());
        }
    }
    fn until(&self) -> u64 {
        if self.verified {
            self.host.expires
        } else {
            self.host.expires.min(self.pairing.offer.until)
        }
    }
    pub(super) fn remaining(&self) -> Duration {
        Duration::from_secs(self.until().saturating_sub(peer::now()))
    }
    pub(super) fn allows(&self, tool: &str) -> bool {
        !self.worker()
            && self.state == ConnectionState::Online
            && self.link.is_some()
            && self.host.role.allows(tool)
    }
    pub(super) fn guide(&self) -> Value {
        let role = self.host.role;
        let mut commands = Scope::Tasks
            .names()
            .into_iter()
            .filter(|n| role.allows(n))
            .collect::<Vec<_>>();
        if role.allows(peer::message::TOOL) {
            commands.push(peer::message::TOOL);
        }
        let text = if role.allows(peer::message::TOOL) {
            format!("{} {}", role.guide(), peer::message::GUIDE)
        } else {
            role.guide().to_owned()
        };
        json!({"scope":"Paired tasks","role":role,"commands":commands,"instructions":text,"expires_at":self.host.expires})
    }
    pub(super) fn closing(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        self.link.take().map(Link::close)
    }
    pub(super) fn revoke(mut self) {
        if let Some(link) = self.link.take() {
            link.revoke();
        }
    }
}
impl Grant {
    pub(super) fn peer(&self) -> Option<&Session> {
        match &self.key {
            AccessKey::Paired(peer) => Some(peer),
            _ => None,
        }
    }
    pub(super) fn peer_mut(&mut self) -> Option<&mut Session> {
        match &mut self.key {
            AccessKey::Paired(peer) => Some(peer),
            _ => None,
        }
    }
}

impl Agents {
    fn here(&self, space: u64) -> Result<String, Error> {
        let profile = self.library_profile(space)?;
        if self.library_profile(self.browser.front_space()).as_ref() != Ok(&profile) {
            return Err(PROFILE);
        }
        Ok(profile)
    }

    pub fn remote_options(&self, space: u64) -> Option<RemoteOptions> {
        self.local_access
            .remote
            .get(&self.here(space).ok()?)
            .copied()
    }

    pub fn set_remote(
        &mut self,
        space: u64,
        settings: Option<RemoteOptions>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let owner = self.here(space)?;
        if let Some(options) = settings {
            self.check_local_scope(space, Scope::Tasks)?;
            self.local_access.remote.insert(owner.clone(), options);
        } else {
            self.local_access.remote.remove(&owner);
        }
        let mut revoke = Vec::new();
        for grant in self
            .local_access
            .grants
            .values_mut()
            .filter(|g| g.profile == owner)
        {
            let id = grant.client.id.clone();
            let Some(session) = grant.peer_mut() else {
                continue;
            };
            if settings.is_none_or(|s| !s.members && session.host.role != Role::Owner) {
                revoke.push(id);
            } else if settings.is_some_and(|s| s.route == Route::Off) {
                session.pending.clear();
                session.sending = None;
                session.alerts = false;
            }
        }
        for id in revoke {
            self.end_client(&id, cx);
        }
        self.sync_peer_watch(cx);
        cx.notify();
        Ok(())
    }

    pub(in crate::agents) fn clear_remote_options(&mut self, profile: Option<&str>) {
        self.local_access
            .remote
            .retain(|p, _| profile.is_some_and(|wanted| wanted != p));
    }

    pub(in crate::agents) fn expire_peers(&mut self, cx: &mut Context<Self>) {
        let expired = self
            .local_access
            .grants
            .iter()
            .filter(|(_, g)| g.peer().is_some_and(|p| p.remaining().is_zero()))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in expired {
            self.end_client(&id, cx);
        }
    }

    pub fn peer_rows(&self, space: u64) -> Vec<PeerRow> {
        let Ok(profile) = self.here(space) else {
            return Vec::new();
        };
        let mut rows = self
            .local_access
            .grants
            .values()
            .filter(|g| g.profile == profile)
            .filter_map(|g| {
                let p = g.peer()?;
                if p.remaining().is_zero() {
                    return None;
                }
                Some(PeerRow {
                    id: g.client.id.clone(),
                    name: g.client.name.clone(),
                    host: p.host.clone(),
                    worker: p.worker(),
                    active: p.worker() && self.worker_busy(&g.client.id),
                    availability: p.availability.clone(),
                    model: g
                        .client
                        .tasks
                        .as_ref()
                        .map_or_else(String::new, TaskAccess::label),
                    models: p.messages.names().join(", "),
                    require_mentions: p.messages.mentions,
                    address: p.pairing.offer.address.to_string(),
                    state: p.state,
                    pending: p.pending.len(),
                    alerts: p.alerts,
                    verified: p.verified,
                    until: p.until(),
                })
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    fn check_role(&self, owner: &str, id: Option<&str>, role: Role) -> Result<(), Error> {
        let options = self.local_access.remote.get(owner).ok_or(OFF)?;
        if role != Role::Owner && !options.members {
            return Err("Allow additional senders first.");
        }
        if role == Role::Owner
            && self.local_access.grants.values().any(|g| {
                g.profile == owner
                    && Some(g.client.id.as_str()) != id
                    && g.peer().is_some_and(|p| !p.worker() && p.host.role == role)
            })
        {
            return Err(
                "This profile already has an owner. Revoke that pairing or choose another role.",
            );
        }
        Ok(())
    }

    pub fn review_peer(
        &self,
        space: u64,
        invitation: &str,
        device: &str,
        role: Role,
    ) -> Result<PeerReview, Error> {
        let owner = self.check_local_scope(space, Scope::Tasks)?;
        if self.local_access.full(true) {
            return Err("Revoke an unused pairing before adding another device.");
        }
        let pairing = Pairing::prepare(invitation)?;
        client_name(&pairing.offer.name)?;
        let access = match pairing.offer.purpose {
            Purpose::Assistant => {
                self.check_role(&owner, None, role)?;
                let access = self.task_access_choice(false)?;
                if !access.shareable_model() {
                    return Err("Choose a model with a short, public ID before pairing.");
                }
                Some(access)
            }
            Purpose::Worker => {
                if role != Role::Owner || !self.local_access.remote.contains_key(&owner) {
                    return Err(OFF);
                }
                None
            }
        };
        let profile = self.local_profile_name(&owner);
        let host = Host {
            device: client_name(device)?,
            profile,
            role,
            expires: peer::now().saturating_add(peer::SESSION_SECONDS),
        };
        if !host.valid() || !safe(&host.profile) {
            return Err("Use a short public display name for this profile first.");
        }
        self.check_sender(&owner, &pairing)?;
        Ok(PeerReview {
            pairing,
            owner,
            host,
            models: access
                .as_ref()
                .map_or_else(Vec::new, |a| self.message_models(a)),
            allow_models: false,
            require_mentions: true,
            access,
        })
    }

    fn check_sender(&self, profile: &str, pairing: &Pairing) -> Result<(), Error> {
        if self.local_access.grants.values().any(|g| {
            g.peer().is_some_and(|p| {
                p.pairing.offer.id() == pairing.offer.id()
                    || g.profile == profile
                        && g.client.name.eq_ignore_ascii_case(&pairing.offer.name)
            })
        }) {
            return Err("This sender is already paired. Reconnect or revoke it first.");
        }
        Ok(())
    }

    pub fn approve_peer(
        &mut self,
        space: u64,
        review: &PeerReview,
        cx: &mut Context<Self>,
    ) -> Result<String, Error> {
        let owner = self.check_local_scope(space, Scope::Tasks)?;
        if review.owner != owner
            || self.local_profile_name(&owner) != review.host.profile
            || !self.local_access.remote.contains_key(&owner)
        {
            return Err(CHANGED);
        }
        match (&review.access, review.pairing.offer.purpose) {
            (Some(access), Purpose::Assistant) => {
                if self.task_access_choice(false)? != *access
                    || (review.allow_models && self.message_models(access) != review.models)
                {
                    return Err(CHANGED);
                }
                self.check_role(&owner, None, review.host.role)?;
            }
            (None, Purpose::Worker) if review.host.role == Role::Owner => {}
            _ => return Err(CHANGED),
        }
        self.check_sender(&owner, &review.pairing)?;
        if peer::now() >= review.until() {
            return Err(EXPIRED);
        }
        let id = Scope::Tasks.id(&random_token());
        let client = Client {
            id: id.clone(),
            name: review.sender().into(),
            scope: Scope::Tasks,
            number: entry_id(),
            tasks: review.access.clone(),
            paired: true,
        };
        let mut host = review.host.clone();
        host.expires = peer::now().saturating_add(peer::SESSION_SECONDS);
        let session = Session {
            availability: None,
            report: 0,
            messages: super::jobs::Channel::new(
                if review.allow_models {
                    review.models.clone()
                } else {
                    review.access.iter().map(|a| a.model().clone()).collect()
                },
                review.require_mentions,
            ),
            pairing: review.pairing.clone(),
            host,
            generation: 0,
            link: None,
            events: None,
            state: ConnectionState::Offline,
            verified: false,
            alerts: false,
            recent: 0,
            pending: VecDeque::new(),
            sending: None,
            changes: HashMap::new(),
        };
        self.install_client(
            owner,
            client,
            AccessKey::Paired(Box::new(session)),
            None,
            cx,
        )?;
        if let Err(why) = self.connect_peer(space, &id, cx) {
            self.end_client(&id, cx);
            return Err(why);
        }
        Ok(id)
    }

    fn peer_owner(
        &mut self,
        space: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, Error> {
        let owner = self.check_local_scope(space, Scope::Tasks)?;
        let g = self.local_access.grants.get(id).ok_or(OFF)?;
        if owner != g.profile || g.peer().is_none() {
            return Err(PROFILE);
        }
        if !self.local_active(id) {
            self.end_client(id, cx);
            return Err(EXPIRED);
        }
        if !self.local_access.remote.contains_key(&owner) {
            return Err(OFF);
        }
        Ok(owner)
    }

    pub fn pause_peer(
        &mut self,
        space: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.peer_owner(space, id, cx)?;
        let session = self
            .local_access
            .grants
            .get_mut(id)
            .and_then(Grant::peer_mut)
            .ok_or(OFF)?;
        if session.state != ConnectionState::Online {
            return Err(NO_CONNECTION);
        }
        session.events = None;
        session.generation = entry_id();
        let generation = session.generation;
        if session.worker() {
            self.stop_worker_runs(id, cx);
        }
        self.peer_event(id, generation, Event::Offline, cx);
        Ok(())
    }

    pub fn connect_peer(
        &mut self,
        space: u64,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.peer_owner(space, id, cx)?;
        let grant = self.local_access.grants.get_mut(id).ok_or(OFF)?;
        let s = grant.peer_mut().ok_or(OFF)?;
        if s.state != ConnectionState::Offline {
            return Err("The connection is already open.");
        }
        let (link, mut events) = s
            .pairing
            .connect(s.host.clone(), s.verified)
            .map_err(|_| NO_CONNECTION)?;
        let generation = entry_id();
        let id = id.to_owned();
        s.generation = generation;
        s.link = Some(link);
        s.state = ConnectionState::Connecting;
        s.events = Some(cx.spawn(async move |me, cx| {
            while let Some(event) = events.next().await {
                let done = matches!(event, Event::Offline | Event::Ended);
                if me
                    .update(cx, |a, cx| a.peer_event(&id, generation, event, cx))
                    .is_err()
                    || done
                {
                    return;
                }
            }
            _ = me.update(cx, |a, cx| {
                a.peer_event(&id, generation, Event::Offline, cx)
            });
        }));
        cx.notify();
        Ok(())
    }

    fn peer_event(&mut self, id: &str, generation: u64, event: Event, cx: &mut Context<Self>) {
        let Some(grant) = self.local_access.grants.get(id) else {
            return;
        };
        let alias = grant.client.audit();
        if !grant.peer().is_some_and(|p| p.generation == generation) {
            return;
        }
        if !self.local_active(id) {
            return self.end_client(id, cx);
        }
        if matches!(event, Event::Ended) {
            return self.remove_client(id, super::Removal::Disconnected, cx);
        }
        let Some(session) = self
            .local_access
            .grants
            .get_mut(id)
            .and_then(Grant::peer_mut)
        else {
            return;
        };
        match event {
            Event::Online => {
                session.state = ConnectionState::Online;
                session.verified = true;
                session.deliver();
                self.note(&alias, 0, "peer_connected", "", "");
            }
            Event::Available(status) => {
                if !session.worker() || !safe(&status.model) {
                    return self.end_client(id, cx);
                }
                session.report = entry_id();
                session.availability = Some(status);
            }
            Event::Offline => {
                session.availability = None;
                session.state = ConnectionState::Offline;
                session.sending = None;
                session.link = None;
                self.cancel_agent_reviews(id, cx);
                self.reset_peer_waits(id);
                self.note(&alias, 0, "peer_offline", "", "");
            }
            Event::Call(mut call) => {
                call.agent = id.into();
                return self.local_call(call, None, cx);
            }
            Event::Closed(connection) => return self.cancel_local_connection(id, connection, cx),
            Event::Received(key) => {
                if session.sending.as_deref() != Some(&key) {
                    return;
                }
                session.pending.retain(|n| n.id != key);
                session.sending = None;
                session.deliver();
            }
            Event::Ended => return,
        }
        cx.notify();
    }

    pub fn change_peer_role(
        &mut self,
        space: u64,
        id: &str,
        role: Role,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let owner = self.peer_owner(space, id, cx)?;
        self.check_role(&owner, Some(id), role)?;
        let grant = self.local_access.grants.get_mut(id).ok_or(OFF)?;
        let alias = grant.client.audit();
        let p = grant.peer_mut().ok_or(OFF)?;
        if p.worker() {
            return Err("Workers are bound to one owner and cannot send requests.");
        }
        if p.host.role == role {
            return Ok(());
        }
        if p.state == ConnectionState::Connecting {
            return Err("Wait for the connection to finish.");
        }
        if p.link.as_ref().is_some_and(|link| !link.role(role)) {
            return Err(NO_CONNECTION);
        }
        p.host.role = role;
        self.cancel_agent_reviews(id, cx);
        self.note(&alias, 0, "peer_role", "", "");
        cx.notify();
        Ok(())
    }

    pub fn set_peer_alerts(
        &mut self,
        space: u64,
        id: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let owner = self.peer_owner(space, id, cx)?;
        if on
            && self
                .local_access
                .remote
                .get(&owner)
                .is_none_or(|o| o.route == Route::Off)
        {
            return Err("Choose who receives status alerts first.");
        }
        let grant = self.local_access.grants.get_mut(id).ok_or(OFF)?;
        let alias = grant.client.audit();
        let p = grant.peer_mut().ok_or(OFF)?;
        if p.worker() {
            return Err("Workers cannot receive task alerts.");
        }
        if on && !p.verified {
            return Err("Verify this device before allowing alerts.");
        }
        p.alerts = on;
        if !on {
            p.pending.clear();
            p.sending = None;
        }
        self.sync_peer_watch(cx);
        self.note(&alias, 0, "peer_alerts", "", "");
        cx.notify();
        Ok(())
    }

    pub(in crate::agents) fn peer_sent(&mut self, id: &str) {
        if let Some(p) = self
            .local_access
            .grants
            .get_mut(id)
            .and_then(Grant::peer_mut)
        {
            p.recent = entry_id();
        }
    }

    pub(super) fn sync_peer_watch(&mut self, cx: &mut Context<Self>) {
        let enabled = self
            .local_access
            .grants
            .values()
            .any(|g| g.peer().is_some_and(|p| p.alerts));
        if !enabled {
            self.local_access.alert_observer = None;
            return;
        }
        if self.local_access.alert_observer.is_some() {
            return;
        }
        self.track_peer_changes(false);
        self.local_access.alert_observer = Some(cx.observe(&cx.entity(), |me, _, cx| {
            if me.track_peer_changes(true) {
                cx.notify();
            }
        }));
    }

    fn track_peer_changes(&mut self, send: bool) -> bool {
        let mut states = Vec::new();
        for (id, grant) in &self.local_access.grants {
            let Some(p) = grant.peer() else {
                continue;
            };
            for job in &grant.jobs.items {
                let Some(task) = self.job_task(job) else {
                    continue;
                };
                let status = match &task.state {
                    State::Asking { .. } => Some(Status::NeedsAttention),
                    State::Done { .. } => Some(Status::Completed),
                    State::Failed { .. } | State::Limit { .. } => Some(Status::Failed),
                    State::Stopped => Some(Status::Stopped),
                    State::Working => None,
                };
                if p.changes.get(&job.handle) != Some(&status) {
                    states.push((id.clone(), job.handle.clone(), status));
                }
            }
        }
        let mut changed = false;
        for (id, key, status) in states {
            let Some(g) = self.local_access.grants.get_mut(&id) else {
                continue;
            };
            let profile = g.profile.clone();
            let Some(p) = g.peer_mut() else {
                continue;
            };
            p.changes.insert(key, status);
            if send && let Some(state) = status {
                changed |= self.route_peer_notice(&profile, state);
            }
        }
        changed
    }

    pub(in crate::agents) fn route_peer_notice(&mut self, profile: &str, state: Status) -> bool {
        let Some(options) = self.local_access.remote.get(profile) else {
            return false;
        };
        let route = options.route;
        if route == Route::Off {
            return false;
        }
        let latest = self
            .local_access
            .grants
            .values()
            .filter(|g| g.profile == profile)
            .filter_map(Grant::peer)
            .filter(|s| s.recent != 0 && !s.remaining().is_zero())
            .map(|s| s.recent)
            .max();
        let notice = Notice {
            id: random_token()[..32].to_owned(),
            state,
            at: peer::now(),
        };
        let mut sent = false;
        for grant in self
            .local_access
            .grants
            .values_mut()
            .filter(|g| g.profile == profile)
        {
            let Some(p) = grant.peer_mut() else {
                continue;
            };
            if !p.alerts
                || p.remaining().is_zero()
                || (route == Route::Latest && latest != Some(p.recent))
            {
                continue;
            }
            if p.pending.len() >= MAX_BACKLOG {
                p.pending.pop_front();
            }
            p.pending.push_back(notice.clone());
            p.deliver();
            sent = true;
        }
        sent
    }
}
