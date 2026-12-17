mod captures;
pub(crate) use captures::OcrPermit;
use captures::{Search, Source};

use super::{Agents, library};
use crate::local_store::{Error, Store};
use chrono::{Local, TimeZone, Utc};
use gpui::{App, AppContext, Context, Task};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use url::Url;

const DAY: i64 = 86400;
const SKIP: Error = "This page is unavailable, excluded or protected.";
const INACTIVE: Error = "Unlock and resume history in this profile first.";
const CHANGED: Error = "This visit is no longer available.";
const LIMIT: usize = 512;
pub(crate) const DAYS: [u8; 5] = [1, 3, 7, 14, 30];

#[derive(Default)]
pub(super) struct Timeline {
    open: Option<Active>,
    request: Option<Read>,
    search: Option<Search>,
    focus: u64,
    timer: Option<Task<()>>,
}
struct Active {
    profile: String,
    data: History,
    store: Arc<Mutex<Writer>>,
    generation: u64,
    bytes: usize,
    error: Option<Error>,
}
struct Writer {
    store: Store,
    saved: u64,
}
struct Read {
    tab: u64,
    automatic: bool,
    url: String,
    request: u64,
    visit: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    pub days: u8,
    pub text: bool,
    #[serde(skip)]
    pub searches: bool,
    #[serde(skip)]
    pub ocr: bool,
    pub excluded: Vec<String>,
    pub visits: Vec<Visit>,
    next: u64,
    until: i64,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Visit {
    pub id: u64,
    pub at: i64,
    pub domain: String,
    pub excerpt: String,
    #[serde(default, skip_serializing_if = "Source::is_page")]
    source: Source,
    #[serde(skip)]
    tab: u64,
}
impl Default for History {
    fn default() -> Self {
        Self {
            days: 7,
            text: false,
            searches: false,
            ocr: false,
            excluded: Vec::new(),
            visits: Vec::new(),
            next: 1,
            until: 0,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Period {
    TenMinutes,
    Hour,
    Today,
    All,
}
impl Period {
    pub fn choices() -> [(Self, &'static str); 4] {
        [
            (Self::TenMinutes, "10 min"),
            (Self::Hour, "1 hour"),
            (Self::Today, "Today"),
            (Self::All, "All"),
        ]
    }
    fn since(self, now: i64) -> i64 {
        match self {
            Self::TenMinutes => now - 600,
            Self::Hour => now - 3600,
            Self::Today => midnight(false).unwrap_or(now),
            Self::All => i64::MIN,
        }
    }
    fn until(self, now: i64) -> i64 {
        match self {
            Self::TenMinutes => now + 600,
            Self::Hour => now + 3600,
            Self::Today => midnight(true).unwrap_or(i64::MAX),
            Self::All => i64::MAX,
        }
    }
}
fn midnight(tomorrow: bool) -> Option<i64> {
    let day = Local::now().date_naive();
    let day = if tomorrow { day.succ_opt()? } else { day };
    Some(
        Local
            .from_local_datetime(&day.and_hms_opt(0, 0, 0)?)
            .earliest()?
            .timestamp(),
    )
}
pub(crate) enum Change {
    Pause(Period),
    Resume,
    Retention(u8),
    Text(bool),
    Exclude(String),
    Allow(String),
    Clear(Period),
    Remove(u64),
    Remember(u64),
    SavePage,
    Searches(bool),
    Ocr(bool),
    Lock,
}
pub(crate) enum Status<'a> {
    Locked(PathBuf),
    Elsewhere(&'a str),
    Ready(&'a History, usize, Option<Error>),
}
fn covers(domain: &str, rule: &str) -> bool {
    domain == rule || domain.strip_suffix(rule).is_some_and(|s| s.ends_with('.'))
}
fn domain(value: &str) -> Result<String, Error> {
    const INVALID: Error = "Enter a domain such as example.org.";
    let value = value.trim().trim_end_matches('.');
    if value.is_empty()
        || value.contains([':', '/', '\\', '@', '?', '#', '%'])
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(INVALID);
    }
    Url::parse(&format!("https://{value}/"))
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .filter(|s| s.len() <= 253)
        .ok_or(INVALID)
}
fn protected(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    value.contains('%')
        || value.contains('\u{fffd}')
        || [
            "sign-in",
            "sign_in",
            "log-in",
            "log_in",
            "one-time",
            "two-factor",
        ]
        .iter()
        .any(|key| value.contains(key))
        || value.split(|c: char| !c.is_ascii_alphanumeric()).any(|s| {
            matches!(
                s,
                "checkout"
                    | "payments"
                    | "payment"
                    | "pay"
                    | "login"
                    | "logon"
                    | "signin"
                    | "auth"
                    | "password"
                    | "oauth"
                    | "oauth2"
                    | "otp"
                    | "2fa"
                    | "banking"
                    | "wallet"
                    | "billing"
                    | "credentials"
                    | "sso"
                    | "authorize"
                    | "resetpassword"
                    | "token"
                    | "passkey"
                    | "magiclink"
                    | "passwordless"
                    | "mfa"
                    | "recovery"
                    | "reset"
                    | "challenge"
                    | "accesstoken"
                    | "refreshtoken"
                    | "idtoken"
                    | "sessionid"
                    | "verificationcode"
            )
        })
}
fn protected_route(part: &str) -> bool {
    url::form_urlencoded::parse(part.as_bytes()).any(|(key, value)| {
        if protected(&key) || protected(&value) {
            return true;
        }
        let name = key.rsplit(['?', '/', '#']).next().unwrap_or_default();
        (name == key.as_ref() || !value.is_empty())
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "code" | "api_key" | "apikey" | "session" | "ticket"
            )
    })
}
pub(crate) fn site(url: &str) -> Result<String, Error> {
    let u = Url::parse(url).map_err(|_| SKIP)?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some()
    {
        return Err(SKIP);
    }
    let host = u.host_str().ok_or(SKIP)?.trim_end_matches('.').to_string();
    if protected(&host)
        || [Some(u.path()), u.fragment(), u.query()]
            .into_iter()
            .flatten()
            .any(protected_route)
    {
        return Err(SKIP);
    }
    Ok(host)
}
fn excerpt(text: &str) -> String {
    let mut result = String::new();
    'lines: for line in text.lines() {
        let lower = line.to_lowercase();
        if [
            "password",
            "passphrase",
            "secret",
            "security code",
            "verification code",
            "one-time",
            "access token",
            "api key",
            "recovery code",
            "credit card",
            "card number",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            continue;
        }
        for word in line.split_whitespace() {
            if word.len() > 50
                || word.contains(['@', '?', '#', '='])
                || word.contains("://")
                || word.chars().filter(char::is_ascii_digit).count() >= 5
                || word.chars().any(super::snapshots::hidden)
            {
                continue;
            }
            if result.len() + 1 + word.len() > 1024 {
                break 'lines;
            }
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(word);
        }
    }
    if library::knowledge::sensitive_note(&result) {
        String::new()
    } else {
        result
    }
}
impl Visit {
    pub fn is_page(&self) -> bool {
        self.source.is_page()
    }
    pub fn label(&self) -> String {
        match self.source {
            Source::Page => self.domain.clone(),
            Source::Search => format!("Search · {}", self.domain),
            Source::Lasso => format!("Lasso text · {}", self.domain),
        }
    }
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.domain.contains(query)
            || self.excerpt.to_lowercase().contains(query)
    }
    pub fn summary_text(&self) -> String {
        let when = Local
            .timestamp_opt(self.at, 0)
            .single()
            .map(|t| t.format("%Y-%m-%d %H:%M %:z").to_string())
            .unwrap_or_default();
        let body = if self.excerpt.is_empty() { "" } else { "\n" };
        format!("{when} · {}{body}{}", self.label(), self.excerpt)
    }
}
impl History {
    pub fn reviewed(&self, visits: &[Visit]) -> bool {
        let now = Utc::now().timestamp();
        let from = now - i64::from(self.days) * DAY;
        !visits.is_empty()
            && visits.len() <= 12
            && visits
                .iter()
                .all(|v| v.at > from && v.at <= now && self.visits.contains(v))
    }
    pub fn paused(&self) -> bool {
        self.until > Utc::now().timestamp()
    }
    pub fn pause_label(&self) -> String {
        if self.until == i64::MAX {
            return "Paused until you resume".into();
        }
        Local.timestamp_opt(self.until, 0).single().map_or_else(
            || "Paused".to_owned(),
            |t| format!("Paused until {}", t.format("%a %H:%M")),
        )
    }
    fn trim(&mut self, now: i64) {
        self.visits
            .retain(|v| v.at > now - i64::from(self.days) * DAY && v.at <= now);
        if self.visits.len() > LIMIT {
            self.visits.drain(..self.visits.len() - LIMIT);
        }
        if self.until <= now {
            self.until = 0;
        }
    }
    pub(super) fn allows(&self, domain: &str) -> bool {
        !self.paused() && !self.excluded.iter().any(|rule| covers(domain, rule))
    }
    fn visit(&mut self, tab: u64, domain: String, now: i64) -> u64 {
        if let Some(last) = self.visits.last_mut()
            && last.is_page()
            && last.tab == tab
            && last.domain == domain
            && now - last.at < 60
        {
            last.at = now;
            last.excerpt.clear();
            return last.id;
        }
        self.add_visit(tab, domain, now, Source::Page, String::new())
    }
    fn add_visit(
        &mut self,
        tab: u64,
        domain: String,
        now: i64,
        source: Source,
        excerpt: String,
    ) -> u64 {
        let id = self.next;
        self.next += 1;
        self.visits.push(Visit {
            id,
            at: now,
            domain,
            tab,
            source,
            excerpt,
        });
        self.trim(now);
        id
    }
    fn forget_text(&mut self, tab: u64, now: i64) -> bool {
        let mut changed = false;
        self.visits.retain_mut(|v| {
            if v.tab != tab || v.at < now - 600 || v.excerpt.is_empty() {
                return true;
            }
            changed = true;
            v.excerpt.clear();
            v.is_page()
        });
        changed
    }
    fn update(&mut self, change: Change, now: i64) -> Result<(), Error> {
        match change {
            Change::Pause(period) => self.until = period.until(now),
            Change::Resume => self.until = 0,
            Change::Retention(days) if DAYS.contains(&days) => self.days = days,
            Change::Text(text) => {
                self.text = text;
                if !text {
                    for v in &mut self.visits {
                        if v.is_page() {
                            v.excerpt.clear();
                        }
                    }
                }
            }
            Change::Searches(on) => self.searches = on,
            Change::Ocr(on) => self.ocr = on,
            Change::Exclude(value) => {
                let host = domain(&value)?;
                if self.excluded.len() >= 256 {
                    return Err("Remove an exclusion before adding another.");
                }
                if !self.excluded.contains(&host) {
                    self.excluded.push(host.clone());
                }
                self.visits.retain(|v| !covers(&v.domain, &host));
            }
            Change::Allow(host) => self.excluded.retain(|v| v != &host),
            Change::Clear(period) => self.visits.retain(|v| v.at < period.since(now)),
            Change::Remove(id) => self.visits.retain(|v| v.id != id),
            _ => return Err(CHANGED),
        }
        self.trim(now);
        Ok(())
    }
}
impl Timeline {
    pub(super) fn recording(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|a| a.error.is_none() && !a.data.paused())
    }
    pub(super) fn request_is(&self, request: u64) -> bool {
        self.request.as_ref().is_some_and(|r| r.request == request)
    }
    pub(super) fn navigated(&mut self, tab: u64) {
        if self.request.as_ref().is_some_and(|r| r.tab == tab) {
            self.request = None;
        }
    }
}
impl Agents {
    pub(crate) fn local_path(&self, kind: &str, profile: &str) -> Result<PathBuf, Error> {
        Ok(Store::path(
            self.path
                .as_ref()
                .and_then(|p| p.parent())
                .ok_or("No local data directory.")?,
            kind,
            profile,
        ))
    }
    pub(crate) fn history_status(&self, profile: &str) -> Result<Status<'_>, Error> {
        match &self.timeline.open {
            Some(a) if a.profile == profile => Ok(Status::Ready(&a.data, a.bytes, a.error)),
            Some(a) => Ok(Status::Elsewhere(&a.profile)),
            None => Ok(Status::Locked(self.local_path("Timeline", profile)?)),
        }
    }
    pub(crate) fn lock_history(&mut self, cx: &mut Context<Self>) {
        self.end_local_where(|_, scope| scope == super::LocalScope::History, cx);
        if self.timeline.open.is_some() {
            self.timeline = Timeline::default();
            cx.notify();
            cx.refresh_windows();
        }
    }
    pub(crate) fn history_indicator(&self) -> Option<bool> {
        self.timeline
            .open
            .as_ref()
            .map(|_| self.timeline.recording())
    }
    pub(crate) fn open_history(
        &mut self,
        profile: String,
        mut store: Store,
        mut data: History,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.timeline.open.is_some()
            || self.library_profile(self.browser.front_space())? != profile
        {
            return Err(INACTIVE);
        }
        if !DAYS.contains(&data.days) || data.next == u64::MAX {
            return Err("Update the browser to read this timeline.");
        }
        data.trim(Utc::now().timestamp());
        store.save(&data)?;
        let bytes = store.size();
        self.timeline.open = Some(Active {
            profile,
            data,
            bytes,
            generation: 0,
            error: None,
            store: Arc::new(Mutex::new(Writer { store, saved: 0 })),
        });
        self.arm_history(cx);
        cx.notify();
        cx.refresh_windows();
        Ok(())
    }
    pub(crate) fn change_history(
        &mut self,
        space: u64,
        owner: &str,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner {
            return Err(INACTIVE);
        }
        let now = Utc::now().timestamp();
        let active = self
            .timeline
            .open
            .as_mut()
            .filter(|a| a.profile == owner)
            .ok_or(INACTIVE)?;
        match change {
            Change::Lock => self.timeline = Timeline::default(),
            Change::SavePage => return self.capture_context(None, cx),
            Change::Remember(id) => {
                let item = active
                    .data
                    .visits
                    .iter()
                    .find(|v| v.id == id && v.at > now - i64::from(active.data.days) * DAY)
                    .ok_or(CHANGED)?;
                let body = format!("{}\n\n{}", item.label(), item.excerpt);
                let name = format!(
                    "Visits / {} · {}",
                    item.domain,
                    Local
                        .timestamp_opt(item.at, 0)
                        .single()
                        .ok_or(CHANGED)?
                        .format("%b %d %H:%M")
                );
                self.edit_library(
                    space,
                    owner,
                    library::Edit::Save {
                        original: None,
                        kind: library::Kind::Memory,
                        name,
                        body,
                        project: None,
                        memory: String::new(),
                    },
                    cx,
                )?;
                return Ok(());
            }
            change => {
                self.timeline.request = None;
                self.timeline.search = None;
                active.data.update(change, now)?;
                self.persist_history(cx);
            }
        }
        self.end_local_where(
            |p, scope| p == owner && scope == super::LocalScope::History,
            cx,
        );
        cx.notify();
        cx.refresh_windows();
        Ok(())
    }
    fn arm_history(&mut self, cx: &mut Context<Self>) {
        self.timeline.timer = None;
        let Some(active) = &self.timeline.open else {
            return;
        };
        let now = Utc::now().timestamp();
        let until = active.data.until;
        let expired = active
            .data
            .visits
            .first()
            .map(|v| v.at + i64::from(active.data.days) * DAY);
        let resume = (until > 0 && until < i64::MAX).then_some(until);
        let Some(next) = expired.into_iter().chain(resume).min() else {
            return;
        };
        let delay = Duration::from_secs((next - now).max(1) as u64);
        self.timeline.timer = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(delay).await;
            _ = me.update(cx, |me, cx| {
                if let Some(a) = me.timeline.open.as_mut() {
                    a.data.trim(Utc::now().timestamp());
                    me.persist_history(cx);
                    cx.refresh_windows();
                }
            });
        }));
    }
    fn persist_history(&mut self, cx: &mut Context<Self>) {
        let Some(a) = &mut self.timeline.open else {
            return;
        };
        a.generation += 1;
        let generation = a.generation;
        let data = a.data.clone();
        let store = a.store.clone();
        let owner = store.clone();
        let job = cx.background_spawn(async move {
            let mut writer = store.lock().map_err(|_| "History is locked.")?;
            if generation > writer.saved {
                writer.saved = generation;
                writer.store.save(&data)?;
            }
            Ok::<_, Error>(writer.store.size())
        });
        cx.spawn(async move |me, cx| {
            let result = job.await;
            _ = me.update(cx, |me, cx| {
                if let Some(a) = &mut me.timeline.open
                    && Arc::ptr_eq(&a.store, &owner)
                    && generation == a.generation
                {
                    match result {
                        Ok(bytes) => {
                            a.bytes = bytes;
                            a.error = None;
                        }
                        Err(error) => a.error = Some(error),
                    }
                    if a.error.is_some() {
                        cx.refresh_windows();
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        self.arm_history(cx);
        cx.notify();
    }
    pub(super) fn remove_local_history(&mut self, gone: &[String]) {
        for profile in gone {
            if self
                .timeline
                .open
                .as_ref()
                .is_some_and(|a| &a.profile == profile)
            {
                if let Some(a) = self.timeline.open.take()
                    && let Ok(mut writer) = a.store.lock()
                {
                    writer.saved = u64::MAX;
                }
                self.timeline = Timeline::default();
            }
            if let Ok(path) = self.local_path("Timeline", profile) {
                _ = std::fs::remove_file(path);
            }
        }
    }
    fn allowed_history(
        &self,
        tab: u64,
        automatic: bool,
        url: &str,
        cx: &App,
    ) -> Result<String, Error> {
        let active = self.timeline.open.as_ref().ok_or(INACTIVE)?;
        if active.error.is_some()
            || self.typing_in(tab)
            || self.browser.tab_held(tab)
            || self.browser.context_tab(automatic) != Some(tab)
        {
            return Err(SKIP);
        }
        if self.browser.tab(tab, cx).url.as_ref() != url
            || self.library_profile(self.browser.space_of(tab, cx))? != active.profile
        {
            return Err(SKIP);
        }
        self.readable_tab(tab, cx).map_err(|_| SKIP)?;
        let host = site(url)?;
        if !active.data.allows(&host) {
            return Err(SKIP);
        }
        Ok(host)
    }
    pub(super) fn capture_context(
        &mut self,
        event: Option<(u64, &str)>,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let search = event.and_then(|(tab, url)| self.timeline.take_search(tab, url));
        if !self.timeline.recording() {
            return Err(INACTIVE);
        }
        let automatic = event.is_some();
        let tab = self.browser.context_tab(automatic).ok_or(SKIP)?;
        let url = self.browser.tab(tab, cx).url.to_string();
        if event.is_some_and(|(id, expected)| id != tab || expected != url) {
            return Err(SKIP);
        }
        let host = self.allowed_history(tab, automatic, &url, cx)?;
        let reads = self.field_focus();
        let active = self.timeline.open.as_mut().ok_or(INACTIVE)?;
        self.timeline.request = None;
        let now = Utc::now().timestamp();
        if let Some(text) = search
            && active.data.searches
        {
            active.data.add_visit(tab, host, now, Source::Search, text);
        } else {
            let visit = active.data.visit(tab, host, now);
            if active.data.text && reads {
                let request = self.next_request;
                self.next_request += 1;
                self.timeline.request = Some(Read {
                    tab,
                    url,
                    request,
                    automatic,
                    visit,
                });
                self.browser.read_text(tab, request);
            }
        }
        self.persist_history(cx);
        Ok(())
    }
    pub(super) fn finish_context(&mut self, id: u64, text: Option<String>, cx: &mut Context<Self>) {
        let Some(read) = self.timeline.request.take().filter(|r| r.request == id) else {
            return;
        };
        let Some(text) = text else { return };
        if self
            .allowed_history(read.tab, read.automatic, &read.url, cx)
            .is_err()
        {
            return;
        }
        if self.field_focus()
            && let Some(active) = self.timeline.open.as_mut()
            && active.data.text
            && let Some(v) = active.data.visits.iter_mut().find(|v| v.id == read.visit)
        {
            v.excerpt = excerpt(&text);
            self.persist_history(cx);
        }
    }
    pub fn field_focus(&self) -> bool {
        self.browser.field_focus()
    }
    fn typing_in(&self, tab: u64) -> bool {
        self.in_field.contains(&tab) || self.page_fields.contains(&tab)
    }
    pub(super) fn forget_context_text(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.timeline.navigated(tab);
        self.timeline.forget_search(tab);
        if self.timeline.open.as_ref().is_some_and(|a| a.data.ocr) {
            self.timeline.focus += 1;
            cx.notify();
        }
        if let Some(a) = &mut self.timeline.open
            && a.data.forget_text(tab, Utc::now().timestamp())
        {
            self.persist_history(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_and_never_any_path_or_form() {
        for path in [
            "/%6cogin",
            "/sign-in",
            "/#/oauth2",
            "/?code=sample",
            "/?access_token=sample",
            "/%2572eset",
            "/foo&x=login",
            "/#/done?code=sample",
            "/#idToken=sample",
            "/?next=%2Fsign-in",
            "/?flow=login",
            "/#api_key=sample",
            "/?session",
        ] {
            assert!(
                site(&format!("https://example.org{path}")).is_err(),
                "{path}"
            );
        }
        assert_eq!(excerpt("A https://news.org/private/link B"), "A B");
        assert_eq!(excerpt("Authorization: Bearer synthetic"), "");
        assert_eq!(
            excerpt(&format!(
                "Authorization: Bearer synthetic\n{}",
                "example ".repeat(200)
            )),
            ""
        );
        assert!(excerpt(&"ordinary text ".repeat(200)).len() <= 1024);
        assert_eq!(
            site("https://some.example.org/news?q=Bob#secret"),
            Ok("some.example.org".into())
        );
        for value in [
            "chrome://passwords/",
            "https://me:alice@news.org/",
            "https://pay.bank.org/",
            "https://news.org/login",
            "https://news.org/checkout/2",
        ] {
            assert!(site(value).is_err());
        }
        assert_eq!(
            excerpt(
                "The sky is blue\npassword is 123\nuser@example.org 4231012390123456\nIdeas https://x.org/a?token=hello"
            ),
            "The sky is blue Ideas"
        );
    }
    #[test]
    fn summaries_expire_with_their_exact_sources() {
        let mut h = History::default();
        let now = Utc::now().timestamp();
        h.visit(1, "notes.test".into(), now - 10);
        h.visits[0].excerpt = "Blue Skies".into();
        let selected = h.visits.clone();
        assert!(h.reviewed(&selected));
        assert!(selected[0].matches("skies"));
        assert!(
            selected[0]
                .summary_text()
                .ends_with("notes.test\nBlue Skies")
        );
        assert!(!h.reviewed(&[]));
        assert!(!h.reviewed(&vec![selected[0].clone(); 13]));
        h.visits[0].excerpt.clear();
        assert!(!h.reviewed(&selected));
        h.visits = selected.clone();
        h.visits[0].at = now - 8 * DAY;
        assert!(!h.reviewed(&h.visits));
        h.visits = selected.clone();
        h.update(Change::Exclude("notes.test".into()), now).unwrap();
        assert!(!h.reviewed(&selected));
    }
    #[test]
    fn subdomains_timers_and_selective_erasure() {
        let mut h = History::default();
        let now = Utc::now().timestamp();
        for (i, d) in ["a.photos.test", "notphotos.test", "photos.test", "two.test"]
            .into_iter()
            .enumerate()
        {
            h.visit(i as u64, d.into(), now - 1800 + i as i64 * 600);
        }
        h.update(Change::Exclude("PHOTOS.TEST.".into()), now)
            .unwrap();
        assert_eq!(h.visits.len(), 2);
        assert!(h.allows("notphotos.test"));
        assert!(!h.allows("one.photos.test"));
        h.update(Change::Pause(Period::Hour), now).unwrap();
        assert!(!h.allows("two.test"));
        h.update(Change::Resume, now).unwrap();
        h.visits.last_mut().unwrap().excerpt = "old".into();
        assert!(h.forget_text(3, now));
        assert!(h.visits.last().unwrap().excerpt.is_empty());
        h.update(Change::Clear(Period::TenMinutes), now).unwrap();
        assert_eq!(h.visits.len(), 1);
        h.trim(now + 7 * DAY);
        assert!(h.visits.is_empty());
    }
}
