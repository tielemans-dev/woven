use std::time::Instant;
use std::{rc::Rc, sync::Arc};

use gpui::{
    Context, Entity, Focusable, Image, ListAlignment, ListState, SharedString, Subscription,
    Window, prelude::*, px,
};

use super::{Command, Edit, Shell, What, spring_to};
use crate::agents::task::ArchivedTask;
use crate::text_input::TextInput;

pub(super) const LIBRARY_RESPONSE: f32 = 0.245;
pub(super) const LIBRARY_DAMPING: f32 = 0.92;
const SIDEBAR_FADE_OUT: f32 = 0.033;
const SIDEBAR_FADE_IN_DELAY: f32 = 0.08;
const SIDEBAR_FADE_IN: f32 = 0.13;
const RECEDE_SPAN: f32 = 0.48;
const LIBRARY_BAND: f32 = 80.;
const LIBRARY_BAND_STIFFNESS: f32 = 0.25;
const LIBRARY_REST_SLACK: f32 = 0.25;

use crate::tokens::shell::library::CARD_GAP;
use crate::tokens::shell::library::CARD_WIDTH;
use crate::tokens::shell::library::COLUMN_WIDTH;
pub(super) use crate::tokens::shell::library::LIBRARY_BACK_INSET;
use crate::tokens::shell::library::PLUS_AFTER;
use crate::tokens::shell::library::PLUS_GAP;
use crate::tokens::shell::library::PLUS_SIZE;
use crate::tokens::shell::library::SPACES_LEFT;
use crate::tokens::shell::library::SPACES_PAGE;

use crate::tokens::shell::library::ARCHIVE_LEAST;
use crate::tokens::shell::library::ARCHIVE_WIDTH;
use crate::tokens::shell::library::PAGE_LEAST;
const MEDIA_COLUMNS: usize = 3;

pub(super) fn list_width(window: f32) -> f32 {
    (window - PAGE_LEAST - COLUMN_WIDTH).clamp(ARCHIVE_LEAST, ARCHIVE_WIDTH)
}
const ARCHIVE_OVERDRAW: f32 = 300.;
use crate::tokens::shell::library::BUTTON_PROGRESS_WIDTH;

const HEADINGS: [&str; 2] = ["Today", "Yesterday"];
const NOW: &str = "Now";

fn contains_folded(text: &str, folded_query: &str) -> bool {
    if folded_query.is_empty() {
        return true;
    }
    if folded_query.is_ascii() {
        let needle = folded_query.as_bytes();
        return text
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle));
    }
    text.to_lowercase().contains(folded_query)
}

fn comes_now(download: &Download) -> bool {
    download.held
        || matches!(
            download.state,
            DownloadState::Running | DownloadState::Paused
        )
}

#[derive(Clone)]
pub struct Archived {
    pub id: u64,
    pub url: SharedString,
    pub title: SharedString,
    pub archived: f64,
    pub little: bool,
    pub space: u64,
    pub profile: u64,
}

mod board_list;
mod history_list;
pub mod journal;
pub(super) mod keys;
use history_list::History;
pub use history_list::Visited;

#[derive(Clone)]
pub struct FilePreview {
    pub image: Arc<Image>,
    pub width: f32,
    pub height: f32,
    pub photo: bool,
}

#[derive(Clone)]
pub struct Captured {
    pub path: SharedString,
    pub name: SharedString,
    pub saved: f64,
}

pub(super) fn is_video(name: &str) -> Option<bool> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "heic" | "heif" | "bmp" | "tif"
        | "tiff" | "svg" => Some(false),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "ogv" => Some(true),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum DownloadState {
    Running,
    Paused,
    Done,
    Cancelled,
    Failed,
}

impl DownloadState {
    fn name(self) -> &'static str {
        match self {
            DownloadState::Running => "running",
            DownloadState::Paused => "paused",
            DownloadState::Done => "done",
            DownloadState::Cancelled => "cancelled",
            DownloadState::Failed => "failed",
        }
    }
}

#[derive(Clone)]
pub struct Download {
    pub id: u64,
    pub name: SharedString,
    pub url: SharedString,
    pub path: SharedString,
    pub received: i64,
    pub total: i64,
    pub state: DownloadState,
    pub open_when_done: bool,
    pub held: bool,
    pub started: f64,
    pub profile: u64,
    pub private: bool,
    pub removed: bool,
}

impl Download {
    pub fn has_file(&self) -> bool {
        self.state == DownloadState::Done && !self.removed && !self.path.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DownloadAction {
    Open,
    Show,
    Pause,
    Resume,
    Cancel,
    Remove,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Section {
    Media,
    Downloads,
    Spaces,
    Archive,
    Agents,
    Boosts,
    Boards,
}

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::Media => "media",
            Section::Downloads => "downloads",
            Section::Spaces => "spaces",
            Section::Archive => "archive",
            Section::Agents => "agents",
            Section::Boosts => "boosts",
            Section::Boards => "boards",
        }
    }
}

pub(super) struct Library {
    search: Entity<TextInput>,
    cards: gpui::FocusHandle,
    keyed_card: Option<u64>,
    cards_seen: Vec<u64>,
    keyed_row: Option<(usize, usize)>,
    query: String,
    items: Vec<Item>,
    list: ListState,
    history: History,
    named: bool,
    starts: [f64; 4],
    logged: Option<String>,
    opened: Option<String>,
    sites: Vec<(String, Option<bool>)>,
    drawn: crate::settings_rows::Drawn,
    _search: Subscription,
}

fn rekeyed(library: &Library, items: &[Item]) -> Option<(usize, usize)> {
    let (line, column) = library.keyed_row?;
    let item = library.items.get(line)?;
    if let Some(at) = items.iter().position(|each| each == item) {
        return Some((at, column));
    }
    let rows = |items: &[Item]| -> Vec<Item> {
        let rings = |each: &&Item| {
            *each == item
                || !matches!(
                    each,
                    Item::Heading(_) | Item::Day(_) | Item::Clear | Item::PastSite(_)
                )
        };
        items.iter().filter(rings).copied().collect()
    };
    let took = crate::list_keys::took_place(item, &rows(&library.items), &rows(items))?;
    let at = items.iter().position(|each| *each == took)?;
    let column = match took {
        Item::Media(tiles) => tiles.iter().position(Option::is_some)?,
        _ => 0,
    };
    Some((at, column))
}

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Heading(&'static str),
    Day(chrono::NaiveDate),
    Tab(usize),
    Visit(usize),
    Task(usize),
    Past(usize),
    Clear,
    PastHead(usize),
    PastSite(usize),
    PastStep(usize, usize),
    Boost(usize),
    Board(usize),
    Download(usize),
    Media([Option<Medium>; MEDIA_COLUMNS]),
}

#[derive(Clone, Copy, PartialEq)]
enum Medium {
    Capture(usize),
    Download(usize),
}

impl Shell {
    pub fn set_archive(&mut self, archive: Vec<Archived>, cx: &mut Context<Self>) {
        self.archive_by_url.clear();
        for tab in &archive {
            self.archive_by_url
                .entry(tab.url.clone())
                .or_insert((tab.id, tab.archived));
        }
        self.archive = archive;
        let archive_by_url = &self.archive_by_url;
        let visited = self.library.as_ref().map(|library| &library.history.pages);
        self.page_favicons.retain(|url, _| {
            archive_by_url.contains_key(url)
                || visited.is_some_and(|pages| pages.iter().any(|visit| visit.page.url == *url))
        });
        if self.section == Section::Archive {
            self.filter(true, cx);
        }
    }

    pub fn set_archived_tasks(&mut self, mut tasks: Vec<ArchivedTask>, cx: &mut Context<Self>) {
        if self.one_space() {
            tasks.clear();
        }
        if tasks == self.archived_tasks {
            return;
        }
        self.archived_tasks = tasks;
        if self.section == Section::Archive {
            self.filter(true, cx);
        }
    }

    pub fn set_past_stand_ins(
        &mut self,
        mut titles: Vec<(String, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        if self.one_space() {
            titles.clear();
        }
        if titles == self.past_stand_ins {
            return;
        }
        self.past_stand_ins = titles;
        if self.section == Section::Agents {
            self.filter(true, cx);
        }
    }

    pub(super) fn lists_download(&self, download: &Download) -> bool {
        match self.private {
            true => download.private && Some(download.profile) == self.private_profile(),
            false => !download.private,
        }
    }

    pub(super) fn private_profile(&self) -> Option<u64> {
        self.private
            .then(|| self.spaces.first().map(|space| space.profile))
            .flatten()
    }

    pub(super) fn has_section(&self, section: Section) -> bool {
        if section == Section::Boosts && crate::boosts::with(|boosts| boosts.all_off()) {
            return false;
        }
        !self.private || matches!(section, Section::Media | Section::Downloads)
    }

    pub(super) fn opening_section(&self) -> Section {
        match self.has_section(self.section) {
            true => self.section,
            false => Section::Downloads,
        }
    }

    pub fn set_downloads(&mut self, downloads: Vec<Download>, cx: &mut Context<Self>) {
        let downloads: Vec<Download> = downloads
            .into_iter()
            .filter(|download| self.lists_download(download))
            .collect();
        for download in &downloads {
            let before = self.downloads.iter().find(|each| each.id == download.id);
            if before.is_none_or(|before| before.state != download.state) {
                let state = download.state.name();
                log!(
                    "browser: download {} {state} {}",
                    download.id,
                    download.name
                );
            }
        }
        if downloads.len() != self.downloads.len() {
            log!("browser: downloads {}", downloads.len());
        }
        self.download_icons
            .retain(|id, _| downloads.iter().any(|each| each.id == *id));
        let bar = bar_drawn(&self.downloads);
        let flying = self.flight.as_ref().map(|flight| flight.id);
        self.fly_new_download(&downloads, cx);
        self.downloads = downloads;
        if matches!(self.section, Section::Downloads | Section::Media) {
            self.filter(true, cx);
        }
        let listed = self.library.is_some() && self.section == Section::Downloads;
        let flying = self.flight.as_ref().map(|flight| flight.id) != flying;
        if listed || flying || bar_drawn(&self.downloads) != bar {
            cx.notify();
        }
    }

    pub fn set_captures(&mut self, captures: Vec<Captured>, cx: &mut Context<Self>) {
        let captures = if self.private { Vec::new() } else { captures };
        self.captures = captures;
        if self.section == Section::Media {
            self.filter(true, cx);
        }
    }

    pub fn set_download_preview(&mut self, _: u64, _: Option<FilePreview>, _: &mut Context<Self>) {}

    pub fn set_download_icon(&mut self, id: u64, icon: Option<Arc<Image>>, cx: &mut Context<Self>) {
        if let Some(entry) = self.download_icons.get_mut(&id) {
            *entry = icon;
            cx.notify();
        }
    }

    pub fn set_page_favicon(
        &mut self,
        url: SharedString,
        favicon: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.page_favicons.get_mut(&url) {
            *entry = favicon;
            cx.notify();
        }
    }

    pub fn card_push(&self) -> f32 {
        if self.page_fullscreen {
            return 0.;
        }
        let out = match self.right {
            true => self.library_edge(),
            false => self.library_out(),
        };
        (self.library_width() - self.card_left()) * out
    }

    pub(super) fn section_width(&self, section: Section) -> f32 {
        match section {
            Section::Spaces => spaces_width(self.spaces.len(), f32::from(self.viewport.width)),
            _ => COLUMN_WIDTH + self.list_width(),
        }
    }

    pub(super) fn list_width(&self) -> f32 {
        list_width(f32::from(self.viewport.width))
    }

    pub(super) fn library_width(&self) -> f32 {
        let to = self.section_width(self.section);
        let Some((from, start)) = self.library_resize else {
            return to;
        };
        let t = self.since(start);
        spring_to(t, from, to, 0., LIBRARY_RESPONSE, LIBRARY_DAMPING).map_or(to, |(width, _)| width)
    }

    fn library_step(&self) -> Option<(f32, f32)> {
        let (from, speed, start) = self.library_motion?;
        let to = if self.library_open { 1. } else { 0. };
        let t = self.since(start);
        spring_to(t, from, to, speed, LIBRARY_RESPONSE, LIBRARY_DAMPING)
    }

    pub(super) fn library_out(&self) -> f32 {
        if let Some(out) = self
            .swipe
            .as_ref()
            .and_then(|swipe| self.library_swiped(swipe))
        {
            return out;
        }
        match self.library_step() {
            Some((out, _)) => out,
            None => f32::from(u8::from(self.library_open)),
        }
    }

    fn library_swiping(&self) -> bool {
        self.swipe
            .as_ref()
            .and_then(|swipe| self.library_swiped(swipe))
            .is_some()
    }

    pub(super) fn library_moving(&self) -> bool {
        self.library_motion.is_some() || self.library_swiping()
    }

    fn clicked_fade(&self) -> Option<(f32, Instant)> {
        self.sidebar_fade.filter(|_| !self.library_swiping())
    }

    pub(super) fn sidebar_opacity(&self) -> f32 {
        self.sidebar_opacity_at(self.clock.now())
    }

    pub(super) fn sidebar_opacity_at(&self, now: Instant) -> f32 {
        let Some((from, start)) = self.clicked_fade() else {
            return receded_opacity(self.library_out());
        };
        let shown = if self.library_open { 0. } else { 1. };
        let t = now.saturating_duration_since(start).as_secs_f32();
        let done = match self.library_open {
            true => t / SIDEBAR_FADE_OUT,
            false => (t - SIDEBAR_FADE_IN_DELAY) / SIDEBAR_FADE_IN,
        };
        if done >= 1. {
            shown
        } else {
            from + (shown - from) * done.max(0.)
        }
    }

    fn sidebar_fading(&self) -> bool {
        let shown = if self.library_open { 0. } else { 1. };
        self.clicked_fade().is_some() && self.sidebar_opacity() != shown
    }

    pub(super) fn library_edge(&self) -> f32 {
        self.library_out().min(1.)
    }

    pub(super) fn library_column_left(&self) -> f32 {
        (self.library_edge() - 1.) * self.library_width()
    }

    fn library_past(&self) -> f32 {
        match self.clicked_fade() {
            Some(_) => 0.,
            None if self.right => 0.,
            None => past_end(self.library_out(), self.library_width()),
        }
    }

    pub(super) fn library_x(&self) -> f32 {
        match self.right {
            true => f32::from(self.viewport.width) - self.library_width() - self.library_behind(),
            false => self.library_column_left() + self.library_past(),
        }
    }

    fn library_behind(&self) -> f32 {
        (1. - self.library_edge()) * self.card_left()
    }

    pub(super) fn library_at_rest(&self) -> bool {
        panel_at_rest(self.library_edge(), self.library_width())
    }

    pub(super) fn set_library(&mut self, open: bool, cx: &mut Context<Self>) {
        if open == self.library_open || (open && (self.page_fullscreen || self.blank)) {
            return;
        }
        if open {
            self.section = self.opening_section();
            self.hide_link(cx);
        }
        let speed = self.library_step().map_or(0., |(_, speed)| speed);
        let opacity = Some(self.sidebar_opacity());
        self.move_library(open, self.library_out(), speed, opacity, cx);
    }

    pub(super) fn move_library(
        &mut self,
        open: bool,
        out: f32,
        speed: f32,
        opacity: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        self.library_motion = Some((out, speed, crate::motion::start_at(self.clock.now(), cx)));
        self.sidebar_fade = opacity.map(|opacity| (opacity, self.clock.now()));
        self.library_open = open;
        if open {
            self.conceal_now(cx);
            if self.library.is_none() {
                self.show_section(self.section, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn view_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if !self.has_section(section) {
            return;
        }
        if !self.library_open {
            self.section = section;
            return self.set_library(true, cx);
        }
        if section == self.section {
            return self.set_library(false, cx);
        }
        self.show_section(section, cx);
    }

    pub fn show_spaces(&mut self, cx: &mut Context<Self>) {
        self.view_section(Section::Spaces, cx);
    }

    pub fn show_visited(&mut self, cx: &mut Context<Self>) {
        self.view_section(Section::Archive, cx);
    }

    pub fn show_agents(&mut self, cx: &mut Context<Self>) {
        self.view_section(Section::Agents, cx);
    }

    pub fn take_library_section(&mut self, cx: &mut Context<Self>) -> Option<&'static str> {
        if !self.library_open {
            return None;
        }
        let section = match self.section {
            Section::Downloads => "downloads",
            Section::Agents => "agents",
            Section::Archive => "archive",
            _ => "other",
        };
        self.library_open = false;
        self.library_motion = None;
        self.library_resize = None;
        self.library = None;
        self.update_menus(cx);
        cx.notify();
        Some(section)
    }

    pub fn show_downloads(&mut self, cx: &mut Context<Self>) {
        if !self.library_open || self.section != Section::Downloads {
            self.run(Command::ViewDownloads, "chrome", cx);
        }
    }

    pub(super) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.library.is_some() && self.section_width(section) != self.library_width() {
            self.library_resize = Some((
                self.library_width(),
                crate::motion::start_at(self.clock.now(), cx),
            ));
        }
        self.section = section;
        let placeholder = match section {
            Section::Media => "Search media",
            Section::Downloads => "Search downloads",
            Section::Spaces => "",
            Section::Archive => "Search history",
            Section::Agents => "Search threads",
            Section::Boosts => "Search boosts",
            Section::Boards => "Search boards",
        };
        let search = cx.new(|cx| TextInput::new(placeholder, cx));
        let observe = cx.observe(&search, |shell, _, cx| shell.filter(false, cx));
        let _ = search.read(cx).focus_handle(cx).tab_stop(true);
        self.library = Some(Library {
            search,
            query: String::new(),
            items: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(ARCHIVE_OVERDRAW)),
            history: History::new(self.learning_profile()),
            named: false,
            starts: [0.; 4],
            logged: None,
            opened: None,
            sites: Vec::new(),
            drawn: Rc::default(),
            _search: observe,
            cards: cx.focus_handle().tab_stop(true),
            keyed_card: None,
            cards_seen: Vec::new(),
            keyed_row: None,
        });
        log!("browser: library section {}", section.name());
        if section == Section::Media && !self.private {
            self.browser.list_captures(cx);
        }
        if section == Section::Spaces {
            self.reset_cards();
            let (count, width) = (self.spaces.len(), self.section_width(section));
            log!("browser: library spaces {count} wide {width}");
        }
        self.filter(true, cx);
    }

    pub(super) fn close_library_now(&mut self) {
        self.library = None;
        self.library_open = false;
        self.library_resize = None;
        self.library_motion = None;
        self.sidebar_fade = None;
    }

    pub(super) fn step_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = (self.library.as_mut()).and_then(|library| library.history.opening.take())
        {
            let ms = at.elapsed().as_secs_f64() * 1000.;
            log!(
                "browser: library {} first frame at {ms:.1} ms",
                self.section.name()
            );
            cx.on_next_frame(window, |shell, _, cx| shell.library_drawn(cx));
        }
        self.step_library_keys(window, cx);
        if self.library.is_none() {
            self.library_resize = None;
        }
        if self.step_cards() {
            window.request_animation_frame();
        }
        if let Some((from, start)) = self.library_resize {
            let (t, to) = (self.since(start), self.section_width(self.section));
            match spring_to(t, from, to, 0., LIBRARY_RESPONSE, LIBRARY_DAMPING) {
                Some(_) => window.request_animation_frame(),
                None => {
                    self.library_resize = None;
                    log!("browser: library resized {to}");
                }
            }
        }
        if self.library_motion.is_none() {
            if !self.library_open && !self.library_swiping() {
                self.library = None;
            }
            return;
        }
        if self.library_step().is_some() || self.sidebar_fading() {
            window.request_animation_frame();
            return;
        }
        self.library_motion = None;
        self.sidebar_fade = None;
        if self.library_open {
            let left = self.library_x();
            log!(
                "browser: library across {left:.0} to {:.0} of {:.0}",
                left + self.library_width(),
                f32::from(self.viewport.width)
            );
            log!("browser: library shown");
        } else {
            log!("browser: library hidden");
            self.library = None;
        }
    }

    pub(super) fn filter(&mut self, changed: bool, cx: &mut Context<Self>) {
        if changed && self.section == Section::Agents && self.library.is_some() {
            self.read_agent_history();
        }
        if changed && self.section == Section::Boosts && self.library.is_some() {
            self.read_boosts(cx);
        }
        if changed && self.section == Section::Boards && self.library.is_some() {
            self.read_boards(cx);
        }
        if self.section == Section::Archive && self.library.is_some() {
            self.ask_visited(cx);
        }
        let _filtered = self.archive_filtered();
        let Some(library) = &mut self.library else {
            return;
        };
        let query = library.search.read(cx).text().trim().to_lowercase();
        if !changed && query == library.query {
            return;
        }
        if query != library.query {
            library.opened = None;
            library.keyed_row = None;
        }
        if self.section == Section::Agents
            && let Some(id) = library.opened.clone()
        {
            match self.agent_history.iter().position(|past| past.id == id) {
                Some(index) => {
                    let past = &self.agent_history[index];
                    let answers = match past.answers.is_empty() {
                        true => Vec::new(),
                        false => self.browser.agent_answers(&past.answers, cx),
                    };
                    library.sites = (past.sites().into_iter())
                        .map(|site| {
                            let answer = answers.iter().find(|(each, _)| *each == site);
                            (site, answer.map(|(_, may)| *may))
                        })
                        .collect();
                    let mut items = vec![Item::PastHead(index)];
                    if !library.sites.is_empty() {
                        items.push(Item::Heading("Sites"));
                        items.extend((0..library.sites.len()).map(Item::PastSite));
                    }
                    if !past.steps.is_empty() {
                        items.push(Item::Heading("Steps"));
                        items.extend(
                            (0..past.steps.len())
                                .rev()
                                .map(|step| Item::PastStep(index, step)),
                        );
                    }
                    let allowed: Vec<String> = (library.sites.iter())
                        .filter_map(|(site, answer)| match answer {
                            Some(true) => Some(format!("{site} allowed")),
                            Some(false) => Some(format!("{site} never")),
                            None => None,
                        })
                        .collect();
                    log!(
                        "browser: agents history shows {id}: {} steps, {} sites, answers {}",
                        past.steps.len(),
                        library.sites.len(),
                        if allowed.is_empty() {
                            "none".to_string()
                        } else {
                            allowed.join(", ")
                        }
                    );
                    if items != library.items {
                        library.list.reset(items.len());
                        library.keyed_row = rekeyed(library, &items);
                        library.items = items;
                    }
                    library.query = query;
                    cx.notify();
                    return;
                }
                None => library.opened = None,
            }
        }
        let found = |text: &str| contains_folded(text, &query);
        let starts = self.browser.day_starts();
        library.starts = starts;
        let found: Vec<(Item, f64)> = match self.section {
            Section::Spaces => Vec::new(),
            Section::Archive => {
                let history = &library.history;
                let horizon = history.horizon();
                let shown = |time: f64| horizon.is_none_or(|horizon| time >= horizon);
                let tabs = (self.archive.iter().enumerate())
                    .filter(|(_, tab)| query.is_empty() || found(&tab.title) || found(&tab.url))
                    .filter(|(_, tab)| shown(tab.archived))
                    .map(|(index, tab)| (Item::Tab(index), tab.archived));
                let tasks = (self.archived_tasks.iter().enumerate())
                    .filter(|(_, task)| {
                        query.is_empty() || found(&task.title) || found(&task.asked)
                    })
                    .filter(|(_, task)| shown(task.ended))
                    .map(|(index, task)| (Item::Task(index), task.ended));
                let mut listed: Vec<_> = tabs.chain(tasks).collect();
                let little = |little: bool| {
                    listed.iter().any(|(item, _)| {
                        matches!(item, Item::Tab(index) if self.archive[*index].little == little)
                    })
                };
                library.named = little(true) && little(false);
                let searched = query.is_empty() || history.found(&query);
                let visits = (history.pages.iter().enumerate())
                    .filter(|(_, visit)| !self.archive_by_url.contains_key(&visit.page.url))
                    .filter(|(_, visit)| {
                        searched || found(&visit.page.title) || found(&visit.page.url)
                    })
                    .map(|(index, visit)| (Item::Visit(index), visit.page.visited));
                listed.extend(visits);
                listed.sort_by(|a, b| b.1.total_cmp(&a.1));
                listed
            }
            Section::Agents => (self.agent_history.iter().enumerate())
                .filter(|(_, past)| {
                    query.is_empty()
                        || found(&past_titled(&self.past_stand_ins, past))
                        || found(&past.agent)
                })
                .map(|(index, past)| (Item::Past(index), past.ended as f64 * 1000.))
                .collect(),
            Section::Boosts => (self.boost_list.iter().enumerate())
                .filter(|(_, boost)| query.is_empty() || found(&boost.site))
                .map(|(index, _)| (Item::Boost(index), 0.))
                .collect(),
            Section::Boards => (self.board_list.iter().enumerate())
                .filter(|(_, board)| query.is_empty() || found(&board.name))
                .map(|(index, board)| (Item::Board(index), board.changed))
                .collect(),
            Section::Downloads => {
                let mut listed: Vec<_> = (self.downloads.iter().enumerate())
                    .filter(|(_, each)| query.is_empty() || found(&each.name) || found(&each.url))
                    .collect();
                listed.sort_by(|(_, a), (_, b)| {
                    (comes_now(b).cmp(&comes_now(a))).then(b.started.total_cmp(&a.started))
                });
                (listed.into_iter())
                    .map(|(index, download)| (Item::Download(index), download.started))
                    .collect()
            }
            Section::Media => {
                let tile = |medium| Item::Media([Some(medium), None, None]);
                let captures = (self.captures.iter().enumerate())
                    .filter(|(_, each)| query.is_empty() || found(&each.name))
                    .map(|(index, each)| (tile(Medium::Capture(index)), each.saved));
                let downloads = (self.downloads.iter().enumerate())
                    .filter(|(_, each)| each.has_file() && !each.held)
                    .filter(|(_, each)| is_video(&each.name).is_some())
                    .filter(|(_, each)| query.is_empty() || found(&each.name) || found(&each.url))
                    .map(|(index, each)| (tile(Medium::Download(index)), each.started));
                let mut media: Vec<_> = captures.chain(downloads).collect();
                media.sort_by(|a, b| b.1.total_cmp(&a.1));
                media
            }
        };
        let mut items = Vec::new();
        if self.section == Section::Agents && !found.is_empty() {
            items.push(Item::Clear);
        }
        let mut heading = None;
        for (item, time) in found {
            let day = match (item, starts.iter().position(|&start| time >= start)) {
                (Item::Download(index), _) if comes_now(&self.downloads[index]) => {
                    Item::Heading(NOW)
                }
                (_, Some(day @ (0 | 1))) => Item::Heading(HEADINGS[day]),
                _ => history_list::day(time).map_or(Item::Heading(""), Item::Day),
            };
            if self.section != Section::Boosts && heading != Some(day) {
                heading = Some(day);
                items.push(day);
            }
            if let (Item::Media([Some(medium), ..]), Some(Item::Media(row))) =
                (item, items.last_mut())
                && let Some(free) = row.iter_mut().find(|slot| slot.is_none())
            {
                *free = Some(medium);
                continue;
            }
            items.push(item);
        }
        if self.section == Section::Downloads {
            let names: Vec<&str> = (items.iter())
                .filter_map(|item| match item {
                    Item::Download(index) => Some(self.downloads[*index].name.as_ref()),
                    _ => None,
                })
                .collect();
            let names = names.join(", ");
            if library.logged.as_deref() != Some(names.as_str()) {
                log!("browser: library lists downloads: {names}");
                library.logged = Some(names);
            }
        }
        let old = library.items.len();
        if old > 0 && items.len() > old && items.starts_with(&library.items) {
            library.list.splice(old..old, items.len() - old);
            library.items = items;
        } else if items != library.items {
            library.list.reset(items.len());
            library.keyed_row = rekeyed(library, &items);
            library.items = items;
        }
        library.query = query;
        cx.notify();
    }

    pub fn kept_from_preview(&mut self, cx: &mut Context<Self>) {
        self.set_library(false, cx);
    }

    pub fn downloads(&self) -> &[Download] {
        &self.downloads
    }

    pub fn archive(&self) -> &[Archived] {
        &self.archive
    }

    pub fn profile_archive(&self) -> impl Iterator<Item = &Archived> {
        let profile = self.personal_profile();
        self.archive.iter().filter(move |entry| {
            !entry.little && entry.profile != 0 && profile == Some(entry.profile)
        })
    }

    pub fn archived_at(&self, url: &str) -> Option<(u64, f64)> {
        self.archive_by_url.get(url).copied()
    }

    pub fn reopen_archived(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let kept = self.profile_archive().any(|tab| tab.id == id);
        if kept {
            self.restore_archived(id, cx);
        }
        kept
    }

    fn restore_archived(&mut self, id: u64, cx: &mut Context<Self>) {
        log!("browser: restore archived {id}");
        self.browser.restore_archived(id, cx);
        self.set_library(false, cx);
    }

    fn archive_filtered(&self) -> bool {
        let visited = (self.library.as_ref()).is_some_and(|library| library.history.any);
        let kinds = [
            !self.archive.is_empty(),
            !self.archived_tasks.is_empty(),
            visited,
        ];
        self.section == Section::Archive
            && (kinds.iter().filter(|kind| **kind).count() > 1
                || self.archive.iter().any(|tab| tab.little)
                || !self.archived_tasks.is_empty())
    }

    pub(super) fn clear_archive(&mut self, cx: &mut Context<Self>) {
        if self.archive.len() + self.archived_tasks.len() > 0 {
            self.empty_archive(cx);
        }
    }

    fn read_agent_history(&mut self) {
        let Some(profile) = self.learning_profile() else {
            self.agent_history = Vec::new();
            return;
        };
        let read = crate::agent_history::read(&self.browser.agent_history(profile));
        let count = read.len();
        let living = crate::agent_history::living(read, crate::usage::now());
        if living.len() != count {
            self.browser
                .set_agent_history(profile, &crate::agent_history::write(&living));
        }
        self.agent_history = (living.into_iter())
            .filter(|past| past.sorted.is_none())
            .collect();
    }

    fn read_boosts(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = self.learning_profile() else {
            self.boost_list = Vec::new();
            return;
        };
        if !crate::boosts::with(|boosts| boosts.loaded(profile)) {
            self.browser.load_boosts(profile, cx);
        }
        self.boost_list = crate::boosts::with(|boosts| boosts.list(profile));
    }

    pub(super) fn list_boosts(&mut self, cx: &mut Context<Self>) {
        self.filter(true, cx);
    }

    pub fn set_boost_on(&mut self, profile: u64, site: &str, on: bool, cx: &mut Context<Self>) {
        log!("browser: boost {site} {}", if on { "on" } else { "off" });
        let changes = crate::boosts::with(|boosts| boosts.set_on(profile, site, on));
        self.browser.show_boosts(changes, cx);
        self.list_boosts(cx);
    }

    pub(super) fn delete_boost(&mut self, profile: u64, site: &str, cx: &mut Context<Self>) {
        let edit =
            (self.take_boost(profile, site, cx)).map(|gone| Edit::RestoreBoost { profile, gone });
        self.keep(What::DELETE_BOOST, edit, cx);
    }

    pub(super) fn take_boost(
        &mut self,
        profile: u64,
        site: &str,
        cx: &mut Context<Self>,
    ) -> Option<crate::boosts::Gone> {
        log!("browser: boost {site} deleted");
        let (gone, changes) = crate::boosts::with(|boosts| {
            (boosts.gone(profile, site), boosts.delete(profile, site))
        });
        self.browser.show_boosts(changes, cx);
        self.list_boosts(cx);
        gone
    }

    pub fn file_drag_ended(&mut self, taken: bool, _: &mut Context<Self>) {
        log!(
            "browser: file drag ended {}",
            if taken { "taken" } else { "nowhere" }
        );
    }
}

fn downloads_progress(downloads: &[Download]) -> Option<f32> {
    let mut running = downloads
        .iter()
        .filter(|each| each.state == DownloadState::Running && !each.held && each.total > 0);
    let first = running.next()?;
    let running = std::iter::once(first).chain(running);
    let (received, total) = running.fold((0, 0), |(received, total), each| {
        (received + each.received.min(each.total), total + each.total)
    });
    Some(received as f32 / total as f32)
}

fn bar_drawn(downloads: &[Download]) -> Option<u32> {
    downloads_progress(downloads).map(|done| (done * BUTTON_PROGRESS_WIDTH * 4.).round() as u32)
}

fn card_x(index: usize) -> f32 {
    COLUMN_WIDTH + SPACES_LEFT + index as f32 * (CARD_WIDTH + CARD_GAP)
}

fn plus_x(cards: usize) -> f32 {
    card_x(cards.max(1) - 1) + CARD_WIDTH + PLUS_GAP
}

pub(super) fn spaces_content(cards: usize) -> f32 {
    plus_x(cards) + PLUS_SIZE + PLUS_AFTER
}

fn spaces_width(cards: usize, window: f32) -> f32 {
    spaces_content(cards)
        .min(window - SPACES_PAGE)
        .max(COLUMN_WIDTH)
}

fn past_end(out: f32, width: f32) -> f32 {
    width * (out - 1.).max(0.)
}

fn receded_opacity(out: f32) -> f32 {
    (1. - out / RECEDE_SPAN).clamp(0., 1.)
}

fn panel_at_rest(edge: f32, width: f32) -> bool {
    (1. - edge) * width < LIBRARY_REST_SLACK
}

pub(super) fn library_band(way: f32) -> f32 {
    super::band(way, LIBRARY_BAND, LIBRARY_BAND_STIFFNESS)
}

fn past_titled(
    stood: &[(String, SharedString)],
    past: &crate::agent_history::Past,
) -> SharedString {
    let stood = stood.iter().find(|(id, _)| *id == past.id);
    crate::agents::task::handed::titled(past.title.clone().into(), stood.map(|(_, title)| title))
}

pub(crate) fn bytes(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    match bytes {
        b if b < 1e3 => format!("{b} bytes"),
        b if b < 1e6 => format!("{:.0} KB", b / 1e3),
        b if b < 1e9 => format!("{:.1} MB", b / 1e6),
        b => format!("{:.2} GB", b / 1e9),
    }
}

#[cfg(test)]
mod agents_tests;
#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod drag_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod peek_tests;
#[cfg(test)]
mod private_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod task_tests;

#[cfg(test)]
mod tests {
    use super::contains_folded;
    use super::{
        ARCHIVE_LEAST, ARCHIVE_WIDTH, Archived, COLUMN_WIDTH, Download, DownloadState, Item,
        LIBRARY_BAND, PAGE_LEAST, bar_drawn, card_x, downloads_progress, library_band, list_width,
        panel_at_rest, past_end, plus_x, receded_opacity, spaces_width,
    };
    use std::rc::Rc;

    use gpui::{TestAppContext, px};

    use crate::shell::recorder::Recorder;
    use crate::shell::sidebar::window_buttons_at;
    use crate::shell::{Section, Shell, rubber_band};

    #[gpui::test]
    fn the_list_gives_way_in_a_narrow_window_and_the_column_never(cx: &mut TestAppContext) {
        let reaches_least = COLUMN_WIDTH + ARCHIVE_LEAST + PAGE_LEAST;
        assert_eq!(list_width(reaches_least + 400.), ARCHIVE_WIDTH);
        assert_eq!(list_width(reaches_least + 20.), ARCHIVE_LEAST + 20.);
        assert_eq!(list_width(reaches_least), ARCHIVE_LEAST);
        assert_eq!(list_width(640.), ARCHIVE_LEAST);
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        for width in [
            640.,
            reaches_least,
            reaches_least + 20.,
            reaches_least + 400.,
        ] {
            let (library, list) = shell.update(cx, |shell, _| {
                shell.viewport = gpui::size(px(width), px(800.));
                (shell.section_width(Section::Archive), shell.list_width())
            });
            assert_eq!(
                library - list,
                COLUMN_WIDTH,
                "the column in a window {width} wide"
            );
            assert!(
                library >= COLUMN_WIDTH + ARCHIVE_LEAST,
                "a window {width} wide"
            );
        }
    }

    #[test]
    fn past_its_end_the_library_gives_and_pulls_back() {
        for way in [20., 100., 300., 600., 2000.] {
            let (library, page) = (library_band(way), rubber_band(way, 0., 0.));
            let gives = if way <= 300. {
                library > 0.9 * page
            } else {
                library < 0.8 * page
            };
            assert!(gives, "{library} past the Library, {page} past a page");
        }
        assert!(library_band(600.) < library_band(2000.) && library_band(2000.) < LIBRARY_BAND);
    }

    fn sheet_left(out: f32, width: f32) -> f32 {
        (out.min(1.) - 1.) * width + past_end(out, width)
    }

    #[test]
    fn every_section_comes_in_as_one_sheet_with_the_card() {
        for (card, plus) in [(309.5, 88.), (365., 195.), (442., 341.)] {
            let left = sheet_left((card - 228.) / 252., 480.) + 413.;
            assert!((left - plus).abs() < 1.5, "the + at {left}, not {plus}");
        }
        for (card, sheet) in [(413., -8.), (376., -90.), (340.5, -169.), (305.5, -246.)] {
            let left = sheet_left((card - 228.) / 189., 417.);
            assert!(
                (left - sheet).abs() < 1.5,
                "the sheet at {left}, not {sheet}"
            );
        }
        let sidebars = [
            (0.107, 0.78),
            (0.202, 0.6),
            (0.28, 0.45),
            (0.331, 0.34),
            (0.138, 0.71),
        ];
        for (out, sidebar) in sidebars {
            let faded = receded_opacity(out);
            assert!(
                (faded - sidebar).abs() < 0.05,
                "the sidebar at {faded} at {out}"
            );
        }
    }

    #[test]
    fn the_spaces_section_grows_with_its_spaces() {
        const WIDER: f32 = COLUMN_WIDTH - 112.;
        assert_eq!(spaces_width(1, 1800.), 480. + WIDER);
        assert_eq!(spaces_width(3, 1800.), 1008. + WIDER);
        assert_eq!(
            [card_x(0), card_x(1), card_x(2)],
            [140. + WIDER, 404. + WIDER, 668. + WIDER]
        );
        assert_eq!(plus_x(3), 941. + WIDER);
        assert_eq!(spaces_width(0, 1800.), 480. + WIDER);
        assert_eq!(spaces_width(8, 1100.), 1044.);
        assert_eq!(spaces_width(8, 500.), 444.);
        assert_eq!(spaces_width(10, 1800.), 1744.);
        assert_eq!(spaces_width(3, 1200.), 1008. + WIDER);
        assert_eq!(spaces_width(3, 700.), 644.);
        assert_eq!(spaces_width(1, 500.), 444.);
        assert_eq!(spaces_width(3, 100.), COLUMN_WIDTH);
    }

    #[test]
    fn the_spaces_section_comes_in_with_the_card() {
        let cards = [
            (565., -216.),
            (630., -125.5),
            (734.5, 21.),
            (905., 260.),
            (947.5, 320.),
        ];
        const WIDER: f32 = COLUMN_WIDTH - 112.;
        for (page, red) in cards {
            let out = (page - 288.) / 720.;
            let left = sheet_left(out, 1008. + WIDER) + card_x(1);
            let red = red + out * WIDER;
            assert!((left - red).abs() < 2., "the card at {left}, not {red}");
        }
        let sidebars = [
            (0.17, 0.66),
            (0.32, 0.36),
            (0.43, 0.05),
            (0.16, 0.68),
            (0.38, 0.22),
        ];
        for (out, sidebar) in sidebars {
            let faded = receded_opacity(out);
            assert!(
                (faded - sidebar).abs() < 0.06,
                "the sidebar at {faded} at {out}"
            );
        }
        assert_eq!(receded_opacity(0.48), 0.);
        let past = past_end(1. + 72. / 720., 1008.);
        assert!((past / 72. - 1.4).abs() < 0.001, "{past} past its end");
    }

    fn buttons(open: bool, out: f32, docked: bool) -> (bool, bool, bool) {
        let at_rest = panel_at_rest(out.min(1.), 417.);
        let drawn = window_buttons_at(open, true, at_rest, docked);
        (drawn.window, drawn.library, drawn.sidebar)
    }

    #[test]
    fn the_windows_buttons_slide_in_with_the_library_and_take_over_at_rest() {
        let mut real = false;
        for step in 0..=1200 {
            let out = step as f32 / 1000.;
            let (window, panel, sidebar) = buttons(true, out, true);
            assert!(!(window && (panel || sidebar)), "drawn twice at {out}");
            assert!(window || panel, "missing at {out}");
            assert!(!real || window, "the window's own went again at {out}");
            if window && !real {
                let offset = (1. - out.min(1.)) * 417.;
                assert!(offset < 0.25, "swapped {offset} pt from the copy's place");
            }
            real |= window;
        }
        assert!(real);
    }

    #[test]
    fn the_windows_buttons_leave_with_the_library() {
        for docked in [true, false] {
            let mut gone = false;
            for step in (0..=1200).rev() {
                let out = step as f32 / 1000.;
                let (window, panel, sidebar) = buttons(false, out, docked);
                assert!(!(window && (panel || sidebar)), "drawn twice at {out}");
                assert!(window || panel, "missing at {out}");
                assert!(!(gone && window), "the window's own came back at {out}");
                gone |= !window;
            }
            assert!(gone);
        }
    }

    #[test]
    fn a_swipe_let_go_short_keeps_the_windows_own_buttons_away() {
        for step in 0..=500 {
            let (window, panel, sidebar) = buttons(false, step as f32 / 1000., true);
            assert!(!window && panel && sidebar, "at {step}");
        }
    }

    #[test]
    fn the_windows_buttons_at_rest() {
        let rest = |open, docked| window_buttons_at(open, false, true, docked);
        assert!(rest(true, false).window && !rest(true, false).library);
        assert!(rest(false, true).window && !rest(false, true).library);
        let none = rest(false, false);
        assert!(!none.window && !none.library && !none.sidebar);
        assert!(panel_at_rest(1., 417.) && !panel_at_rest(0.99, 417.));
    }

    #[gpui::test]
    fn downloads_list_what_still_comes_under_now(cx: &mut TestAppContext) {
        use DownloadState::{Done, Paused, Running};
        let host = Rc::new(Recorder::default());
        host.day_starts.set([200., 100., 0., 0.]);
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(host, cx));
        let some = |id, state, held, started| Download {
            id,
            started,
            ..download(state, held)
        };
        shell.update(cx, |shell, cx| {
            shell.section = Section::Downloads;
            shell.set_library(true, cx);
            shell.library_motion = None;
            shell.sidebar_fade = None;
            let downloads = vec![
                some(1, Done, false, 300.),
                some(2, Done, true, 250.),
                some(3, Running, false, 150.),
                some(4, Done, false, 150.),
                some(5, Paused, false, 50.),
            ];
            shell.set_downloads(downloads, cx);
        });
        cx.run_until_parked();
        let lines = shell.read_with(cx, |shell, _| {
            let items = &shell.library.as_ref().unwrap().items;
            (items.iter())
                .map(|item| match item {
                    Item::Heading(heading) => heading.to_string(),
                    Item::Download(index) => shell.downloads[*index].id.to_string(),
                    _ => "?".into(),
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(
            lines,
            ["Now", "2", "3", "5", "Today", "1", "Yesterday", "4"]
        );
    }

    fn download(state: DownloadState, held: bool) -> Download {
        Download {
            id: 1,
            name: "report.pdf".into(),
            url: "https://example.com/report.pdf".into(),
            path: "/Users/someone/Downloads/report.pdf".into(),
            received: 0,
            total: 0,
            state,
            open_when_done: false,
            held,
            started: 0.,
            profile: 0,
            private: false,
            removed: false,
        }
    }

    fn running(received: i64, total: i64) -> Download {
        Download {
            received,
            total,
            ..download(DownloadState::Running, false)
        }
    }

    #[test]
    fn only_a_finished_download_whose_file_is_there_has_one() {
        assert!(download(DownloadState::Done, false).has_file());
        let pathless = Download {
            path: "".into(),
            ..download(DownloadState::Done, false)
        };
        assert!(!pathless.has_file());
        assert!(!download(DownloadState::Running, false).has_file());
        let gone = Download {
            removed: true,
            ..download(DownloadState::Done, false)
        };
        assert!(!gone.has_file());
    }

    #[test]
    fn the_footer_bar_follows_the_running_downloads() {
        let done = download(DownloadState::Done, false);
        assert_eq!(downloads_progress(&[done.clone()]), None);
        assert_eq!(downloads_progress(&[]), None);
        assert_eq!(
            downloads_progress(&[running(50, 100), done.clone()]),
            Some(0.5)
        );
        assert_eq!(
            downloads_progress(&[running(50, 100), running(0, 100)]),
            Some(0.25)
        );
        assert_eq!(downloads_progress(&[running(300, 100)]), Some(1.));
        let held = Download {
            received: 0,
            total: 100,
            ..download(DownloadState::Running, true)
        };
        assert_eq!(downloads_progress(&[running(7, 0)]), None);
        assert_eq!(downloads_progress(&[held.clone()]), None);
        assert_eq!(
            downloads_progress(&[held, running(7, 0), running(25, 100)]),
            Some(0.25)
        );
    }

    #[test]
    fn the_bar_draws_a_frame_only_when_it_moves() {
        let gigabyte = 1_000_000_000;
        let bar = |received| bar_drawn(&[running(received, gigabyte)]);
        assert_eq!(bar(1_000), bar(2_000));
        assert_ne!(bar(0), bar(gigabyte / 4));
        assert_eq!(bar(gigabyte), Some(64));
        assert_eq!(bar_drawn(&[download(DownloadState::Done, false)]), None);
        assert_ne!(bar_drawn(&[]), bar(0));
        let unknown = |received| bar_drawn(&[running(received, 0)]);
        assert_eq!(unknown(1_000), None);
        assert_eq!(unknown(1_000), unknown(gigabyte));
        let held = |received| {
            bar_drawn(&[Download {
                received,
                total: gigabyte,
                held: true,
                ..running(0, 0)
            }])
        };
        assert_eq!(held(0), held(gigabyte / 4));
    }

    #[test]
    fn folded_search_agrees_with_lowercasing() {
        for (text, query) in [
            ("Hello World", "world"),
            ("https://Example.COM/Path", "example.com"),
            ("Rust GPUI Browser", ""),
            ("", "a"),
            ("abc", "abcd"),
            ("Café Müller", "café"),
            ("Café Müller", "müller"),
            ("日本語テキスト", "テキスト"),
            ("MixedCase123", "case123"),
        ] {
            let folded = query.to_lowercase();
            assert_eq!(
                contains_folded(text, &folded),
                text.to_lowercase().contains(&folded),
                "{text:?} vs {query:?}"
            );
        }
    }

    #[gpui::test]
    fn a_seeded_window_keeps_the_archive_index(cx: &mut TestAppContext) {
        let (first, cx_first) =
            cx.add_window_view(|_, cx| Shell::new(Rc::new(Recorder::default()), cx));
        first.update(cx_first, |shell, cx| {
            shell.set_archive(
                vec![Archived {
                    id: 42,
                    url: "https://example.com/kept".into(),
                    title: "Kept".into(),
                    archived: 1234.0,
                    little: false,
                    space: 1,
                    profile: 1,
                }],
                cx,
            );
        });
        let (second, cx_second) = cx
            .add_window_view(|_, cx| Shell::seeded_from(&first, Rc::new(Recorder::default()), cx));
        assert_eq!(
            second.read_with(cx_second, |shell, _| shell
                .archived_at("https://example.com/kept")),
            Some((42, 1234.0))
        );
    }
}
