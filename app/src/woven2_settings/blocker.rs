use super::panels::*;
use crate::ad_block::{self, Setup, Unsupported, Verdict};
use crate::{bc_safe, log};
use gpui::{AnyElement, Context, Entity, Render, SharedString, Window, div, prelude::*, px};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

pub const SHOWN_UNSUPPORTED: usize = 12;

const COSMETIC: [&str; 7] = ["##", "#@#", "#?#", "#$#", "#@?#", "#@$#", "#%#"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Running {
    pub lists: Vec<PathBuf>,
    pub cache: Option<PathBuf>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

pub fn engine_used(setup: &Setup, cache: Option<&Path>) {
    let running = Running {
        lists: setup.lists.clone(),
        cache: cache.map(Path::to_path_buf),
    };
    *RUNNING.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(running);
}

fn running() -> Option<Running> {
    RUNNING
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

pub trait Core {
    fn lists(&self) -> String;
    fn lists_locked(&self) -> bool;
    fn set_list(&self, key: &str, on: bool);
    fn filters(&self) -> String;
    fn filters_locked(&self) -> bool;
    fn set_filters(&self, filters: &str);
    fn off_sites(&self, profile: u64) -> String;
    fn turn_on_site(&self, profile: u64, site: &str);
}

pub struct Live;

impl Core for Live {
    fn lists(&self) -> String {
        bc_safe::ad_block_lists()
    }
    fn lists_locked(&self) -> bool {
        bc_safe::ad_block_lists_locked()
    }
    fn set_list(&self, key: &str, on: bool) {
        bc_safe::set_ad_block_list(key, on)
    }
    fn filters(&self) -> String {
        bc_safe::ad_block_filters()
    }
    fn filters_locked(&self) -> bool {
        bc_safe::ad_block_filters_locked()
    }
    fn set_filters(&self, filters: &str) {
        bc_safe::set_ad_block_filters(filters)
    }
    fn off_sites(&self, profile: u64) -> String {
        bc_safe::ad_blocking_off_sites(profile)
    }
    fn turn_on_site(&self, profile: u64, site: &str) {
        bc_safe::ad_blocking_turn_on_site(profile, site)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub key: String,
    pub group: String,
    pub title: String,
    pub on: bool,
}

pub fn parse_lists(text: &str) -> Vec<List> {
    (text.lines())
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            let (key, group, on, title) =
                (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            let on = match on {
                "1" => true,
                "0" => false,
                _ => return None,
            };
            (!key.is_empty()).then(|| List {
                key: key.to_owned(),
                group: group.to_owned(),
                title: match title.trim() {
                    "" => key.to_owned(),
                    title => title.to_owned(),
                },
                on,
            })
        })
        .collect()
}

pub fn group_name(group: &str) -> String {
    let mut letters = group.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "Other".to_owned(),
    }
}

pub fn downloaded(cache: &Path, key: &str) -> PathBuf {
    cache.join("Lists").join(format!("{key}.txt"))
}

pub fn age(updated: SystemTime, now: SystemTime) -> String {
    let days = now
        .duration_since(updated)
        .unwrap_or(Duration::ZERO)
        .as_secs()
        / 86_400;
    match days {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        days => format!("{days} days ago"),
    }
}

pub fn list_state(
    list: &List,
    running: Option<&Running>,
    updated: Option<SystemTime>,
    now: SystemTime,
) -> String {
    if !list.on {
        return "Off".to_owned();
    }
    let Some(cache) = running.and_then(|running| running.cache.as_deref()) else {
        return "On".to_owned();
    };
    let file = downloaded(cache, &list.key);
    let in_use = running.is_some_and(|running| running.lists.contains(&file));
    match (updated, in_use) {
        (Some(updated), true) => format!("On · update downloaded {}", age(updated, now)),
        (Some(updated), false) => format!(
            "On · update downloaded {}, not loaded yet",
            age(updated, now)
        ),
        (None, _) => "On · no update downloaded yet".to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Locked,
    Unknown,
    Unchanged,
    NotKept,
    Unsupported(Vec<Unsupported>),
}

impl Refusal {
    pub fn words(&self, what: &str) -> String {
        match self {
            Refusal::Locked => format!("Your organization manages {what}."),
            Refusal::Unknown => format!(
                "{} doesn’t know {what} any more. Nothing changed.",
                env!("PRODUCT_TITLE")
            ),
            Refusal::Unchanged => "Nothing to change.".to_owned(),
            Refusal::NotKept => format!(
                "{} couldn’t change {what}, so it put back what was there.",
                env!("PRODUCT_TITLE")
            ),
            Refusal::Unsupported(lines) => format!(
                "Not saved: {} {} can’t be read. Your filters are unchanged.",
                lines.len(),
                match lines.len() {
                    1 => "line",
                    _ => "lines",
                }
            ),
        }
    }
}

pub fn set_list(core: &dyn Core, key: &str, on: bool) -> Result<bool, Refusal> {
    if core.lists_locked() {
        return Err(Refusal::Locked);
    }
    let find = || {
        parse_lists(&core.lists())
            .into_iter()
            .find(|list| list.key == key)
    };
    let before = find().ok_or(Refusal::Unknown)?;
    if before.on == on {
        return Err(Refusal::Unchanged);
    }
    core.set_list(key, on);
    if find().is_some_and(|after| after.on == on) {
        return Ok(before.on);
    }
    core.set_list(key, before.on);
    Err(Refusal::NotKept)
}

pub fn tidy(filters: &str) -> String {
    (filters.lines().map(str::trim_end))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

pub fn save_filters(core: &dyn Core, typed: &str) -> Result<String, Refusal> {
    if core.filters_locked() {
        return Err(Refusal::Locked);
    }
    let wanted = tidy(typed);
    let previous = core.filters();
    if wanted == previous {
        return Err(Refusal::Unchanged);
    }
    let unsupported = ad_block::unsupported(&wanted);
    if !unsupported.is_empty() {
        return Err(Refusal::Unsupported(unsupported));
    }
    put_filters(core, &wanted, &previous).map(|()| previous)
}

pub fn put_filters(core: &dyn Core, wanted: &str, previous: &str) -> Result<(), Refusal> {
    if core.filters_locked() {
        return Err(Refusal::Locked);
    }
    core.set_filters(wanted);
    if core.filters() == wanted {
        return Ok(());
    }
    core.set_filters(previous);
    Err(Refusal::NotKept)
}

pub fn gone_lines(previous: &str, kept: &str) -> Vec<String> {
    (previous.lines().map(str::trim))
        .filter(|line| !line.is_empty() && !kept.lines().any(|each| each.trim() == *line))
        .map(str::to_owned)
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    pub profile: u64,
    pub profile_name: String,
    pub site: String,
}

pub fn exceptions(core: &dyn Core, profiles: &[(u64, String)]) -> Vec<Exception> {
    (profiles.iter())
        .flat_map(|(profile, name)| {
            (core.off_sites(*profile).lines().map(str::trim))
                .filter(|site| !site.is_empty())
                .map(|site| Exception {
                    profile: *profile,
                    profile_name: name.clone(),
                    site: site.to_owned(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

pub fn restore_site(core: &dyn Core, exception: &Exception) -> Result<(), Refusal> {
    let listed =
        || (core.off_sites(exception.profile).lines()).any(|site| site.trim() == exception.site);
    if !listed() {
        return Err(Refusal::Unchanged);
    }
    core.turn_on_site(exception.profile, &exception.site);
    match listed() {
        true => Err(Refusal::NotKept),
        false => Ok(()),
    }
}

pub fn clear_engine_cache(cache: &Path) -> std::io::Result<usize> {
    if std::fs::symlink_metadata(cache).is_ok_and(|meta| !meta.is_dir()) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let entries = match std::fs::read_dir(cache) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut removed = 0;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if ad_block::is_engine_cache_file(&name) && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Script,
    Image,
    Xhr,
    Stylesheet,
    Subdocument,
    Document,
    Popup,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Script,
        Kind::Image,
        Kind::Xhr,
        Kind::Stylesheet,
        Kind::Subdocument,
        Kind::Document,
        Kind::Popup,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Kind::Script => "script",
            Kind::Image => "image",
            Kind::Xhr => "xhr",
            Kind::Stylesheet => "stylesheet",
            Kind::Subdocument => "subdocument",
            Kind::Document => "document",
            Kind::Popup => "popup",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Script => "Script",
            Kind::Image => "Image",
            Kind::Xhr => "Fetch",
            Kind::Stylesheet => "Stylesheet",
            Kind::Subdocument => "Frame",
            Kind::Document => "Page",
            Kind::Popup => "Pop-up",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tested {
    Blocks,
    Allows,
    Redirects(String),
    Rewrites(String),
    AtResponse,
    Hides(Vec<String>),
    HidesNothing,
}

impl Tested {
    pub fn words(&self) -> String {
        match self {
            Tested::Blocks => "Blocks this request.".to_owned(),
            Tested::Allows => "Doesn’t block this request.".to_owned(),
            Tested::Redirects(to) => format!("Answers this request with a stand-in: {to}"),
            Tested::Rewrites(to) => format!("Rewrites the address to {to}"),
            Tested::AtResponse => "Decides when the response arrives, from its headers or address.".to_owned(),
            Tested::Hides(selectors) => format!("Hides {} on this page.", selectors.join(", ")),
            Tested::HidesNothing => "Hides nothing on this page by address. Rules for classes or IDs, like ##.ad, apply only when the page has those elements.".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestRefusal {
    NoRule,
    OneRule,
    Comment,
    Unsupported(Unsupported),
    Address,
    Page,
}

impl TestRefusal {
    pub fn words(&self) -> String {
        match self {
            TestRefusal::NoRule => "Type a rule to test.".to_owned(),
            TestRefusal::OneRule => "Test one rule at a time.".to_owned(),
            TestRefusal::Comment => "That line is a comment, so it has no effect.".to_owned(),
            TestRefusal::Unsupported(line) => format!(
                concat!(env!("PRODUCT_TITLE"), " can’t read this rule: {}."),
                line.why
            ),
            TestRefusal::Address => "Type a full http or https address to test.".to_owned(),
            TestRefusal::Page => {
                "The page address must be a full http or https address.".to_owned()
            }
        }
    }
}

fn web_address(typed: &str) -> Option<String> {
    let url = url::Url::parse(typed.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host().is_some()).then(|| url.to_string())
}

pub fn test_rule(rule: &str, address: &str, page: &str, kind: Kind) -> Result<Tested, TestRefusal> {
    let mut rules = rule.lines().map(str::trim).filter(|line| !line.is_empty());
    let rule = rules.next().ok_or(TestRefusal::NoRule)?;
    if rules.next().is_some() {
        return Err(TestRefusal::OneRule);
    }
    let address = web_address(address).ok_or(TestRefusal::Address)?;
    let page = match page.trim() {
        "" => address.clone(),
        page => web_address(page).ok_or(TestRefusal::Page)?,
    };
    if is_comment(rule) {
        return Err(TestRefusal::Comment);
    }
    if let Some(line) = ad_block::unsupported(rule).into_iter().next() {
        return Err(TestRefusal::Unsupported(line));
    }
    let engine = ad_block::compile(&Setup {
        filters: rule.to_owned(),
        ..Setup::default()
    });
    if COSMETIC.iter().any(|at| rule.contains(at)) {
        let shown: serde_json::Value =
            serde_json::from_str(&ad_block::page(&engine, &page)).unwrap_or_default();
        let hidden: Vec<String> = (shown["hide"].as_array().into_iter().flatten())
            .filter_map(|selector| selector.as_str().map(str::to_owned))
            .collect();
        return Ok(match hidden.is_empty() {
            true => Tested::HidesNothing,
            false => Tested::Hides(hidden),
        });
    }
    Ok(
        match ad_block::check(&engine, &address, &page, kind.word()) {
            Verdict::Allow => Tested::Allows,
            Verdict::Block => Tested::Blocks,
            Verdict::Redirect(to) => Tested::Redirects(to),
            Verdict::Rewrite(to) => Tested::Rewrites(to),
            Verdict::AtResponse(_) => Tested::AtResponse,
        },
    )
}

fn is_comment(rule: &str) -> bool {
    rule.starts_with('!')
        || rule.starts_with("[Adblock")
        || (rule.starts_with('#') && rule[1..].starts_with(char::is_whitespace))
}

#[derive(Default)]
struct Snapshot {
    blocking: bool,
    running: Option<Running>,
    lists: Vec<(List, String)>,
    lists_locked: bool,
    filters: String,
    filters_locked: bool,
    exceptions: Vec<Exception>,
    profiles: usize,
}

impl Snapshot {
    fn read(core: &dyn Core) -> Self {
        let running = running();
        let profiles = super::profile_ids();
        let now = SystemTime::now();
        let cache = running.as_ref().and_then(|running| running.cache.clone());
        let lists = (parse_lists(&core.lists()).into_iter())
            .map(|list| {
                let updated = (list.on.then_some(cache.as_deref()).flatten())
                    .and_then(|cache| std::fs::metadata(downloaded(cache, &list.key)).ok())
                    .and_then(|meta| meta.modified().ok());
                let state = list_state(&list, running.as_ref(), updated, now);
                (list, state)
            })
            .collect();
        Self {
            blocking: bc_safe::ad_blocking(),
            running,
            lists,
            lists_locked: core.lists_locked(),
            filters: core.filters(),
            filters_locked: core.filters_locked(),
            exceptions: exceptions(core, &profiles),
            profiles: profiles.len(),
        }
    }
}

enum Undo {
    List(String, bool),
    Filters(String),
}

pub(super) struct Blocker {
    shown: Snapshot,
    undo: Option<Undo>,
    lists_status: Option<String>,
    filters_status: Option<String>,
    sites_status: Option<String>,
    cache_status: Option<String>,
    filters: Entity<TextInput>,
    checked: String,
    draft_unsupported: Vec<Unsupported>,
    refill: Option<String>,
    rule: Entity<TextInput>,
    address: Entity<TextInput>,
    page: Entity<TextInput>,
    kind: Kind,
    tested: Option<String>,
}

impl Blocker {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let shown = Snapshot::default();
        let filters = cx.new(|cx| {
            TextInput::new("One rule per line. Shift-Return adds a line.", cx)
                .spoken("My filters")
                .multi_line(8)
                .with_draft(shown.filters.clone().into())
        });
        cx.observe(&filters, |me, filters, cx| {
            let text = filters.read(cx).text().to_owned();
            if text != me.checked {
                me.draft_unsupported = ad_block::unsupported(&text);
                me.checked = text;
                cx.notify();
            }
        })
        .detach();
        let rule = input(
            cx,
            "Rule",
            "A rule, e.g. ||ads.example^ or example.com##.banner",
        );
        let address = input(cx, "Address to test", "https://ads.example/script.js");
        let page = input(
            cx,
            "Page it loads on",
            "Optional page, e.g. https://news.example/",
        );
        for field in [&rule, &address, &page] {
            let mut last = String::new();
            cx.observe(field, move |me, field, cx| {
                let text = field.read(cx).text();
                if text != last {
                    last = text.to_owned();
                    me.tested = None;
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            checked: shown.filters.clone(),
            draft_unsupported: ad_block::unsupported(&shown.filters),
            shown,
            undo: None,
            lists_status: None,
            filters_status: None,
            sites_status: None,
            cache_status: None,
            filters,
            refill: None,
            rule,
            address,
            page,
            kind: Kind::Script,
            tested: None,
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let fresh = Snapshot::read(&Live);
        let draft = self.filters.read(cx);
        if fresh.filters != self.shown.filters {
            if draft.composing() || tidy(draft.text()) != self.shown.filters {
                self.filters_status = Some("The saved filters changed. Revert to load them or save your draft to replace them.".into());
            } else {
                self.refill = Some(fresh.filters.clone());
            }
            if matches!(self.undo, Some(Undo::Filters(_))) {
                self.undo = None;
            }
        }
        if let Some(Undo::List(key, was)) = &self.undo
            && !fresh
                .lists
                .iter()
                .any(|(list, _)| &list.key == key && list.on != *was)
        {
            self.undo = None;
            self.lists_status = None;
        }
        self.shown = fresh;
        cx.notify();
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.undo = None;
        self.lists_status = None;
        self.filters_status = None;
        self.sites_status = None;
        self.cache_status = None;
        self.tested = None;
        self.shown = Snapshot::read(&Live);
        self.refill = Some(self.shown.filters.clone());
        cx.notify();
    }

    fn turn_list(&mut self, key: String, on: bool, cx: &mut Context<Self>) {
        let title = (self.shown.lists.iter())
            .find(|(list, _)| list.key == key)
            .map_or_else(|| key.clone(), |(list, _)| list.title.clone());
        self.lists_status = Some(match set_list(&Live, &key, on) {
            Ok(was) => {
                log!(
                    "browser: ad block list {key} {}",
                    if on { "on" } else { "off" }
                );
                self.undo = Some(Undo::List(key, was));
                format!("{title} is {}.", if on { "on" } else { "off" })
            }
            Err(refusal) => refusal.words(&title),
        });
        self.reload(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.filters.read(cx).composing() {
            return;
        }
        let typed = self.filters.read(cx).text().to_owned();
        let saved = save_filters(&Live, &typed);
        self.filters_status = Some(match &saved {
            Ok(previous) => {
                forget_hidden(previous, &tidy(&typed));
                log!("browser: ad block filters saved from settings");
                "Saved. Pages use your filters from their next load.".to_owned()
            }
            Err(refusal) => refusal.words("your filters"),
        });
        match saved {
            Ok(previous) => {
                self.shown.filters = tidy(&typed);
                self.refill = Some(self.shown.filters.clone());
                self.undo = Some(Undo::Filters(previous));
                cx.notify();
            }
            Err(Refusal::Unsupported(_)) => cx.notify(),
            Err(_) => self.reload(cx),
        }
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(undo) = self.undo.take() else {
            return;
        };
        match undo {
            Undo::List(key, on) => {
                self.lists_status = Some(match set_list(&Live, &key, on) {
                    Ok(_) => "Put back.".to_owned(),
                    Err(refusal) => refusal.words("that list"),
                });
            }
            Undo::Filters(previous) => {
                let current = Live.filters();
                if current != self.shown.filters {
                    self.reload(cx);
                    self.filters_status =
                        Some("The filters changed elsewhere. Undo was cancelled.".into());
                    return;
                }
                self.filters_status = Some(match put_filters(&Live, &previous, &current) {
                    Ok(()) => {
                        forget_hidden(&current, &previous);
                        "Put back your previous filters.".to_owned()
                    }
                    Err(refusal) => refusal.words("your filters"),
                });
            }
        }
        self.reload(cx);
    }

    fn restore(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(exception) = self.shown.exceptions.get(at).cloned() else {
            return;
        };
        self.sites_status = Some(match restore_site(&Live, &exception) {
            Ok(()) => {
                log!("browser: ad blocking back on for a site");
                format!(
                    "Blocking is back on for {}. Reload its tabs to see it.",
                    exception.site
                )
            }
            Err(refusal) => refusal.words(&exception.site),
        });
        self.reload(cx);
    }

    fn clear_cache(&mut self, cx: &mut Context<Self>) {
        let Some(cache) = self
            .shown
            .running
            .as_ref()
            .and_then(|running| running.cache.clone())
        else {
            return;
        };
        self.cache_status = Some(match clear_engine_cache(&cache) {
            Ok(0) => "There was no cached engine to remove.".to_owned(),
            Ok(removed) => {
                log!("browser: ad block engine cache cleared ({removed} files)");
                concat!("Removed the cached engine. Blocking keeps running now, and ", env!("PRODUCT_TITLE"), " rebuilds the cache from your lists the next time it loads them. Lists, your filters and site exceptions are unchanged.").to_owned()
            }
            Err(error) => {
                log!("browser: ad block engine cache not cleared: {error}");
                concat!(
                    env!("PRODUCT_TITLE"),
                    " couldn’t remove the cached engine. Nothing else changed."
                )
                .to_owned()
            }
        });
        cx.notify();
    }

    fn run_test(&mut self, cx: &mut Context<Self>) {
        if [&self.rule, &self.address, &self.page]
            .iter()
            .any(|field| field.read(cx).composing())
        {
            return;
        }
        let (rule, address, page) = (
            self.rule.read(cx).text().to_owned(),
            self.address.read(cx).text().to_owned(),
            self.page.read(cx).text().to_owned(),
        );
        self.tested = Some(match test_rule(&rule, &address, &page, self.kind) {
            Ok(tested) => tested.words(),
            Err(refusal) => refusal.words(),
        });
        cx.notify();
    }

    fn status_line(
        t: &'static Theme,
        status: &Option<String>,
        undo: Option<AnyElement>,
    ) -> Option<gpui::Div> {
        (status.is_some() || undo.is_some()).then(|| {
            line()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .children(status.clone().map(|status| note(t, status))),
                )
                .children(undo)
        })
    }

    fn undo_button(
        &self,
        t: &'static Theme,
        lists: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, shown) = match (&self.undo, lists) {
            (Some(Undo::List(..)), true) => ("blocker-lists-undo", true),
            (Some(Undo::Filters(_)), false) => {
                let draft = self.filters.read(cx);
                (
                    "blocker-filters-undo",
                    !draft.composing() && tidy(draft.text()) == self.shown.filters,
                )
            }
            _ => ("", false),
        };
        shown.then(|| {
            button(id, t, "Undo", Weight::Quiet)
                .on_press(cx.listener(|me, _, _, cx| me.undo(cx)))
                .into_any_element()
        })
    }

    fn engine(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = &self.shown;
        let on = shown.lists.iter().filter(|(list, _)| list.on).count();
        let summary = match (shown.blocking, &shown.running) {
            (false, _) => "Blocking is off. Turn on Block ads and trackers in Privacy to use these lists and filters.".to_owned(),
            (true, Some(running)) => format!(
                concat!(env!("PRODUCT_TITLE"), "’s built-in blocker is running with {} of {} lists loaded."),
                running.lists.len(),
                on
            ),
            (true, None) => "Blocking is on. The built-in blocker hasn’t loaded lists in this session.".to_owned(),
        };
        let cache = shown
            .running
            .as_ref()
            .is_some_and(|running| running.cache.is_some());
        panel(t)
            .child(line().child(heading("Status")).children(cache.then(|| {
                button("blocker-reset-cache", t, "Reset engine cache", Weight::Quiet)
                    .on_press(cx.listener(|me, _, _, cx| me.clear_cache(cx)))
            })))
            .child(note(t, summary))
            .children(cache.then(|| {
                note(t, concat!("Resetting removes only the compiled rules ", env!("PRODUCT_TITLE"), " keeps to start quickly. It leaves lists, your filters and site exceptions alone."))
            }))
            .children(Self::status_line(t, &self.cache_status, None))
            .into_any_element()
    }

    fn sites(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let exceptions = &self.shown.exceptions;
        let mut body = panel(t)
            .child(line().child(heading("Sites that show ads")))
            .child(note(t, match exceptions.is_empty() {
                true => "No site exceptions. You can turn blocking off for a site from its address bar menu.",
                false => "Blocking is off on these sites. Each profile keeps its own list.",
            }));
        for (at, exception) in exceptions.iter().enumerate() {
            let mut row = ruled(t).child(title(exception.site.clone()));
            if self.shown.profiles > 1 {
                row = row.child(note(t, exception.profile_name.clone()));
            }
            body = body.child(
                row.child(
                    button(
                        ("blocker-site-restore", at),
                        t,
                        "Turn Blocking On",
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| me.restore(at, cx))),
                ),
            );
        }
        body.children(Self::status_line(t, &self.sites_status, None))
            .into_any_element()
    }

    fn lists(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = &self.shown;
        let locked = shown.lists_locked;
        let mut body = panel(t)
            .child(line().child(heading("Filter lists")))
            .child(note(
                t,
                match locked {
                    true => "Your organization manages which lists are on.",
                    false => concat!(
                        "Lists from uBlock Origin’s catalog. ",
                        env!("PRODUCT_TITLE"),
                        " downloads updates for lists that are on."
                    ),
                },
            ));
        let mut group = None;
        for (list, state) in &shown.lists {
            if group != Some(&list.group) {
                group = Some(&list.group);
                body = body.child(div().pt(px(4.)).child(note(t, group_name(&list.group))));
            }
            let key = list.key.clone();
            let id = SharedString::from(format!("blocker-list-{key}"));
            let toggle = woven_ui::skin::switch(id.clone(), list.on, t.ink, move |on, progress| {
                woven_ui::settings::toggle(t, on, progress)
            })
            .disabled(locked)
            .on_change(cx.listener(move |me, on: &bool, _, cx| {
                cx.stop_propagation();
                me.turn_list(key.clone(), *on, cx)
            }));
            body = body.child(
                ruled(t)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(title(list.title.clone()))
                            .child(note(t, format!("{} · {}", list.key, state))),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .children(woven_ui::probe::track(id, list.title.clone()))
                            .child(toggle),
                    ),
            );
        }
        if shown.lists.is_empty() {
            body = body.child(note(
                t,
                concat!(
                    env!("PRODUCT_TITLE"),
                    " couldn’t read its list catalog in this session."
                ),
            ));
        }
        let undo = self.undo_button(t, true, cx);
        body.children(Self::status_line(t, &self.lists_status, undo))
            .into_any_element()
    }

    fn my_filters(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let shown = &self.shown;
        let mut body = panel(t).child(line().child(heading("My filters")));
        if shown.filters_locked {
            body = body.child(note(t, "Your organization manages these filters."));
            for line_text in shown.filters.lines().filter(|line| !line.trim().is_empty()) {
                body = body.child(note(t, line_text.to_owned()));
            }
            return body.into_any_element();
        }
        let draft = self.filters.read(cx).text();
        let changed = tidy(draft) != shown.filters;
        body = body
            .child(note(t, concat!("Your own rules, in uBlock Origin syntax. ", env!("PRODUCT_TITLE"), " checks every line before saving and keeps your filters as they were if any line can’t be read.")))
            .child(field(t, "blocker-filters-field", "My filters", &self.filters))
            .child(
                line()
                    .justify_end()
                    .child(
                        button("blocker-filters-revert", t, "Revert", Weight::Plain)
                            .disabled(!changed)
                            .on_press(cx.listener(|me, _, _, cx| {
                                me.refill = Some(me.shown.filters.clone());
                                me.filters_status = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        button("blocker-filters-save", t, "Save", Weight::Quiet)
                            .disabled(!changed)
                            .on_press(cx.listener(|me, _, _, cx| me.save(cx))),
                    ),
            );
        let unsupported = &self.draft_unsupported;
        if !unsupported.is_empty() {
            body = body.child(note(
                t,
                format!(
                    "{} {} can’t be read:",
                    unsupported.len(),
                    match unsupported.len() {
                        1 => "line",
                        _ => "lines",
                    }
                ),
            ));
            for line_shown in unsupported.iter().take(SHOWN_UNSUPPORTED) {
                body = body.child(
                    div()
                        .id(SharedString::from(format!(
                            "blocker-unsupported-{}",
                            line_shown.line
                        )))
                        .children(woven_ui::probe::track(
                            format!("blocker-unsupported-{}", line_shown.line),
                            "Unsupported filter line",
                        ))
                        .relative()
                        .child(note(
                            t,
                            format!(
                                "Line {}: {} — {}",
                                line_shown.line, line_shown.text, line_shown.why
                            ),
                        )),
                );
            }
            if unsupported.len() > SHOWN_UNSUPPORTED {
                body = body.child(note(
                    t,
                    format!("And {} more.", unsupported.len() - SHOWN_UNSUPPORTED),
                ));
            }
        }
        let undo = self.undo_button(t, false, cx);
        body.children(Self::status_line(t, &self.filters_status, undo))
            .into_any_element()
    }

    fn tester(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut kinds = line().flex_wrap().gap(px(5.));
        for kind in Kind::ALL {
            let weight = match kind == self.kind {
                true => Weight::Quiet,
                false => Weight::Plain,
            };
            let id = SharedString::from(format!("blocker-test-kind-{}", kind.word()));
            kinds = kinds.child(button(id, t, kind.label(), weight).on_press(cx.listener(
                move |me, _, _, cx| {
                    me.kind = kind;
                    me.tested = None;
                    cx.notify();
                },
            )));
        }
        panel(t)
            .child(line().child(heading("Test a rule")))
            .child(note(t, "Checks one rule on its own, without your lists or filters. Nothing is saved and no page is loaded."))
            .child(field(t, "blocker-test-rule", "Rule", &self.rule))
            .child(field(t, "blocker-test-address", "Address to test", &self.address))
            .child(field(t, "blocker-test-page", "Page it loads on", &self.page))
            .child(kinds)
            .child(
                line()
                    .child(div().flex_1().min_w_0().children(self.tested.clone().map(|tested| {
                        div()
                            .id("blocker-test-result")
                            .relative()
                            .children(woven_ui::probe::track("blocker-test-result", "Rule test result"))
                            .child(note(t, tested))
                    })))
                    .child(
                        button("blocker-test-run", t, "Test", Weight::Quiet)
                            .on_press(cx.listener(|me, _, _, cx| me.run_test(cx))),
                    ),
            )
            .into_any_element()
    }
}

fn forget_hidden(previous: &str, kept: &str) {
    for line in gone_lines(previous, kept) {
        for (profile, site) in ad_block::picked::with(|hidden| hidden.forget(&line)) {
            ad_block::picked::show(profile, &site);
        }
    }
}

impl Render for Blocker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(text) = self.refill.take() {
            fill(&self.filters, &text, window, cx);
            self.draft_unsupported = ad_block::unsupported(&text);
            self.checked = text;
        }
        let t = theme(window, cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(10.))
            .child(self.engine(t, cx))
            .child(self.sites(t, cx))
            .child(self.lists(t, cx))
            .child(self.my_filters(t, cx))
            .child(self.tester(t, cx))
    }
}

#[cfg(test)]
mod tests;
