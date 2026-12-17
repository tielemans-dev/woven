use std::collections::HashMap;
use std::sync::LazyLock;

use gpui::{App, Context};
use serde_json::{Map, Value};

use super::fence;
use super::tier::Why;

pub const HEADING: &str = "Sensitive sites";
pub const NONE: &str = "No sites";
pub const NONE_LINE: &str = "Sites you mark in a site's menu, and sites you sign in to with a bank \
                             or government ID, show here.";
pub const FOOT: &str = "Agents use these sites only at Full access.";

pub fn row(site: &str, profile: Option<&str>) -> String {
    match profile {
        Some(profile) => format!("{site} · {profile}"),
        None => site.to_string(),
    }
}

pub const IDENTITY: &[&str] = &[
    "mitid.dk",
    "nemlog-in.dk",
    "netseidbroker.dk",
    "bankid.no",
    "idporten.no",
    "bankid.com",
    "frejaeid.com",
    "suomi.fi",
    "smart-id.com",
    "tara.ria.ee",
    "eparaksts.lv",
    "innskraning.island.is",
    "itsme.be",
    "itsme-id.com",
    "digid.nl",
    "swissid.ch",
    "eid.oesterreich.gv.at",
    "franceconnect.gouv.fr",
    "clave.gob.es",
    "autenticacao.gov.pt",
    "idserver.servizicie.interno.gov.it",
    "account.gov.uk",
    "signicat.com",
    "criipto.id",
];

pub fn identity(host: &str) -> bool {
    static IDENTITIES: LazyLock<Vec<String>> =
        LazyLock::new(|| IDENTITY.iter().map(|each| each.to_string()).collect());
    fence::entry_for(&IDENTITIES, host).is_some()
}

#[derive(Default)]
pub struct Sensitive {
    marked: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
    through: HashMap<u64, bool>,
    openers: HashMap<u64, u64>,
}

impl Sensitive {
    pub fn of(&self, profile: &str, host: &str) -> bool {
        let marked = self.marked.get(profile);
        marked.is_some_and(|sites| fence::entry_for(sites, host).is_some())
    }

    pub fn listed(&self, profile: &str) -> Vec<String> {
        self.marked.get(profile).cloned().unwrap_or_default()
    }

    pub fn profiles(&self) -> Vec<String> {
        let mut profiles: Vec<String> = self.marked.keys().cloned().collect();
        profiles.sort();
        profiles
    }

    pub fn mark(&mut self, profile: &str, host: &str, on: bool) -> bool {
        let Some(host) = fence::host_of(host) else {
            return false;
        };
        match on {
            true => {
                let sites = self.marked.entry(profile.to_string()).or_default();
                let Err(at) = sites.binary_search(&host) else {
                    return false;
                };
                sites.insert(at, host);
                true
            }
            false => {
                let Some(sites) = self.marked.get_mut(profile) else {
                    return false;
                };
                let Ok(at) = sites.binary_search(&host) else {
                    return false;
                };
                sites.remove(at);
                if sites.is_empty() {
                    self.marked.remove(profile);
                }
                true
            }
        }
    }

    pub fn by_user(&mut self, profile: &str, host: &str, on: bool) -> bool {
        let changed = self.mark(profile, host, on);
        let Some(host) = fence::host_of(host) else {
            return changed;
        };
        match (on, changed) {
            (true, _) => forget(&mut self.removed, profile, &host),
            (false, true) => remember(&mut self.removed, profile, host),
            (false, false) => {}
        }
        changed
    }

    pub fn by_sign_in(&mut self, profile: &str, host: &str) -> bool {
        let removed = self.removed.get(profile);
        if removed.is_some_and(|sites| fence::entry_for(sites, host).is_some()) {
            return false;
        }
        self.mark(profile, host, true)
    }

    pub fn opened(&mut self, tab: u64, opener: u64) {
        self.openers.insert(tab, opener);
    }

    pub fn at(&mut self, tab: u64, host: &str) -> Option<(u64, Option<String>)> {
        if identity(host) {
            self.through.insert(tab, true);
            return self.openers.get(&tab).map(|opener| (*opener, None));
        }
        self.through.remove(&tab)?;
        Some((tab, Some(host.to_string())))
    }

    pub fn closed(&mut self, tab: u64) {
        self.through.remove(&tab);
        self.openers.remove(&tab);
    }

    pub fn saved(&self) -> Value {
        lists(&self.marked)
    }

    pub fn saved_removed(&self) -> Value {
        lists(&self.removed)
    }

    pub fn load(&mut self, saved: Option<&Value>, removed: Option<&Value>) {
        self.marked.clear();
        self.removed.clear();
        for (profile, site) in listed(saved) {
            self.mark(&profile, &site, true);
        }
        for (profile, site) in listed(removed) {
            if let Some(site) = fence::host_of(&site) {
                remember(&mut self.removed, &profile, site);
            }
        }
    }
}

fn lists(of: &HashMap<String, Vec<String>>) -> Value {
    let profiles =
        (of.iter()).map(|(profile, sites)| (profile.clone(), Value::from(sites.clone())));
    Value::Object(profiles.collect::<Map<_, _>>())
}

fn listed(saved: Option<&Value>) -> Vec<(String, String)> {
    let profiles = saved.and_then(Value::as_object).into_iter().flatten();
    (profiles.flat_map(|(profile, sites)| {
        let sites = sites.as_array().into_iter().flatten();
        sites
            .filter_map(Value::as_str)
            .map(|site| (profile.clone(), site.to_string()))
            .collect::<Vec<_>>()
    }))
    .collect()
}

fn remember(of: &mut HashMap<String, Vec<String>>, profile: &str, host: String) {
    let sites = of.entry(profile.to_string()).or_default();
    if let Err(at) = sites.binary_search(&host) {
        sites.insert(at, host);
    }
}

fn forget(of: &mut HashMap<String, Vec<String>>, profile: &str, host: &str) {
    if let Some(sites) = of.get_mut(profile) {
        sites.retain(|site| site != host);
        if sites.is_empty() {
            of.remove(profile);
        }
    }
}

impl super::Agents {
    pub(super) fn act_profile(&self, act: &super::Act, cx: &App) -> String {
        let space = match act.tab {
            0 => (self.judged_task(act))
                .map_or_else(|| self.browser.agent_space(&act.agent), |task| task.space),
            tab => self.browser.space_of(tab, cx),
        };
        self.browser.space_profile(space)
    }

    pub(super) fn sensitive_why(&self, act: &super::Act, host: &str, cx: &App) -> Option<Why> {
        if identity(host) {
            return Some(Why::SignInSensitive);
        }
        let marked = self.sensitive.of(&self.act_profile(act, cx), host);
        marked.then_some(Why::Sensitive)
    }

    pub(super) fn sensitive_page(
        &self,
        act: &super::Act,
        cx: &App,
    ) -> Option<(Why, super::tier::Tier, String)> {
        let host = super::site(&self.browser.tab(act.tab, cx).url);
        let why = if self.said_never(&act.agent, &host) {
            Why::Never
        } else {
            self.sensitive_why(act, &host, cx)?
        };
        let tier = (self.judged_task(act)).map_or(Default::default(), |task| task.tier);
        (!tier.allows(why) && !self.said_always(&act.agent, &host, why))
            .then_some((why, tier, host))
    }

    pub(super) fn read_or_stop(
        &mut self,
        mut act: super::Act,
        cx: &mut Context<Self>,
    ) -> Option<super::Act> {
        let Some((why, tier, host)) = self.sensitive_page(&act, cx) else {
            return Some(act);
        };
        if act.what.is_empty() {
            act.what = format!("read {host}");
        }
        self.judged(&act.agent, act.connection, act.call, Some(why));
        self.stopped(act, host, why, tier, cx);
        None
    }

    pub fn is_sensitive(&self, profile: &str, host: &str) -> bool {
        self.sensitive.of(profile, host)
    }

    pub fn site_protections(&self, space: u64, url: &str) -> Option<(bool, bool)> {
        if space == 0 || !super::is_web(url) {
            return None;
        }
        let profile = self.browser.space_profile(space);
        let host = super::site(url);
        if profile.is_empty() || host.is_empty() {
            return None;
        }
        Some((
            self.fence_in(&profile, &host).is_some(),
            self.sensitive.of(&profile, &host),
        ))
    }

    pub fn tab_sensitive(&self, tab: u64, cx: &App) -> Option<bool> {
        let (profile, host) = self.tab_site(tab, cx)?;
        Some(self.sensitive.of(&profile, &host))
    }

    pub fn mark_tab_sensitive(&mut self, tab: u64, on: bool, cx: &mut Context<Self>) {
        if let Some((profile, host)) = self.tab_site(tab, cx) {
            self.mark_sensitive(&profile, &host, on, cx);
        }
    }

    pub fn tab_fenced(&self, tab: u64, cx: &App) -> Option<bool> {
        let (profile, host) = self.tab_site(tab, cx)?;
        Some(self.fence_in(&profile, &host).is_some())
    }

    pub fn fence_tab(&mut self, tab: u64, on: bool, cx: &mut Context<Self>) {
        let Some((profile, host)) = self.tab_site(tab, cx) else {
            return;
        };
        match on {
            true => _ = self.fence(&profile, &host, cx),
            false => {
                while let Some(entry) = self.fence_in(&profile, &host) {
                    self.unfence(&profile, &entry, cx);
                }
            }
        }
    }

    fn tab_site(&self, tab: u64, cx: &App) -> Option<(String, String)> {
        let url = self.browser.tab(tab, cx).url;
        let host = super::is_web(&url).then(|| super::site(&url))?;
        Some((
            self.browser.space_profile(self.browser.space_of(tab, cx)),
            host,
        ))
    }

    pub fn sensitive_sites(&self, profile: &str) -> Vec<String> {
        self.sensitive.listed(profile)
    }

    pub fn sensitive_profiles(&self) -> Vec<String> {
        self.sensitive.profiles()
    }

    pub fn mark_sensitive(&mut self, profile: &str, host: &str, on: bool, cx: &mut Context<Self>) {
        self.marked(profile, host, on);
        self.cancel_site_reviews(profile, host, cx);
        cx.notify();
    }

    fn marked(&mut self, profile: &str, host: &str, on: bool) {
        if self.sensitive.by_user(profile, host, on) {
            self.save();
            log!(
                "browser: agents sensitive {} {host}",
                if on { "marked" } else { "unmarked" }
            );
        }
    }

    pub(super) fn sensitive_at(&mut self, tab: u64, url: &str, cx: &App) {
        if !super::is_web(url) || self.in_private(tab, cx) {
            return;
        }
        let Some((signed, host)) = self.sensitive.at(tab, &super::site(url)) else {
            return;
        };
        let host = host.unwrap_or_else(|| super::site(&self.browser.tab(signed, cx).url));
        if host.is_empty() || identity(&host) || self.in_private(signed, cx) {
            return;
        }
        let profile = self
            .browser
            .space_profile(self.browser.space_of(signed, cx));
        if self.sensitive.by_sign_in(&profile, &host) {
            self.save();
            log!("browser: agents sensitive marked {host} after a sign-in");
        }
    }

    fn in_private(&self, tab: u64, cx: &App) -> bool {
        self.browser.private_space(self.browser.space_of(tab, cx))
    }

    pub(super) fn sensitive_opened(&mut self, tab: u64, opener: u64) {
        self.sensitive.opened(tab, opener);
    }

    pub(super) fn sensitive_closed(&mut self, tab: u64) {
        self.sensitive.closed(tab);
    }
}

#[cfg(test)]
mod tests;
