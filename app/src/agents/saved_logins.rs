use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, mpsc};

use gpui::{App, AppContext, Context};
use serde_json::{Value, json};

use super::tier::Why;
use super::vaults::{self, Lookup, Vault, Vaults};
use super::{
    Act, Acting, Agents, Failure, PageAction, Refused, Show, ToolResult, act_of, site, tools,
};

pub const SIGNED_IN: &str = "The browser filled a saved login into the sign-in form and submitted it, and the form is gone now. Read the page to see whether you're signed in.";
pub const UNCONFIRMED: &str = "The page changed during sign-in. The browser couldn't verify the result. Don't submit again. Hand the tab to the user with hand_off to check the result.";
pub const LOGGED_UNCONFIRMED: &str = "sign-in unconfirmed";
pub const NOT_SIGNED_IN: &str = "Not signed in: the browser couldn't sign in on this page. Signing in here is the user's to do, so hand them the tab with hand_off.";
pub const OFF: &str = "Not signed in: the user hasn't let the browser sign in for you. Signing in is the user's to do, so hand them the tab with hand_off.";
pub const ONCE: &str = "Not signed in: the browser already tried to sign in on this site and couldn't verify the result, so now it's the user's to do. Hand them the tab with hand_off.";
pub const LOGGED_OFF: &str = "saved logins are off";
pub const LOGGED_ONCE: &str = "tried once";
pub const LOGGED_NOT: &str = "didn't sign in";
pub const NEEDS_HANDOFF: &str = "This browser engine cannot keep a saved login tied to the approved page. Use hand_off so the user can sign in.";

pub struct SavedLogins {
    profiles: BTreeSet<String>,
    tried: HashSet<(String, String)>,
    vaults: Vaults,
    lookup: Arc<Lookup>,
}

impl Default for SavedLogins {
    fn default() -> Self {
        SavedLogins {
            profiles: BTreeSet::new(),
            tried: HashSet::new(),
            vaults: Vaults::default(),
            lookup: Arc::new(vaults::look_up),
        }
    }
}

pub(super) struct Signing {
    pub agent: String,
    pub connection: u64,
    pub call: u64,
    pub tab: u64,
    pub site: String,
    pub tried: String,
    pub reply: mpsc::Sender<ToolResult>,
    pub profile: String,
    pub url: String,
    pub field: i64,
    pub vaults: Vec<Vault>,
    space: u64,
    looking_up: bool,
}

impl SavedLogins {
    pub fn read(saved: Option<&Value>, vaults: Option<&Value>) -> Self {
        let profiles = (saved.and_then(Value::as_array).into_iter().flatten())
            .filter_map(|profile| Some(profile.as_str()?.to_string()))
            .collect();
        SavedLogins {
            profiles,
            vaults: Vaults::read(vaults),
            ..Default::default()
        }
    }

    pub fn saved(&self) -> Value {
        json!(self.profiles)
    }

    pub fn vaults_saved(&self) -> Value {
        self.vaults.saved()
    }

    pub fn keeping(mut self, was: &SavedLogins) -> Self {
        self.lookup = was.lookup.clone();
        self
    }

    pub fn on(&self, profile: &str) -> bool {
        self.profiles.contains(profile)
    }
}

impl Agents {
    pub fn saved_logins(&self, profile: &str) -> bool {
        self.saved_logins.on(profile)
    }

    pub fn document_bound_sign_in(&self) -> bool {
        self.browser.document_bound_sign_in()
    }

    pub fn set_saved_logins(&mut self, profile: &str, on: bool, cx: &mut Context<Self>) {
        if on && !self.document_bound_sign_in() {
            return;
        }
        let mut changed = match on {
            true => self.saved_logins.profiles.insert(profile.to_string()),
            false => self.saved_logins.profiles.remove(profile),
        };
        if !on {
            for task in &mut self.tasks.tasks {
                if task.saved_logins == Some(true)
                    && self.browser.space_profile(task.space) == profile
                {
                    task.saved_logins = None;
                    changed = true;
                }
            }
        }
        if changed {
            self.cancel_login_reviews(Some(profile), None, cx);
            self.save();
            cx.notify();
        }
    }

    pub fn sign_in_vault(&self, profile: &str, vault: Vault) -> bool {
        self.saved_logins.vaults.on(profile, vault)
    }

    pub fn set_sign_in_vault(
        &mut self,
        profile: &str,
        vault: Vault,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if on && !self.document_bound_sign_in() {
            return;
        }
        if self.saved_logins.vaults.set(profile, vault, on) {
            self.cancel_login_reviews(Some(profile), None, cx);
            self.save();
            cx.notify();
        }
    }

    pub fn set_vault_lookup(&mut self, lookup: Arc<Lookup>) {
        self.saved_logins.lookup = lookup;
    }

    pub fn task_saved_logins(&self, key: &str) -> bool {
        let Some(task) = self.task(key) else {
            return false;
        };
        if task.private || task.labels.restricted || self.browser.private_space(task.space) {
            return false;
        }
        let profile = self.browser.space_profile(task.space);
        task.saved_logins
            .unwrap_or_else(|| self.saved_logins(&profile))
    }

    pub fn set_task_saved_logins(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        if on && !self.document_bound_sign_in() {
            return;
        }
        if on
            && self.task(key).is_none_or(|task| {
                task.private || task.labels.restricted || self.browser.private_space(task.space)
            })
        {
            return;
        }
        if let Some(task) = self.task_mut(key)
            && task.saved_logins != Some(on)
        {
            task.saved_logins = Some(on);
            self.cancel_login_reviews(None, Some(key), cx);
            cx.notify();
        }
    }

    pub(super) fn may_sign_in(&self, act: &Act, cx: &App) -> Option<Refused> {
        if !self.document_bound_sign_in() {
            return Some(Refused {
                told: Some(NEEDS_HANDOFF.into()),
                ..Refused::new("sign-in requires document protection")
            });
        }
        let task = self.judged_task(act);
        let profile = self.profile_of_tab(act.tab, cx);
        let on = (task.and_then(|task| task.saved_logins))
            .unwrap_or_else(|| self.saved_logins(&profile));
        let space = self.browser.space_of(act.tab, cx);
        let url = self.browser.tab(act.tab, cx).url;
        let host = site(&url);
        if !on
            || space == 0
            || self.browser.private_space(space)
            || task.is_some_and(|t| {
                t.private || t.labels.restricted || self.browser.space_profile(t.space) != profile
            })
            || self.held.contains_key(&act.tab)
            || self.in_field.contains(&act.tab)
            || self.said_never(&act.agent, &host)
            || self.came_to(act.tab, cx).is_some()
            || !url.starts_with("https://")
            || host.is_empty()
        {
            return Some(Refused {
                told: Some(OFF.into()),
                ..Refused::new(LOGGED_OFF)
            });
        }
        let tried = (
            tried_by(task.map(|task| task.agent.as_str()), &act.agent),
            host,
        );
        self.saved_logins.tried.contains(&tried).then(|| Refused {
            told: Some(ONCE.into()),
            ..Refused::new(LOGGED_ONCE)
        })
    }

    pub(super) fn sign_in_why(&self, act: &Act, host: &str, cx: &App) -> Why {
        match self.sensitive_why(act, host, cx) {
            Some(_) => Why::SignInSensitive,
            None => Why::SignIn,
        }
    }

    pub(super) fn start_sign_in(
        &mut self,
        act: Act,
        field: i64,
        chosen: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.cancel_edited_reviews(act.tab, cx);
        let tried = tried_by(
            self.judged_task(&act).map(|task| task.agent.as_str()),
            &act.agent,
        );
        self.current
            .insert((act.agent.clone(), act.connection), act.tab);
        let profile = self.profile_of_tab(act.tab, cx);
        let url = self.browser.tab(act.tab, cx).url;
        let signing = Signing {
            space: self.browser.space_of(act.tab, cx),
            looking_up: false,
            site: site(&url),
            vaults: if chosen.is_some() {
                Vec::new()
            } else {
                self.saved_logins.vaults.of(&profile)
            },
            agent: act.agent,
            connection: act.connection,
            call: act.call,
            tab: act.tab,
            tried,
            reply: act.reply,
            profile,
            url: url.to_string(),
            field,
        };
        self.sign_in_with(signing, chosen.unwrap_or_default());
    }

    fn sign_in_with(&mut self, signing: Signing, given: &str) {
        let request = self.next_request;
        self.next_request += 1;
        let (agent, tab, field) = (signing.agent.clone(), signing.tab, signing.field);
        self.in_flight.signing.insert(request, signing);
        self.act_in_page(&agent, tab, request, PageAction::SignIn, field, given);
    }

    fn allowed_lookup(&self, signing: &Signing, cx: &mut Context<Self>) -> bool {
        let tab = signing.tab;
        let act = sign_in_act(
            &signing.agent,
            signing.connection,
            signing.call,
            tab,
            signing.reply.clone(),
        );
        self.may_call(&signing.agent)
            && signing.space != 0
            && self.browser.space_of(tab, cx) == signing.space
            && self.profile_of_tab(tab, cx) == signing.profile
            && self.browser.tab(tab, cx).url.as_ref() == signing.url
            && self
                .entry_tier(&signing.agent, signing.connection, tab)
                .allows(self.sign_in_why(&act, &signing.site, cx))
            && self.saved_logins.vaults.of(&signing.profile) == signing.vaults
            && self.may_sign_in(&act, cx).is_none()
            && self
                .may_act(&signing.agent, tab, tools::SIGN_IN, cx)
                .is_ok()
    }

    pub(super) fn cancel_sign_ins(
        &mut self,
        ids: &HashSet<u64>,
        navigating: bool,
        cx: &mut Context<Self>,
    ) {
        let browser = self.browser.clone();
        let cancelled = self
            .in_flight
            .signing
            .extract_if(|id, s| {
                if !ids.contains(id) {
                    return false;
                }
                if s.looking_up || (!navigating && browser.cancel_page(&s.agent, s.tab, *id)) {
                    return true;
                }
                s.vaults.clear();
                false
            })
            .collect::<Vec<_>>();
        for (_, s) in cancelled {
            self.as_call(s.call, |a| {
                a.note_page(
                    &s.agent,
                    (s.connection, s.tab),
                    tools::SIGN_IN,
                    &s.site,
                    LOGGED_NOT,
                )
            });
            let _ = s.reply.send(ToolResult::error(NOT_SIGNED_IN));
            cx.notify();
        }
    }

    fn sign_in_from_vaults(&mut self, mut signing: Signing, cx: &mut Context<Self>) {
        if !self.allowed_lookup(&signing, cx) {
            return self.signed_in(signing, Some(Failure::Action), cx);
        }
        let vaults = signing.vaults.clone();
        let request = self.next_request;
        self.next_request += 1;
        signing.looking_up = true;
        let (lookup, profile, url) = (
            self.saved_logins.lookup.clone(),
            signing.profile.clone(),
            signing.url.clone(),
        );
        self.in_flight.signing.insert(request, signing);
        cx.spawn(async move |agents, cx| {
            let given = (cx.background_spawn(async move {
                lookup(&vaults, &profile, &url).and_then(|login| login.given())
            }))
            .await;
            agents
                .update(cx, |agents, cx| {
                    let Some(mut signing) = agents.in_flight.signing.remove(&request) else {
                        return;
                    };
                    if let Some(given) = given
                        && agents.allowed_lookup(&signing, cx)
                    {
                        signing.vaults.clear();
                        signing.looking_up = false;
                        agents.sign_in_with(signing, given.as_str());
                    } else {
                        agents.signed_in(signing, Some(Failure::Action), cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    pub(super) fn signing_in(&mut self, request: u64) -> Option<Signing> {
        if self.in_flight.signing.get(&request)?.looking_up {
            return None;
        }
        self.in_flight.signing.remove(&request)
    }

    pub(super) fn signed_in(
        &mut self,
        signing: Signing,
        error: Option<Failure>,
        cx: &mut Context<Self>,
    ) {
        if error == Some(Failure::NoSavedLogin) && signing.vaults.len() == 1 {
            return self.sign_in_from_vaults(signing, cx);
        }
        let changed = error == Some(Failure::NotSignedIn)
            && self.browser.tab(signing.tab, cx).url.as_ref() != signing.url.as_str();
        let Signing {
            agent,
            connection,
            call,
            tab,
            site,
            tried,
            reply,
            ..
        } = signing;
        if error.is_some() {
            let (reason, message) = if changed {
                (LOGGED_UNCONFIRMED, UNCONFIRMED)
            } else {
                (LOGGED_NOT, NOT_SIGNED_IN)
            };
            self.note_page(&agent, (connection, tab), tools::SIGN_IN, &site, reason);
            self.saved_logins.tried.insert((tried, site));
            _ = reply.send(ToolResult::error(message));
            cx.notify();
            return self.advance(cx);
        }
        self.note_page(&agent, (connection, tab), tools::SIGN_IN, &site, "");
        cx.notify();
        let request = self.next_request;
        self.next_request += 1;
        let acting = Acting {
            agent: agent.clone(),
            connection,
            call,
            did: None,
            tab,
            element: 0,
            note: SIGNED_IN.into(),
            show: Show::Full,
            opened: false,
            field: String::new(),
            reply,
            opened_tabs: vec![],
            wait: None,
            entry: 0,
            clicked: false,
            searched: false,
            stale: false,
        };
        self.in_flight.acting.insert(request, acting);
        self.act_in_page(&agent, tab, request, PageAction::Snapshot, 0, "");
    }
}

fn tried_by(task: Option<&str>, agent: &str) -> String {
    task.unwrap_or(agent).to_string()
}

pub(super) fn sign_in_act(
    agent: &str,
    connection: u64,
    call: u64,
    tab: u64,
    reply: mpsc::Sender<ToolResult>,
) -> Act {
    let mut act = act_of(agent, connection, call, tab, reply);
    (act.action, act.what) = (tools::SIGN_IN, tools::SIGN_IN.into());
    act
}
