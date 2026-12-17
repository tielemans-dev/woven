#[cfg(test)]
mod adversarial_tests;
#[path = "../platform/linux/app_icons.rs"]
pub mod app_icons;
pub mod arc;
pub mod ardia;
mod arrival;
mod bring;
pub mod chromium;
pub mod dia;
mod dia_live;
pub mod extensions;
pub mod firefox;
pub mod found;
pub mod html;
pub mod ilo;
pub mod plan;
#[cfg(test)]
mod profiles_tests;
pub mod read;
pub mod safari;
pub mod session;
pub mod sidebar;
pub mod sources;
pub mod suggested;
#[cfg(test)]
pub(crate) mod tests;
mod tiles;
pub mod zen;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    App, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Task, div, prelude::*, px,
    rgb, svg,
};

pub use crate::settings_rows::Look;
use crate::settings_rows::{
    SLIDE, button, checked_row, detailed_row, end, frame, glyph_plate, group, named_button,
    named_check, named_dimmed, named_switch, primary, row, switch, text as words,
};
use crate::theme::Theme;
use crate::tokens::radius;
use crate::tokens::settings::{
    BOX_GAP, BUTTONS_TOP, CHIP_GAP, CHIP_HEIGHT, CHIP_PADDING, CHIP_RADIUS, CONTROL_GAP,
    DETAIL_LINE, DETAIL_TOP, DISCLOSURE_GAP, DISCLOSURE_GLYPH, DOT, GLYPH_PLATE, GLYPH_PLATE_GAP,
    HEADER_GAP, ROW_X, STEP,
};
use crate::tokens::shell::import::{
    BADGE, KIND_CHIP_FILL, KIND_CHIP_GAP, KIND_CHIP_HEIGHT, KIND_CHIP_INSET, KIND_CHIP_LINE,
    KIND_CHIP_TEXT, KINDS_LABEL, KINDS_LABEL_GAP, KINDS_LABEL_LINE, KINDS_TOP,
};
use crate::tokens::text;
use found::{Address, Found, FromProfile, Page, Split, Tab};
use plan::{Add, Counts, Existing, Plan, ProfileRef, SpaceRef, Target};
use read::{Kind, ReadError};
use sources::{Family, Os, Roots, Source};

pub trait Host {
    fn roots(&self) -> Roots;
    fn app_icon(
        &self,
        _source: &Source,
        _pixels: u32,
    ) -> Option<std::sync::Arc<gpui::RenderImage>> {
        None
    }
    fn existing(&self, cx: &App) -> Existing;
    fn create_profile(&self, name: &str) -> u64;
    fn create_space(&self, name: &str, icon: &str, theme: Option<&Theme>) -> u64;
    fn set_space_profile(&self, space: u64, profile: u64);
    fn space_profile(&self, space: u64) -> u64;
    fn create_folder(&self, space: u64, folder: u64, name: &str) -> u64;
    fn can_place(&self) -> bool {
        true
    }
    fn add_pinned(&self, space: u64, folder: u64, tab: &Tab) -> bool;
    fn add_split(&self, space: u64, folder: u64, split: &Split) -> usize;
    fn add_favorite(&self, space: u64, tab: &Tab) -> bool;
    fn add_today(&self, space: u64, tab: &Tab) -> bool;
    fn add_link_rules(&self, rules: &[crate::link_rules::Rule], otherwise: Option<u64>);
    fn profile_loaded(&self, profile: u64) -> bool;
    fn add_history(
        &self,
        profile: u64,
        pages: &[Page],
        then: Box<dyn FnOnce(usize, &mut App)>,
    ) -> bool;
    fn add_addresses(
        &self,
        profile: u64,
        addresses: &[Address],
        then: Box<dyn FnOnce(usize, &mut App)>,
    ) -> bool;
    fn when_spaces_change(&self, then: Box<dyn FnOnce(&mut App)>);
    fn open_full_disk_access(&self);
    fn when_active(&self, then: Box<dyn FnOnce(&mut App)>);
    fn choose_file(
        &self,
        exported: Exported,
        then: Box<dyn FnOnce(Option<PathBuf>, &mut App)>,
        cx: &mut App,
    );
    fn import_passwords(&self, file: &Path, then: Box<dyn FnOnce(Passwords, &mut App)>) -> bool;
    fn passwords_profile(&self) -> Option<String>;
    fn open_store_page(&self, url: &str);
    fn last_import(&self, browser: &str) -> Option<SystemTime>;
    fn imported(&self, browser: &str, at: SystemTime);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Exported {
    Passwords,
    Bookmarks,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Passwords {
    Imported {
        imported: usize,
        conflicted: usize,
        skipped: usize,
    },
    Unreadable,
    NotExport,
    TooLarge,
    Failed,
}

pub struct Detached(pub Roots);

impl Host for Detached {
    fn roots(&self) -> Roots {
        self.0.clone()
    }
    fn existing(&self, _: &App) -> Existing {
        Existing::default()
    }
    fn create_profile(&self, _: &str) -> u64 {
        0
    }
    fn create_space(&self, _: &str, _: &str, _: Option<&Theme>) -> u64 {
        0
    }
    fn set_space_profile(&self, _: u64, _: u64) {}
    fn space_profile(&self, _: u64) -> u64 {
        0
    }
    fn create_folder(&self, _: u64, _: u64, _: &str) -> u64 {
        0
    }
    fn add_pinned(&self, _: u64, _: u64, _: &Tab) -> bool {
        true
    }
    fn add_split(&self, _: u64, _: u64, split: &Split) -> usize {
        split.tabs.len()
    }
    fn add_favorite(&self, _: u64, _: &Tab) -> bool {
        true
    }
    fn add_today(&self, _: u64, _: &Tab) -> bool {
        true
    }
    fn add_link_rules(&self, _: &[crate::link_rules::Rule], _: Option<u64>) {}
    fn profile_loaded(&self, _: u64) -> bool {
        true
    }
    fn add_history(&self, _: u64, _: &[Page], _: Box<dyn FnOnce(usize, &mut App)>) -> bool {
        false
    }
    fn add_addresses(&self, _: u64, _: &[Address], _: Box<dyn FnOnce(usize, &mut App)>) -> bool {
        false
    }
    fn when_spaces_change(&self, _: Box<dyn FnOnce(&mut App)>) {}
    fn open_full_disk_access(&self) {}
    fn when_active(&self, _: Box<dyn FnOnce(&mut App)>) {}
    fn choose_file(&self, _: Exported, _: Box<dyn FnOnce(Option<PathBuf>, &mut App)>, _: &mut App) {
    }
    fn import_passwords(&self, _: &Path, _: Box<dyn FnOnce(Passwords, &mut App)>) -> bool {
        false
    }
    fn passwords_profile(&self) -> Option<String> {
        None
    }
    fn open_store_page(&self, _: &str) {}
    fn last_import(&self, _: &str) -> Option<SystemTime> {
        None
    }
    fn imported(&self, _: &str, _: SystemTime) {}
}

pub struct Job {
    plan: Plan,
    profiles: Vec<u64>,
    spaces: Vec<(u64, u64)>,
}

impl Job {
    pub fn start(plan: Plan, host: &dyn Host) -> Job {
        Job::start_after(plan, host, &[])
    }

    fn start_after(plan: Plan, host: &dyn Host, pending: &[(u64, u64)]) -> Job {
        let profiles: Vec<u64> = plan
            .new_profiles
            .iter()
            .map(|name| host.create_profile(name))
            .collect();
        let profile_id = |profile: ProfileRef| match profile {
            ProfileRef::Existing(id) => id,
            ProfileRef::New(at) => profiles[at],
        };
        let spaces = (plan.spaces.iter())
            .map(|space| match &space.into {
                Target::Existing(id) => {
                    let now = host.space_profile(*id);
                    let profile = (pending.iter())
                        .find(|(each, _)| each == id)
                        .map_or(now, |&(_, profile)| profile);
                    if profile != now {
                        host.set_space_profile(*id, profile);
                    }
                    (*id, profile)
                }
                Target::New {
                    name,
                    profile,
                    icon,
                    theme,
                } => {
                    let id = host.create_space(name, icon, theme.as_ref());
                    let profile = profile_id(*profile);
                    if host.space_profile(id) != profile {
                        host.set_space_profile(id, profile);
                    }
                    (id, profile)
                }
            })
            .collect();
        Job {
            plan,
            profiles,
            spaces,
        }
    }

    fn profile(&self, profile: ProfileRef) -> u64 {
        match profile {
            ProfileRef::Existing(id) => id,
            ProfileRef::New(at) => self.profiles[at],
        }
    }

    pub fn ready(&self, host: &dyn Host) -> bool {
        let spaces =
            (self.spaces.iter()).all(|&(space, profile)| host.space_profile(space) == profile);
        let loaded = |profile: &ProfileRef| host.profile_loaded(self.profile(*profile));
        let history = self.plan.history.iter().all(|(profile, _)| loaded(profile));
        let addresses = self
            .plan
            .addresses
            .iter()
            .all(|(profile, _)| loaded(profile));
        spaces && history && addresses
    }

    fn made(&self) -> usize {
        let new = |space: &&plan::SpacePlan| matches!(space.into, Target::New { .. });
        self.plan.spaces.iter().filter(new).count()
    }

    fn unopened(&self, host: &dyn Host) -> Vec<(&str, usize)> {
        let names = self.plan.new_profiles.iter().zip(&self.profiles);
        let open = |profile: u64| {
            let spaces = self.spaces.iter().filter(|&&(_, each)| each == profile);
            host.profile_loaded(profile)
                && spaces
                    .clone()
                    .all(|&(space, _)| host.space_profile(space) == profile)
        };
        let waiting = |profile: u64| {
            self.spaces
                .iter()
                .filter(|&&(_, each)| each == profile)
                .count()
        };
        names
            .filter(|&(_, &id)| !open(id))
            .map(|(name, &id)| (name.as_str(), waiting(id)))
            .collect()
    }

    fn pending(&self) -> Vec<(u64, u64)> {
        self.spaces.clone()
    }

    fn retry(&self, host: &dyn Host) {
        for &(space, profile) in &self.spaces {
            if host.space_profile(space) != profile {
                host.set_space_profile(space, profile);
            }
        }
    }

    pub fn finish(mut self, host: &dyn Host, cx: &App) -> Later {
        fn add(host: &dyn Host, space: u64, folder: u64, adds: &[Add]) -> usize {
            let mut missed = 0;
            for each in adds {
                missed += match each {
                    Add::Tab(tab) => usize::from(!host.add_pinned(space, folder, tab)),
                    Add::Split(split) => {
                        let placed = host.add_split(space, folder, split);
                        split.tabs.len().saturating_sub(placed)
                    }
                    Add::Folder {
                        existing,
                        name,
                        adds,
                    } => {
                        let inner =
                            existing.unwrap_or_else(|| host.create_folder(space, folder, name));
                        add(host, space, inner, adds)
                    }
                };
            }
            missed
        }
        let mut missed = 0;
        for (space, &(id, _)) in self.plan.spaces.iter().zip(&self.spaces) {
            missed += add(host, id, 0, &space.pinned);
            for tab in space.today.iter().rev() {
                missed += usize::from(!host.add_today(id, tab));
            }
        }
        let id = |space: SpaceRef| match space {
            SpaceRef::Existing(id) => id,
            SpaceRef::Planned(at) => self.spaces[at].0,
            SpaceRef::Little => crate::link_rules::LITTLE,
            SpaceRef::Front => crate::link_rules::FRONT,
        };
        let rules: Vec<crate::link_rules::Rule> = (self.plan.link_rules.iter())
            .map(|rule| crate::link_rules::Rule {
                condition: rule.condition,
                text: rule.text.clone(),
                space: id(rule.space),
            })
            .collect();
        let otherwise = (self.plan.link_otherwise).map(|space| match space {
            SpaceRef::Front => 0,
            space => id(space),
        });
        if !rules.is_empty() || otherwise.is_some() {
            host.add_link_rules(&rules, otherwise);
        }
        let existing = host.existing(cx);
        for (profile, tab) in &self.plan.favorites {
            let profile = self.profile(*profile);
            let imported = self
                .spaces
                .iter()
                .find(|&&(_, each)| each == profile)
                .map(|&(id, _)| id);
            let any = existing
                .spaces
                .iter()
                .find(|space| space.profile == profile)
                .map(|space| space.id);
            match imported.or(any) {
                Some(space) => missed += usize::from(!host.add_favorite(space, tab)),
                None => missed += 1,
            }
        }
        let history = std::mem::take(&mut self.plan.history);
        let addresses = std::mem::take(&mut self.plan.addresses);
        Later {
            history: (history.into_iter())
                .map(|(profile, pages)| (self.profile(profile), pages))
                .collect(),
            addresses: (addresses.into_iter())
                .map(|(profile, addresses)| (self.profile(profile), addresses))
                .collect(),
            missed,
        }
    }
}

pub struct Later {
    pub history: Vec<(u64, Vec<Page>)>,
    pub addresses: Vec<(u64, Vec<Address>)>,
    pub missed: usize,
}

pub fn place(host: Rc<dyn Host>, from: &Source, found: Found, cx: &mut App) -> Option<u64> {
    let names: Vec<(String, String)> = (from.profiles.iter())
        .map(|profile| (profile.dir.clone(), profile.name.clone()))
        .collect();
    let plan = plan::plan(&found, &names, &host.existing(cx));
    if plan.is_empty() {
        return None;
    }
    let counts = plan.counts();
    log!(
        "browser: placing {}: {} Spaces, {} pinned tabs, {} open tabs, {} favorites",
        from.browser.name,
        counts.spaces,
        counts.pinned,
        counts.today,
        counts.favorites
    );
    let job = Job::start(plan, &*host);
    let first = job.spaces.first().map(|&(space, _)| space);
    host.imported(from.browser.name, SystemTime::now());
    place_when_ready(host, job, cx);
    first
}

fn place_when_ready(host: Rc<dyn Host>, job: Job, cx: &mut App) {
    if !job.ready(&*host) || !host.can_place() {
        let again = host.clone();
        host.when_spaces_change(Box::new(move |cx| place_when_ready(again, job, cx)));
        return;
    }
    let later = job.finish(&*host, cx);
    if later.missed > 0 {
        log!("browser: placing missed {} tabs", later.missed);
    }
    for (profile, pages) in later.history {
        let then = Box::new(|added, _: &mut App| log!("browser: placed {added} history pages"));
        host.add_history(profile, &pages, then);
    }
    for (profile, addresses) in later.addresses {
        let then = Box::new(|added, _: &mut App| log!("browser: placed {added} addresses"));
        host.add_addresses(profile, &addresses, then);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportEvent {
    Started,
    Placed,
    Finished(SharedString),
    Done,
    Skipped,
}

enum Step {
    List,
    Pick {
        source: usize,
        picked: Vec<Kind>,
        read: Option<Box<Picked>>,
        passwords: Option<(PathBuf, bool)>,
    },
    Running {
        source: Option<usize>,
        name: String,
        run: Run,
    },
    NoAccess {
        source: usize,
        picked: Vec<Kind>,
        again: bool,
    },
    Passwords,
    Cancelled {
        source: usize,
        picked: Vec<Kind>,
        made: usize,
        cards: Vec<arrival::Card>,
    },
    Done(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub title: String,
    pub line: String,
    pub button: Option<String>,
    pub corner: Corner,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corner {
    Skip,
    Back,
    None,
}

pub(crate) struct Picked {
    found: Found,
    tally: read::Tally,
    into: Vec<(String, bool)>,
}

#[derive(Default)]
struct Folders {
    open: bool,
    names: Option<Vec<read::Choice>>,
    left_out: std::collections::HashSet<read::Folder>,
}

pub(crate) const STALL: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Run {
    id: u64,
    counts: Counts,
    job: Option<Job>,
    watching: bool,
    stall: Option<Task<()>>,
    stalled: Option<SharedString>,
    placed: bool,
    history_left: usize,
    addresses_left: usize,
    pages: usize,
    addresses: usize,
    listed: usize,
    passwords_file: Option<PathBuf>,
    passwords_left: bool,
    passwords_said: Option<SharedString>,
    picked: Vec<Kind>,
    unopened: (Vec<String>, usize),
    cards: Vec<arrival::Card>,
    placed_at: Option<Instant>,
    failed: Vec<found::Failed>,
    missed: usize,
}

impl Run {
    fn left(&self) -> usize {
        self.history_left + self.addresses_left + usize::from(self.passwords_left)
    }
}

pub struct ImportView {
    host: Rc<dyn Host>,
    skip: bool,
    look: Look,
    a11y: bool,
    sources: Vec<Source>,
    icons: Vec<Option<std::sync::Arc<gpui::RenderImage>>>,
    icons_scale: Option<f32>,
    step: Step,
    switched: Option<(Kind, Instant)>,
    passwords_file: Option<PathBuf>,
    drawn: Option<&'static str>,
    drawn_at: crate::settings_rows::Drawn,
    os: Os,
    folders: Folders,
    unticked: Vec<String>,
    tiles_shown: Option<(Vec<String>, Instant)>,
    toggled: Vec<(String, Instant)>,
    suggested: Option<Vec<Tab>>,
    runs: u64,
    headed: bool,
    guided: bool,
    picked_row: usize,
    crumb: Option<String>,
    kept: Option<(usize, Vec<Kind>)>,
    focus: Option<FocusHandle>,
    reads: u64,
    import_when_read: bool,
    last_imports: Vec<(String, SystemTime)>,
    came: Option<Came>,
    left_out: Vec<Kind>,
    list_passwords: Option<PathBuf>,
    again: Option<(usize, Vec<Kind>)>,
    pending: Vec<(u64, u64)>,
}

const KIND_CHIPS: [(&str, &[Kind]); 5] = [
    (
        "Spaces and tabs",
        &[Kind::Spaces, Kind::Favorites, Kind::OpenTabs],
    ),
    ("Bookmarks", &[Kind::Bookmarks, Kind::ReadingList]),
    ("History", &[Kind::History]),
    ("Addresses", &[Kind::Addresses]),
    ("Extensions", &[Kind::Extensions]),
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Came {
    pub(crate) title: SharedString,
    pub(crate) counts: SharedString,
    pub(crate) more: Option<SharedString>,
}

impl EventEmitter<ImportEvent> for ImportView {}

pub fn importable(roots: &Roots) -> Vec<Source> {
    sources::find(roots)
        .into_iter()
        .filter(read::has_any)
        .collect()
}

impl ImportView {
    pub fn new(host: Rc<dyn Host>, skip: bool) -> ImportView {
        let roots = host.roots();
        let sources = importable(&roots);
        let last_imports = (sources.iter())
            .filter_map(|source| Some((source.name(), host.last_import(&source.name())?)))
            .collect();
        let names: Vec<String> = sources.iter().map(Source::name).collect();
        log!("browser: import found {}", names.join(", "));
        ImportView {
            host,
            skip,
            look: Look::settings(true),
            a11y: false,
            sources,
            icons: Vec::new(),
            icons_scale: None,
            step: Step::List,
            switched: None,
            passwords_file: None,
            drawn: None,
            drawn_at: Rc::default(),
            os: roots.os,
            unticked: Vec::new(),
            tiles_shown: None,
            toggled: Vec::new(),
            folders: Folders::default(),
            suggested: None,
            runs: 0,
            headed: false,
            guided: false,
            picked_row: 0,
            crumb: None,
            kept: None,
            focus: None,
            reads: 0,
            import_when_read: false,
            last_imports,
            came: None,
            left_out: Vec::new(),
            list_passwords: None,
            again: None,
            pending: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn came(&self) -> Option<&Came> {
        match self.step {
            Step::Done(_) => self.came.as_ref(),
            _ => None,
        }
    }

    pub fn headed(mut self) -> ImportView {
        self.headed = true;
        self
    }

    pub fn take_keys(&mut self, cx: &mut Context<Self>) {
        self.focus.get_or_insert_with(|| cx.focus_handle());
    }

    pub fn focus(&self) -> Option<FocusHandle> {
        self.focus.clone()
    }

    pub fn look(mut self, look: Look) -> ImportView {
        self.look = look;
        self
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        if self.look != look {
            self.look = look;
            cx.notify();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn running(&self) -> Option<SharedString> {
        match &self.step {
            Step::Running { name, run, .. } => match &run.stalled {
                Some(stalled) => Some(stalled.clone()),
                None => Some(format!("Importing from {name}…").into()),
            },
            Step::Passwords => Some("Importing passwords…".into()),
            _ => None,
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(self.step, Step::List | Step::Done(_)) {
            let (suggested, runs, focus) = (self.suggested.take(), self.runs, self.focus.take());
            let (headed, guided) = (self.headed, self.guided);
            *self = ImportView::new(self.host.clone(), self.skip).look(self.look);
            (self.suggested, self.runs, self.focus) = (suggested, runs, focus);
            (self.headed, self.guided) = (headed, guided);
            cx.notify();
        }
    }

    pub fn crumb(&self) -> Option<SharedString> {
        self.crumb.clone().map(SharedString::from)
    }

    pub fn under_way(&self) -> bool {
        !matches!(self.step, Step::List | Step::Done(_))
    }

    fn import_again(&mut self, cx: &mut Context<Self>) {
        let Step::Cancelled { source, picked, .. } = &self.step else {
            return;
        };
        let (source, picked) = (*source, picked.clone());
        log!("browser: import again");
        self.import_once_more(source, picked, cx);
    }

    fn import_once_more(&mut self, source: usize, picked: Vec<Kind>, cx: &mut Context<Self>) {
        self.kept = Some((source, picked));
        let left_out = std::mem::take(&mut self.folders.left_out);
        self.pick(source, cx);
        self.folders.left_out = left_out;
        self.import_when_read = true;
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        let Some((source, picked)) = self.again.take() else {
            return;
        };
        log!("browser: import retry");
        self.came = None;
        self.import_once_more(source, picked, cx);
    }

    #[cfg(test)]
    pub(crate) fn can_retry(&self) -> bool {
        self.again.is_some() && matches!(self.step, Step::Done(_))
    }

    #[cfg(test)]
    pub(crate) fn keys(&self) -> Option<gpui::FocusHandle> {
        self.focus.clone()
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> Option<usize> {
        self.kept.as_ref().map(|(source, _)| *source)
    }

    pub fn primary(&self) -> Option<&'static str> {
        match &self.step {
            Step::List | Step::Passwords => None,
            Step::Pick { .. } => Some("Import"),
            Step::NoAccess { .. } => Some("Open System Settings"),
            Step::Running { run, .. } => run.stalled.is_some().then_some("Try Again"),
            Step::Cancelled { .. } => Some("Import Again"),
            Step::Done(_) if self.offered().is_some() => Some("Add Favorites"),
            Step::Done(_) => Some("Done"),
        }
    }

    fn offered(&self) -> Option<&[Tab]> {
        self.suggested.as_deref().filter(|tabs| !tabs.is_empty())
    }

    fn control(
        &self,
        id: impl Into<gpui::ElementId>,
        title: &'static str,
    ) -> gpui::Stateful<gpui::Div> {
        self.control_said(id, title, title)
    }

    fn control_said(
        &self,
        id: impl Into<gpui::ElementId>,
        title: &'static str,
        spoken: impl Into<SharedString>,
    ) -> gpui::Stateful<gpui::Div> {
        let control = match self.primary() == Some(title) {
            true => primary(&self.look, id, title),
            false => button(&self.look, id, title),
        };
        control.when(self.a11y, |control| named_button(control, spoken))
    }

    pub fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        match &self.step {
            Step::Pick { .. } | Step::NoAccess { .. } if self.guided => false,
            Step::Running { run, .. } if self.guided && !run.placed => {
                log!("browser: import escape");
                self.stop_bringing(cx);
                true
            }
            Step::Pick { .. } | Step::NoAccess { .. } => {
                log!("browser: import escape");
                self.back(cx);
                true
            }
            Step::Cancelled { .. } if !self.guided => {
                log!("browser: import escape");
                self.done(cx);
                true
            }
            _ => false,
        }
    }

    pub fn guided(mut self) -> ImportView {
        self.guided = true;
        self
    }

    pub fn guide(&self) -> Guide {
        let here = match self.os {
            Os::Mac => "this Mac",
            _ => "this computer",
        };
        let name = |source: usize| {
            self.sources
                .get(source)
                .map(Source::name)
                .unwrap_or_default()
        };
        let app = env!("PRODUCT_NAME");
        let (title, line, button, corner) = match &self.step {
            Step::List => (
                "Bring your stuff".to_string(),
                format!("From a browser on {here}."),
                (!self.sources.is_empty())
                    .then(|| format!("Import from {}", name(self.picked_row))),
                Corner::Skip,
            ),
            Step::Pick { .. } if self.guided && self.import_when_read => (
                "Bring your stuff".to_string(),
                format!("From a browser on {here}."),
                None,
                Corner::Back,
            ),
            Step::Pick { source, .. } => (
                format!("What comes from {}.", name(*source)),
                "All of it, unless you turn something off.".to_string(),
                Some("Import".to_string()),
                Corner::Back,
            ),
            Step::NoAccess { source, .. } => (
                format!("Let {app} read {}.", name(*source)),
                format!(
                    "macOS keeps {}'s bookmarks and history from other apps until you turn on \
                     Full Disk Access.",
                    name(*source)
                ),
                Some("Open System Settings".to_string()),
                Corner::Back,
            ),
            Step::Running {
                source: Some(source),
                run,
                ..
            } if run.stalled.is_some() => {
                let (names, waiting) = &run.unopened;
                let (who, made, has) = match names.len() {
                    1 => (names[0].clone(), "the profile", "it hasn't"),
                    _ => (listed(names), "the profiles", "they haven't"),
                };
                let title = match names.len() {
                    0 => "A profile hasn't opened.".to_string(),
                    1 => format!("{who} hasn't opened."),
                    _ => format!("{who} haven't opened."),
                };
                let line = format!(
                    "{app} made {made} {who} for {} of {}'s Spaces, and {has} opened in {} \
                     seconds.",
                    number(*waiting),
                    name(*source),
                    STALL.as_secs()
                );
                (title, line, Some("Try Again".to_string()), Corner::Skip)
            }
            Step::Running {
                source: Some(source),
                run,
                ..
            } if !run.placed => (
                "Here it comes.".to_string(),
                format!(
                    "From {}. It goes on by itself once your Spaces are in.",
                    name(*source)
                ),
                None,
                Corner::None,
            ),
            Step::Running {
                source: Some(source),
                ..
            } => (
                "Here it comes.".to_string(),
                format!(
                    "From {}. It goes on by itself once your Spaces are in.",
                    name(*source)
                ),
                None,
                Corner::Skip,
            ),
            Step::Cancelled { made, .. } => (
                "Stopped.".to_string(),
                match made {
                    0 => "Nothing came in.".to_string(),
                    1 => "Nothing came in. The Space it made is empty, and importing again fills \
                          it."
                    .to_string(),
                    _ => "Nothing came in. The Spaces it made are empty, and importing again \
                          fills them."
                        .to_string(),
                },
                Some("Import Again".to_string()),
                Corner::Skip,
            ),
            _ => (
                "Bring your stuff".to_string(),
                format!("From a browser on {here}."),
                None,
                Corner::Skip,
            ),
        };
        Guide {
            title,
            line,
            button,
            corner,
        }
    }

    pub fn press(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            view.update(cx, |view, cx| view.pressed(cx)).ok();
        });
    }

    fn pressed(&mut self, cx: &mut Context<Self>) {
        match &self.step {
            Step::List if self.picked_row < self.sources.len() && self.guided => {
                self.import_picked_row(cx)
            }
            Step::List if self.picked_row < self.sources.len() => self.pick(self.picked_row, cx),
            Step::Pick { .. } => self.import(cx),
            Step::NoAccess { .. } => self.host.open_full_disk_access(),
            Step::Running { run, .. } if run.stalled.is_some() => self.try_again(cx),
            Step::Cancelled { .. } => self.import_again(cx),
            _ => {}
        }
    }

    pub fn move_pick(&mut self, by: isize, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::List) || self.sources.is_empty() {
            return;
        }
        let last = self.sources.len() - 1;
        let to = (self.picked_row as isize + by).clamp(0, last as isize) as usize;
        if to != self.picked_row {
            self.picked_row = to;
            cx.notify();
        }
    }

    fn import_picked_row(&mut self, cx: &mut Context<Self>) {
        let (left_out, file) = (self.left_out.clone(), self.list_passwords.clone());
        self.pick(self.picked_row, cx);
        if let Step::Pick {
            picked, passwords, ..
        } = &mut self.step
        {
            picked.retain(|kind| !left_out.contains(kind));
            *passwords = file.map(|file| (file, true));
        }
        self.import(cx);
    }

    fn toggle_chip(&mut self, at: usize, cx: &mut Context<Self>) {
        let (label, kinds) = KIND_CHIPS[at];
        let on = !kinds.iter().any(|kind| self.left_out.contains(kind));
        match on {
            true => self.left_out.extend(kinds.iter().copied()),
            false => self.left_out.retain(|kind| !kinds.contains(kind)),
        }
        log!("browser: import chip {label} {}", !on);
        cx.notify();
    }

    fn toggle_list_passwords(&mut self, cx: &mut Context<Self>) {
        if self.list_passwords.take().is_some() {
            log!("browser: import passwords file left out");
            return cx.notify();
        }
        let view = cx.entity().downgrade();
        let then = Box::new(move |file: Option<PathBuf>, cx: &mut App| {
            view.update(cx, |view, cx| {
                if let Some(file) = file {
                    log!("browser: import passwords file {}", file_name(&file));
                    view.list_passwords = Some(file);
                    cx.notify();
                }
            })
            .ok();
        });
        self.host.clone().choose_file(Exported::Passwords, then, cx);
    }

    pub fn suggested(&self) -> Option<&[Tab]> {
        self.suggested.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn offer(&mut self, tabs: Vec<Tab>) {
        self.suggested = Some(tabs);
    }

    pub fn add_favorites(&self, space: u64, tabs: &[Tab]) {
        let urls: Vec<&str> = tabs.iter().map(|tab| tab.url.as_str()).collect();
        log!("browser: import favorites {}", urls.join(" "));
        for tab in tabs {
            self.host.add_favorite(space, tab);
        }
    }

    pub(crate) fn pick(&mut self, source: usize, cx: &mut Context<Self>) {
        log!("browser: import pick {}", self.sources[source].name());
        let picked = match self.kept.take() {
            Some((kept, picked)) if kept == source => picked,
            _ => read::kinds(&self.sources[source]).to_vec(),
        };
        self.crumb = Some(self.sources[source].name());
        self.again = None;
        self.step = Step::Pick {
            source,
            picked,
            read: None,
            passwords: None,
        };
        self.folders = Folders::default();
        self.unticked.clear();
        self.import_when_read = false;
        self.read_picked(source, cx);
        cx.notify();
    }

    fn read_picked(&mut self, source: usize, cx: &mut Context<Self>) {
        self.reads += 1;
        let id = self.reads;
        let from = self.sources[source].clone();
        let read =
            cx.background_spawn(
                async move { read::read(&from, read::kinds(&from), SystemTime::now()) },
            );
        cx.spawn(async move |view, cx| {
            let found = read.await;
            view.update(cx, |view, cx| view.picked_read(source, id, found, cx))
                .ok();
        })
        .detach();
    }

    fn picked_read(
        &mut self,
        source: usize,
        id: u64,
        found: Result<Found, ReadError>,
        cx: &mut Context<Self>,
    ) {
        let (Step::Pick {
            source: now,
            picked,
            ..
        }
        | Step::NoAccess {
            source: now,
            picked,
            ..
        }) = &self.step
        else {
            return;
        };
        if id != self.reads || *now != source {
            return;
        }
        let picked = picked.clone();
        let again = matches!(self.step, Step::NoAccess { .. });
        let name = self.sources[source].name();
        let found = match found {
            Err(ReadError::NoAccess) if self.os == Os::Mac => {
                return self.wait_for_access(source, picked, again, cx);
            }
            Ok(found) => found,
            Err(error) if self.guided => {
                log!("browser: import from {name} failed: {error}");
                self.import_when_read = false;
                return cx.notify();
            }
            Err(error) => {
                log!("browser: import from {name} failed: {error}");
                self.again = Some((source, picked));
                return self.finish(format!("Couldn't read {name}'s data: {error}."), cx);
            }
        };
        let tally = read::tally(&found, &self.sources[source]);
        if self.folders.open {
            self.folders.names = Some(read::folders(&found, &self.sources[source]));
        }
        log!("browser: import read {name}: {tally:?}");
        log_failed(&name, &found.failed);
        let into = self.profiles_into(&found, source, cx);
        let passwords = match &mut self.step {
            Step::Pick { passwords, .. } => passwords.take(),
            _ => None,
        };
        self.step = Step::Pick {
            source,
            picked,
            read: Some(Box::new(Picked { found, tally, into })),
            passwords,
        };
        if std::mem::take(&mut self.import_when_read) {
            return self.import(cx);
        }
        cx.notify();
    }

    fn wait_for_access(
        &mut self,
        source: usize,
        picked: Vec<Kind>,
        again: bool,
        cx: &mut Context<Self>,
    ) {
        let name = self.sources[source].name();
        let still = if again { " still" } else { "" };
        log!("browser: import from {name}{still} needs full disk access");
        self.step = Step::NoAccess {
            source,
            picked,
            again,
        };
        self.import_when_read &= self.guided;
        let view = cx.entity().downgrade();
        self.host.when_active(Box::new(move |cx| {
            view.update(cx, |view, cx| {
                if matches!(view.step, Step::NoAccess { source: now, .. } if now == source) {
                    view.read_picked(source, cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn profiles_into(
        &self,
        found: &Found,
        source: usize,
        cx: &mut Context<Self>,
    ) -> Vec<(String, bool)> {
        let names: Vec<(String, String)> = (self.sources[source].profiles.iter())
            .map(|profile| (profile.dir.clone(), profile.name.clone()))
            .collect();
        let existing = self.host.existing(cx);
        let plan = plan::plan(found, &names, &existing);
        let name = |profile: ProfileRef| match profile {
            ProfileRef::Existing(id) => (existing.profiles.iter())
                .find(|(each, _)| *each == id)
                .map(|(_, name)| (name.clone(), false)),
            ProfileRef::New(at) => plan.new_profiles.get(at).map(|name| (name.clone(), true)),
        };
        let spaces = plan.spaces.iter().filter_map(|space| match &space.into {
            Target::New { profile, .. } => Some(*profile),
            Target::Existing(id) => (existing.spaces.iter())
                .find(|each| each.id == *id)
                .map(|each| ProfileRef::Existing(each.profile)),
        });
        let rest = (plan.favorites.iter().map(|(profile, _)| *profile))
            .chain(plan.history.iter().map(|(profile, _)| *profile))
            .chain(plan.addresses.iter().map(|(profile, _)| *profile));
        let mut into: Vec<(String, bool)> = Vec::new();
        for each in spaces.chain(rest).filter_map(name) {
            if !into.contains(&each) {
                into.push(each);
            }
        }
        into
    }

    fn choose_picked_passwords(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let then = Box::new(move |file: Option<PathBuf>, cx: &mut App| {
            view.update(cx, |view, cx| {
                if let (Some(file), Step::Pick { passwords, .. }) = (file, &mut view.step) {
                    log!("browser: import passwords file {}", file_name(&file));
                    *passwords = Some((file, true));
                    cx.notify();
                }
            })
            .ok();
        });
        self.host.clone().choose_file(Exported::Passwords, then, cx);
    }

    fn toggle_passwords(&mut self, cx: &mut Context<Self>) {
        if let Step::Pick {
            passwords: Some((_, on)),
            ..
        } = &mut self.step
        {
            *on = !*on;
            cx.notify();
        }
    }

    fn choose_folders(&mut self, cx: &mut Context<Self>) {
        let Step::Pick { source, .. } = self.step else {
            return;
        };
        self.folders.open = !self.folders.open;
        cx.notify();
        if self.folders.names.is_none()
            && let Step::Pick {
                read: Some(read), ..
            } = &self.step
        {
            let choices = read::folders(&read.found, &self.sources[source]);
            log!(
                "browser: import folders {}",
                choices
                    .iter()
                    .map(|choice| choice.label.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            self.folders.names = Some(choices);
        }
    }

    fn toggle_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(choices) = self.folders.names.as_ref() else {
            return;
        };
        let Some(choice) = choices.get(index) else {
            return;
        };
        let left_out = &mut self.folders.left_out;
        if !left_out.remove(&choice.folder) {
            left_out.insert(choice.folder.clone());
        }
        log!(
            "browser: import leaves out {}",
            choices
                .iter()
                .filter(|c| left_out.contains(&c.folder))
                .map(|c| c.label.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        cx.notify();
    }

    pub fn add_offered(&mut self, space: u64, tabs: &[Tab]) {
        if !tabs.is_empty() {
            self.add_favorites(space, tabs);
        }
        self.suggested = Some(Vec::new());
        self.unticked.clear();
    }

    pub fn ticked(&self) -> Vec<Tab> {
        let offered = self.suggested.iter().flatten();
        let ticked = offered.filter(|tab| !self.unticked.contains(&tab.url));
        ticked.cloned().collect()
    }

    pub fn toggle_favorite(&mut self, url: &str, cx: &mut Context<Self>) {
        match self.unticked.iter().position(|each| each == url) {
            Some(at) => {
                self.unticked.remove(at);
            }
            None => self.unticked.push(url.into()),
        }
        self.toggled.retain(|(each, _)| each != url);
        self.toggled.push((url.into(), Instant::now()));
        log!("browser: import unticked {}", self.unticked.join(" "));
        cx.notify();
    }

    pub fn favorite_tiles(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let tabs = self.offered()?.to_vec();
        let (now, still) = (Instant::now(), crate::motion::still(cx));
        let urls: Vec<String> = tabs.iter().map(|tab| tab.url.clone()).collect();
        let shown = match &self.tiles_shown {
            Some((shown, at)) if *shown == urls => *at,
            _ => {
                self.tiles_shown = Some((urls, now));
                now
            }
        };
        let tiles: Vec<tiles::Tile> = (tabs.iter().enumerate())
            .map(|(index, tab)| tiles::Tile {
                name: suggested::site_name(&tab.url),
                on: !self.unticked.contains(&tab.url),
                index,
                shown,
                toggled: (self.toggled.iter())
                    .find(|(url, _)| *url == tab.url)
                    .map(|(_, at)| *at),
            })
            .collect();
        if tiles.iter().any(|tile| tile.moving(now)) {
            window.request_animation_frame();
        } else {
            self.toggled.clear();
        }
        let settings = !self.guided;
        let placed = (tiles.iter().zip(&tabs)).map(|(tile, tab)| {
            let url = tab.url.clone();
            div()
                .id(("import-favorite", tile.index))
                .when(self.a11y, |favorite| {
                    named_check(favorite, tile.name.clone(), tile.on)
                })
                .relative()
                .flex_1()
                .min_w_0()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _, _, cx| view.toggle_favorite(&url, cx)))
                .child(tiles::tile(tile, &self.look, settings, still, now))
                .child(drawn(
                    format!("import-favorite {}", tile.name),
                    self.drawn_at.clone(),
                ))
                .into_any_element()
        });
        let placed: Vec<gpui::AnyElement> = placed.collect();
        let grid = tiles::grid(placed, &self.look, settings);
        Some(
            div()
                .relative()
                .child(grid)
                .child(drawn("import-favorites".into(), self.drawn_at.clone())),
        )
    }

    pub fn add_favorites_title(&self) -> SharedString {
        match self.ticked().len() {
            0 => "Add Favorites".into(),
            1 => "Add 1 Favorite".into(),
            count => format!("Add {count} Favorites").into(),
        }
    }

    fn add_ticked(&mut self, cx: &mut Context<Self>) {
        let ticked = self.ticked();
        let existing = self.host.existing(cx);
        let start = existing.profiles.first().map(|(id, _)| *id);
        let space = existing
            .spaces
            .iter()
            .find(|space| Some(space.profile) == start);
        let (Some(space), Step::Done(said)) = (space, &self.step) else {
            return;
        };
        if ticked.is_empty() {
            return;
        }
        let added = match ticked.len() {
            1 => format!("{said} 1 favorite added."),
            count => format!("{said} {count} favorites added."),
        };
        self.add_offered(space.id, &ticked);
        self.step = Step::Done(added.into());
        cx.notify();
    }

    fn add_extension(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(extension) = extensions::take(id) {
            log!("browser: import add extension {id}");
            self.host.open_store_page(&extension.store_page());
            cx.notify();
        }
    }

    fn toggle(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Step::Pick { picked, .. } = &mut self.step {
            match picked.iter().position(|each| *each == kind) {
                Some(at) => {
                    picked.remove(at);
                }
                None => picked.push(kind),
            }
            self.switched = Some((kind, crate::motion::start(cx)));
            cx.notify();
        }
    }

    pub(crate) fn import(&mut self, cx: &mut Context<Self>) {
        let Step::Pick {
            source,
            picked,
            read,
            passwords,
        } = &self.step
        else {
            return;
        };
        let Some(read) = read else {
            self.import_when_read = true;
            return;
        };
        let (source, picked) = (*source, picked.clone());
        let from = self.sources[source].clone();
        let kept = read::keep(&read.found, &from, &picked);
        let passwords_file = (passwords.as_ref())
            .filter(|(_, on)| *on)
            .map(|(file, _)| file.clone());
        let left_out = self.folders.left_out.clone();
        let id = self.new_run();
        self.step = Step::Running {
            source: Some(source),
            name: from.name(),
            run: Run {
                id,
                passwords_file,
                picked: picked.clone(),
                ..Run::default()
            },
        };
        self.suggested = None;
        cx.notify();
        if let Some(mut found) = kept {
            read::leave_out(&mut found, &left_out);
            return self.read(from, picked, Ok(found), cx);
        }
        let read = cx.background_spawn(async move {
            let mut found = read::read(&from, &picked, SystemTime::now());
            if let Ok(found) = &mut found {
                read::leave_out(found, &left_out);
            }
            (from, picked, found)
        });
        cx.spawn(async move |view, cx| {
            let (from, picked, found) = read.await;
            view.update(cx, |view, cx| {
                if view.is_run(id) {
                    view.read(from, picked, found, cx)
                }
            })
            .ok();
        })
        .detach();
    }

    fn read(
        &mut self,
        from: Source,
        picked: Vec<Kind>,
        found: Result<Found, ReadError>,
        cx: &mut Context<Self>,
    ) {
        let Step::Running {
            source: Some(source),
            name,
            ..
        } = &self.step
        else {
            return;
        };
        let (source, name) = (*source, name.clone());
        let found = match found {
            Ok(found) => found,
            Err(ReadError::NoAccess) if self.os == Os::Mac => {
                return self.wait_for_access(source, picked, false, cx);
            }
            Err(error) => {
                log!("browser: import from {name} failed: {error}");
                self.again = Some((source, picked));
                return self.finish(format!("Couldn't read {name}'s data: {error}."), cx);
            }
        };
        let names: Vec<(String, String)> = (from.profiles.iter())
            .map(|profile| (profile.dir.clone(), profile.name.clone()))
            .collect();
        self.bring(&names, found, cx);
    }

    fn bring(&mut self, names: &[(String, String)], found: Found, cx: &mut Context<Self>) {
        let Step::Running { name, .. } = &self.step else {
            return;
        };
        let name = name.clone();
        let mut existing = self.host.existing(cx);
        let pending = std::mem::take(&mut self.pending);
        for space in &mut existing.spaces {
            if let Some(&(_, profile)) = pending.iter().find(|(each, _)| *each == space.id) {
                space.profile = profile;
            }
        }
        let plan = plan::plan(&found, names, &existing);
        let counts = plan.counts();
        let start = existing.profiles.first().map(|(id, _)| *id);
        let here: Vec<String> = (existing.favorites.iter())
            .filter(|(profile, _)| Some(*profile) == start)
            .map(|(_, url)| url.clone())
            .collect();
        let history = (found.history.iter())
            .find(|(profile, _)| *profile == FromProfile::Default)
            .map_or(&[][..], |(_, pages)| &pages[..]);
        let suggested = match plan.favorites.is_empty() {
            true => suggested::favorites(history, &here),
            false => Vec::new(),
        };
        let urls: Vec<&str> = suggested.iter().map(|tab| tab.url.as_str()).collect();
        log!("browser: import suggests {}", urls.join(" "));
        self.suggested = Some(suggested);
        cx.emit(ImportEvent::Started);
        let listed = found
            .extensions
            .iter()
            .filter(|each| !each.blocks_ads())
            .count();
        if !found.extensions.is_empty() {
            let ids: Vec<&str> = found
                .extensions
                .iter()
                .map(|each| each.id.as_str())
                .collect();
            log!("browser: import lists extensions {}", ids.join(" "));
            extensions::list(&name, found.extensions);
        }
        log!(
            "browser: import from {name}: {} Spaces, {} pinned tabs, {} open tabs, {} favorites, {} \
             pages, {} addresses",
            counts.spaces,
            counts.pinned,
            counts.today,
            counts.favorites,
            counts.pages,
            counts.addresses
        );
        log!(
            "browser: import from {name}: {} link rules",
            counts.link_rules
        );
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        run.listed = listed;
        run.failed = found.failed;
        if plan.is_empty() {
            run.placed = true;
            cx.emit(ImportEvent::Placed);
            return self.import_run_passwords(cx);
        }
        if !self.host.can_place() {
            self.pending = pending;
            return self.no_window(cx);
        }
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        run.counts = counts;
        run.cards = arrival::cards(&plan, &existing, Instant::now());
        let names: Vec<&str> = run.cards.iter().map(|card| card.name.as_str()).collect();
        log!("browser: import cards {}", names.join(", "));
        run.job = Some(Job::start_after(plan, &*self.host, &pending));
        self.advance(cx);
    }

    fn new_run(&mut self) -> u64 {
        self.runs += 1;
        self.runs
    }

    fn is_run(&self, id: u64) -> bool {
        matches!(&self.step, Step::Running { run, .. } if run.id == id)
    }

    fn advance(&mut self, cx: &mut Context<Self>) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        let Some(job) = run.job.take_if(|job| job.ready(&*self.host)) else {
            if run.job.is_none() {
                return;
            }
            if !run.watching {
                run.watching = true;
                let (view, id) = (cx.entity().downgrade(), run.id);
                self.host.when_spaces_change(Box::new(move |cx| {
                    view.update(cx, |view, cx| view.spaces_changed(id, cx)).ok();
                }));
            }
            if run.stall.is_none() && run.stalled.is_none() {
                run.stall = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(STALL).await;
                    view.update(cx, |view, cx| view.stall(cx)).ok();
                }));
            }
            return;
        };
        if !self.host.can_place() {
            run.job = Some(job);
            return self.no_window(cx);
        }
        (run.stall, run.stalled, run.placed) = (None, None, true);
        cx.emit(ImportEvent::Placed);
        let later = job.finish(&*self.host, cx);
        run.missed = later.missed;
        let now = Instant::now();
        run.placed_at = Some(now);
        for card in &mut run.cards {
            (card.placed, card.done) = (card.total, Some(now));
        }
        type Count = fn(&mut Run) -> (&mut usize, &mut usize);
        let then = |count: Count, cx: &mut Context<Self>| {
            let view = cx.entity().downgrade();
            Box::new(move |added, cx: &mut App| {
                view.update(cx, |view, cx| view.added(count, added, cx))
                    .ok();
            })
        };
        for (profile, pages) in later.history {
            let then = then(|run| (&mut run.pages, &mut run.history_left), cx);
            if self.host.add_history(profile, &pages, then) {
                run.history_left += 1;
            }
        }
        for (profile, addresses) in later.addresses {
            let then = then(|run| (&mut run.addresses, &mut run.addresses_left), cx);
            if self.host.add_addresses(profile, &addresses, then) {
                run.addresses_left += 1;
            }
        }
        self.import_run_passwords(cx);
    }

    fn import_run_passwords(&mut self, cx: &mut Context<Self>) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        if let Some(file) = run.passwords_file.take() {
            let (view, id, chosen) = (cx.entity().downgrade(), run.id, file.clone());
            let then = Box::new(move |passwords: Passwords, cx: &mut App| {
                view.update(cx, |view, cx| {
                    view.run_passwords(id, &chosen, passwords, cx)
                })
                .ok();
            });
            match self.host.import_passwords(&file, then) {
                true => {
                    log!("browser: import passwords");
                    run.passwords_left = true;
                }
                false => run.passwords_said = Some("The passwords couldn't be imported.".into()),
            }
        }
        match run.left() {
            0 => self.complete(cx),
            _ => cx.notify(),
        }
    }

    fn run_passwords(
        &mut self,
        id: u64,
        file: &Path,
        passwords: Passwords,
        cx: &mut Context<Self>,
    ) {
        let into = self.host.passwords_profile();
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        if run.id != id {
            return;
        }
        run.passwords_left = false;
        run.passwords_said = Some(passwords_summary(file, passwords, into.as_deref()));
        if matches!(passwords, Passwords::Imported { .. }) {
            self.passwords_file = Some(file.to_path_buf());
        }
        match run.left() {
            0 => self.complete(cx),
            _ => cx.notify(),
        }
    }

    fn spaces_changed(&mut self, id: u64, cx: &mut Context<Self>) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        if run.id == id {
            run.watching = false;
            self.advance(cx);
        }
    }

    fn stall(&mut self, cx: &mut Context<Self>) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        let Some(job) = &run.job else {
            return;
        };
        let unopened = job.unopened(&*self.host);
        let names: Vec<String> = unopened.iter().map(|(name, _)| name.to_string()).collect();
        let waiting: usize = unopened.iter().map(|(_, spaces)| spaces).sum();
        let seconds = STALL.as_secs();
        let said = match names.len() {
            0 => format!("A profile hasn't opened in {seconds} seconds, so the import waits."),
            1 if waiting == 1 => format!(
                "{} hasn't opened in {seconds} seconds, so its Space waits.",
                names[0]
            ),
            1 => format!(
                "{} hasn't opened in {seconds} seconds, so its {} wait.",
                names[0],
                spaces(waiting)
            ),
            _ => format!(
                "{} haven't opened in {seconds} seconds, so their {} wait.",
                listed(&names),
                spaces(waiting)
            ),
        };
        run.unopened = (names, waiting);
        log!("browser: import stalled: {said}");
        run.stalled = Some(said.into());
        cx.notify();
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        let Some(job) = run.job.as_ref().filter(|_| run.stalled.is_some()) else {
            return;
        };
        log!("browser: import tries again");
        job.retry(&*self.host);
        (run.stall, run.stalled) = (None, None);
        cx.notify();
        self.advance(cx);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let Step::Running { name, run, .. } = &self.step else {
            return;
        };
        if run.placed {
            return;
        }
        let made = run.job.as_ref().map_or(0, Job::made);
        let pending = run.job.as_ref().map_or_else(Vec::new, Job::pending);
        log!("browser: import stopped");
        let said = stopped(made);
        let Step::Running {
            source: Some(source),
            run,
            ..
        } = &self.step
        else {
            let _ = name;
            return self.finish(said, cx);
        };
        let (source, picked) = (*source, run.picked.clone());
        let cards = run.cards.iter().filter(|card| card.made).cloned().collect();
        self.pending = pending;
        cx.emit(ImportEvent::Finished(said.clone()));
        self.step = Step::Cancelled {
            source,
            picked,
            made,
            cards,
        };
        cx.notify();
    }

    fn added(
        &mut self,
        count: fn(&mut Run) -> (&mut usize, &mut usize),
        added: usize,
        cx: &mut Context<Self>,
    ) {
        let Step::Running { run, .. } = &mut self.step else {
            return;
        };
        let (count, left) = count(run);
        *count += added;
        *left = left.saturating_sub(1);
        match run.left() {
            0 => self.complete(cx),
            _ => cx.notify(),
        }
    }

    fn no_window(&mut self, cx: &mut Context<Self>) {
        let Step::Running { run, source, .. } = &self.step else {
            return;
        };
        let made = run.job.as_ref().map_or(0, Job::made);
        if let Some(job) = &run.job {
            self.pending = job.pending();
        }
        self.again = source.map(|source| (source, run.picked.clone()));
        log!("browser: import found no window to place into");
        let app = env!("PRODUCT_NAME");
        let filled = match made {
            0 => String::new(),
            1 => " The Space it made is empty, and trying again fills it.".into(),
            made => format!(
                " The {} it made are empty, and trying again fills them.",
                spaces(made)
            ),
        };
        let said = format!(
            "Nothing came in: {app} imports only into a regular window, never a private one. \
             Open one, then try again.{filled}"
        );
        self.finish(said, cx);
    }

    fn complete(&mut self, cx: &mut Context<Self>) {
        let Step::Running { name, run, source } = &self.step else {
            return;
        };
        let from = source.and_then(|source| self.sources.get(source));
        let trouble = trouble(&run.failed, run.missed, from);
        if trouble.is_some() {
            self.again = source.map(|source| (source, run.picked.clone()));
        }
        if let Some(source) = source.and_then(|source| self.sources.get(source)) {
            let (name, now) = (source.name(), SystemTime::now());
            log!("browser: import kept {name}");
            self.host.imported(&name, now);
            self.last_imports.retain(|(each, _)| *each != name);
            self.last_imports.push((name, now));
        }
        let counts = Counts {
            pages: run.pages,
            addresses: run.addresses,
            ..run.counts
        };
        let said = match (&trouble, came(counts)) {
            (Some(_), None) if run.listed == 0 => format!("Nothing came in from {name}.").into(),
            _ => summary(name, counts, run.listed),
        };
        let more: Vec<&str> = [trouble.as_deref(), run.passwords_said.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let more = (!more.is_empty()).then(|| SharedString::from(more.join(" ")));
        let came = (!counted_parts(counts).is_empty()).then(|| Came {
            title: format!("{name} came in").into(),
            counts: counted_parts(counts).join(" · ").into(),
            more: more.clone(),
        });
        let said = match &more {
            Some(more) => format!("{said} {more}").into(),
            None => said,
        };
        self.finish_with(said, came, cx);
    }

    fn finish(&mut self, said: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.finish_with(said, None, cx);
    }

    fn finish_with(
        &mut self,
        said: impl Into<SharedString>,
        came: Option<Came>,
        cx: &mut Context<Self>,
    ) {
        self.came = came;
        let said = said.into();
        log!("browser: import done: {said}");
        self.step = Step::Done(said.clone());
        cx.emit(ImportEvent::Finished(said));
        cx.notify();
    }

    pub(crate) fn choose_passwords(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let then = Box::new(move |file: Option<PathBuf>, cx: &mut App| {
            if let Some(file) = file {
                view.update(cx, |view, cx| view.import_passwords(file, cx))
                    .ok();
            }
        });
        self.host.clone().choose_file(Exported::Passwords, then, cx);
    }

    fn choose_bookmarks(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let then = Box::new(move |file: Option<PathBuf>, cx: &mut App| {
            if let Some(file) = file {
                view.update(cx, |view, cx| view.import_bookmarks(file, cx))
                    .ok();
            }
        });
        self.host.clone().choose_file(Exported::Bookmarks, then, cx);
    }

    fn import_bookmarks(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::List) {
            return;
        }
        let name = file_name(&file);
        log!("browser: import bookmarks file {name}");
        self.crumb = Some(name.clone());
        let id = self.new_run();
        self.step = Step::Running {
            source: None,
            name: name.clone(),
            run: Run {
                id,
                ..Run::default()
            },
        };
        self.suggested = None;
        cx.notify();
        let read = cx.background_spawn(async move {
            let bytes = std::fs::read(&file).map_err(|error| error.to_string())?;
            html::bookmarks(&String::from_utf8_lossy(&bytes))
        });
        cx.spawn(async move |view, cx| {
            let pinned = read.await;
            view.update(cx, |view, cx| match pinned {
                _ if !view.is_run(id) => {}
                Ok(pinned) => {
                    let space = found::Space {
                        from: found::SpaceFrom::Bookmarks,
                        name: "Bookmarks".into(),
                        profile: FromProfile::Default,
                        icon: String::new(),
                        theme: None,
                        pinned,
                        today: vec![],
                    };
                    let found = Found {
                        spaces: vec![space],
                        ..Found::default()
                    };
                    view.bring(&[], found, cx);
                }
                Err(error) => {
                    log!("browser: import from {name} failed: {error}");
                    view.finish(format!("Couldn't import {name}: {error}."), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn import_passwords(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::List) {
            return;
        }
        self.suggested = None;
        let view = cx.entity().downgrade();
        let chosen = file.clone();
        let then = Box::new(move |passwords: Passwords, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.passwords_imported(&chosen, passwords, cx)
            })
            .ok();
        });
        if !self.host.import_passwords(&file, then) {
            return self.finish("The passwords couldn't be imported.", cx);
        }
        log!("browser: import passwords");
        self.crumb = Some(file_name(&file));
        self.step = Step::Passwords;
        cx.notify();
    }

    fn passwords_imported(&mut self, file: &Path, passwords: Passwords, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::Passwords) {
            return;
        }
        let into = self.host.passwords_profile();
        if matches!(passwords, Passwords::Imported { .. }) {
            self.passwords_file = Some(file.to_path_buf());
        }
        let came = passwords_came(passwords, into.as_deref());
        let said = passwords_summary(file, passwords, into.as_deref());
        self.finish_with(said, came, cx);
    }

    pub(crate) fn delete_passwords_file(&mut self, cx: &mut Context<Self>) {
        let (Some(file), Step::Done(said)) = (self.passwords_file.take(), &self.step) else {
            return;
        };
        let name = file_name(&file);
        let (said, gone) = match std::fs::remove_file(&file) {
            Ok(()) => {
                log!("browser: import deleted the passwords file");
                (
                    format!("{said} {name} is deleted."),
                    format!("{name} is deleted."),
                )
            }
            Err(error) => (
                format!("{said} {name} couldn't be deleted: {error}."),
                format!("{name} couldn't be deleted: {error}."),
            ),
        };
        if let Some(came) = &mut self.came {
            came.more = Some(gone.into());
        }
        self.step = Step::Done(said.into());
        cx.notify();
    }

    pub(crate) fn done(&mut self, cx: &mut Context<Self>) {
        self.passwords_file = None;
        self.came = None;
        self.again = None;
        self.pending.clear();
        self.step = Step::List;
        self.crumb = None;
        cx.emit(ImportEvent::Done);
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let list = std::mem::replace(&mut self.step, Step::List);
        if let Step::Pick { source, picked, .. } | Step::NoAccess { source, picked, .. } = list {
            self.kept = Some((source, picked));
        }
        self.crumb = None;
        cx.notify();
    }

    fn no_access(&self, source: usize, again: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let look = &self.look;
        let name = self.sources[source].name();
        let app = env!("PRODUCT_NAME");
        let open = self
            .control("import-full-disk-access", "Open System Settings")
            .on_click(cx.listener(|view, _, _, _| view.host.open_full_disk_access()));
        let open = div().relative().child(open).child(drawn(
            "import-full-disk-access".into(),
            self.drawn_at.clone(),
        ));
        let back = self
            .control("import-back", "Back")
            .on_click(cx.listener(|view, _, _, cx| view.back(cx)));
        let step = |number: usize, said: gpui::AnyElement| {
            let number = div()
                .flex_none()
                .size(px(STEP))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(look.control)
                .text_size(px(text::SMALL))
                .child(number.to_string());
            frame().gap(px(CONTROL_GAP)).child(number).child(said)
        };
        let turn_on = div()
            .flex()
            .items_center()
            .gap(px(CONTROL_GAP))
            .child(format!("Turn on {app}"))
            .child(switch(look, true, 1., look.on));
        let steps = [
            step(
                1,
                "Open System Settings › Privacy & Security › Full Disk Access".into_any_element(),
            ),
            step(2, turn_on.into_any_element()),
            step(
                3,
                "Come back here. The import goes on by itself.".into_any_element(),
            ),
        ];
        let mark = match again {
            true => svg()
                .path("icons/circle-alert.svg")
                .size(px(DISCLOSURE_GLYPH))
                .text_color(look.detail)
                .into_any_element(),
            false => div()
                .size(px(DOT))
                .rounded_full()
                .bg(look.detail)
                .into_any_element(),
        };
        let status = div()
            .px(px(ROW_X))
            .flex()
            .items_center()
            .gap(px(CONTROL_GAP))
            .text_color(look.detail)
            .child(mark)
            .child(access_said(again));
        div()
            .flex()
            .flex_col()
            .gap(px(BOX_GAP))
            .when(!self.guided, |view| {
                view.child(line(format!(
                    "macOS keeps {name}'s bookmarks and history from other apps until you turn on \
                     Full Disk Access."
                )))
            })
            .child(group(look, steps))
            .child(status)
            .when(!self.guided, |view| {
                view.child(buttons([back.into_any_element(), open.into_any_element()]))
            })
            .into_any_element()
    }

    #[cfg(test)]
    pub(crate) fn cards(&self) -> Vec<(String, (String, bool), usize, usize, bool)> {
        let Step::Running { run, .. } = &self.step else {
            return Vec::new();
        };
        (run.cards.iter())
            .map(|card| {
                let done = card.done.is_some();
                (
                    card.name.clone(),
                    card.profile.clone(),
                    card.placed,
                    card.total,
                    done,
                )
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn held_and_stopped(&self) -> (Vec<String>, Vec<String>) {
        let names = |cards: &mut dyn Iterator<Item = &arrival::Card>| {
            cards.map(|card| card.name.clone()).collect()
        };
        match &self.step {
            Step::Running { run, .. } => {
                let stalled = stalled(run);
                let came = Instant::now() + Duration::from_secs(5);
                let held = |card: &&arrival::Card| {
                    let held = card.held(&stalled);
                    held && !card.moving(came, held)
                };
                (names(&mut run.cards.iter().filter(held)), Vec::new())
            }
            Step::Cancelled { cards, .. } => (Vec::new(), names(&mut cards.iter())),
            _ => (Vec::new(), Vec::new()),
        }
    }

    fn arrival(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (look, settings, still) = (self.look, !self.guided, crate::motion::still(cx));
        let Step::Running { run, .. } = &mut self.step else {
            return None;
        };
        if run.cards.is_empty() {
            return None;
        }
        let now = Instant::now();
        let adding = run.history_left + run.addresses_left > 0;
        let stalled = stalled(run);
        let moving = |card: &arrival::Card| card.moving(now, card.held(&stalled));
        if run.cards.iter().any(moving) || (adding && !still) {
            window.request_animation_frame();
        }
        let showing = arrival::Showing::Running { stalled: &stalled };
        let cards = arrival::draw(&mut run.cards, &look, settings, still, now, showing);
        let counts = run.counts;
        let since = run.placed_at.unwrap_or(now);
        let following: Vec<&str> = [
            (counts.favorites > 0).then_some("favorites"),
            (counts.pages > 0).then_some("history"),
            (counts.addresses > 0).then_some("addresses"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let follow = (!run.placed && stalled.is_empty() && !following.is_empty()).then(|| {
            let what = match following.as_slice() {
                [one] => one.to_string(),
                [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
                [] => String::new(),
            };
            let mut what = what;
            what[..1].make_ascii_uppercase();
            line(format!("{what} follow once the Spaces are in."))
                .text_size(px(text::SMALL))
                .text_color(look.detail)
        });
        let stage = |left: usize, adding: String, came: usize| match left {
            0 => arrival::Stage::In(grouped(came).into()),
            _ => arrival::Stage::Adding(adding.into()),
        };
        let mut rows = Vec::new();
        if run.placed && counts.favorites > 0 {
            let stage = stage(0, String::new(), counts.favorites);
            rows.push(arrival::stage_row(
                &look,
                glyph(Kind::Favorites),
                "Favorites",
                &stage,
                still,
                now,
                since,
            ));
        }
        if run.placed && counts.pages > 0 {
            let adding = format!("Adding {} pages…", grouped(counts.pages));
            let stage = stage(run.history_left, adding, run.pages);
            rows.push(arrival::stage_row(
                &look,
                glyph(Kind::History),
                "History",
                &stage,
                still,
                now,
                since,
            ));
        }
        if run.placed && counts.addresses > 0 {
            let stage = stage(run.addresses_left, "Adding…".into(), run.addresses);
            rows.push(arrival::stage_row(
                &look,
                glyph(Kind::Addresses),
                "Addresses",
                &stage,
                still,
                now,
                since,
            ));
        }
        let rows = arrival::stages(&look, rows);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(BOX_GAP))
                .child(cards)
                .children(rows)
                .children(follow),
        )
    }

    fn stopped_cards(&mut self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (look, settings, still) = (self.look, !self.guided, crate::motion::still(cx));
        let Step::Cancelled { cards, .. } = &mut self.step else {
            return None;
        };
        let showing = arrival::Showing::Stopped;
        (!cards.is_empty())
            .then(|| arrival::draw(cards, &look, settings, still, Instant::now(), showing))
    }

    #[cfg(test)]
    pub(crate) fn access(&self) -> Option<String> {
        match self.step {
            Step::NoAccess { again, .. } => Some(access_said(again)),
            _ => None,
        }
    }

    fn list(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let list = div().flex().flex_col().gap(px(BOX_GAP));
        let list = match self.sources.is_empty() {
            true => list.child(line(
                "No browser to import from was found on this computer.",
            )),
            false => list.child(self.browsers(cx)).children(self.kind_chips(cx)),
        };
        let extensions = self.extensions_box(cx);
        let files = match self.guided {
            true => self.file_links(cx),
            false => self.files(cx),
        };
        list.children(extensions).child(files).into_any_element()
    }

    fn kind_chips(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let look = &self.look;
        let source = self.sources.get(self.picked_row).filter(|_| self.guided)?;
        let kinds = read::kinds(source);
        let fill = look.ink.opacity(KIND_CHIP_FILL);
        let chip = |id: gpui::ElementId, label: &'static str, on: bool| {
            div()
                .id(id)
                .when(self.a11y, |chip| named_check(chip, label, on))
                .relative()
                .flex_none()
                .h(px(KIND_CHIP_HEIGHT))
                .px(px(KIND_CHIP_INSET))
                .flex()
                .items_center()
                .rounded_full()
                .text_size(px(KIND_CHIP_TEXT))
                .line_height(px(KIND_CHIP_LINE))
                .when(on, |chip| chip.bg(fill).text_color(look.ink))
                .when(!on, |chip| {
                    chip.border_1().border_color(fill).text_color(look.detail)
                })
                .child(label)
                .child(drawn(format!("import-chip {label}"), self.drawn_at.clone()))
        };
        let chips = KIND_CHIPS
            .iter()
            .enumerate()
            .filter_map(|(at, (label, of))| {
                let has: Vec<Kind> = of
                    .iter()
                    .copied()
                    .filter(|kind| kinds.contains(kind))
                    .collect();
                if has.is_empty() {
                    return None;
                }
                let on = !has.iter().any(|kind| self.left_out.contains(kind));
                Some(
                    chip(("import-chip", at).into(), label, on)
                        .on_click(cx.listener(move |view, _, _, cx| view.toggle_chip(at, cx))),
                )
            });
        let passwords = chip(
            "import-chip-passwords".into(),
            "Passwords, from a file…",
            self.list_passwords.is_some(),
        )
        .on_click(cx.listener(|view, _, _, cx| view.toggle_list_passwords(cx)));
        let label = div()
            .text_size(px(KINDS_LABEL))
            .line_height(px(KINDS_LABEL_LINE))
            .text_color(look.detail)
            .child("What comes with you");
        let wrap = div()
            .flex()
            .flex_wrap()
            .gap(px(KIND_CHIP_GAP))
            .children(chips)
            .child(passwords);
        Some(
            div()
                .pt(px(KINDS_TOP - BOX_GAP))
                .flex()
                .flex_col()
                .gap(px(KINDS_LABEL_GAP))
                .child(label)
                .child(wrap),
        )
    }

    fn extensions_box(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let look = &self.look;
        let listed = extensions::listed();
        if listed.extensions.is_empty() {
            return None;
        }
        let (blockers, extensions): (Vec<_>, Vec<_>) =
            listed.extensions.iter().partition(|each| each.blocks_ads());
        let rows = extensions.iter().enumerate().map(|(index, extension)| {
            let id = extension.id.clone();
            let at = drawn(
                format!("import-add-extension {}", extension.id),
                self.drawn_at.clone(),
            );
            let spoken = format!("Add {}…", extension.name);
            let add = button(look, ("import-add-extension", index), "Add…")
                .when(self.a11y, |add| named_button(add, spoken))
                .relative()
                .child(at)
                .on_click(cx.listener(move |view, _, _, cx| view.add_extension(&id, cx)))
                .into_any_element();
            row(extension.name.clone(), add)
        });
        let mut rows: Vec<gpui::Div> = rows.collect();
        let names: Vec<String> = blockers.iter().map(|each| each.name.clone()).collect();
        let ids: Vec<String> = blockers.iter().map(|each| each.id.clone()).collect();
        if !blockers.is_empty() {
            let spoken = format!("Add {} Anyway", self::listed(&names));
            let anyway = button(look, "import-add-ad-blocker", "Add Anyway");
            let anyway = anyway.when(self.a11y, |anyway| named_button(anyway, spoken));
            let anyway = anyway.on_click(cx.listener(move |view, _, _, cx| {
                for id in &ids {
                    view.add_extension(id, cx);
                }
            }));
            let said = format!("{} blocks ads itself", env!("PRODUCT_NAME"));
            rows.push(detailed_row(
                look,
                self::listed(&names),
                said,
                Some(anyway.into_any_element()),
            ));
        }
        let heading = line("Extensions to add from the Chrome Web Store").text_color(look.heading);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(HEADER_GAP))
                .child(heading)
                .child(group(look, rows)),
        )
    }

    fn folder_chooser(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let folders = &self.folders;
        let glyph = match folders.open {
            true => "icons/chevron-up.svg",
            false => "icons/chevron-down.svg",
        };
        let disclosure = div()
            .id("import-choose-folders")
            .when(self.a11y, |disclosure| {
                named_button(disclosure, "Choose Folders").aria_expanded(folders.open)
            })
            .relative()
            .child(drawn("import-choose-folders".into(), self.drawn_at.clone()))
            .px(px(ROW_X))
            .flex()
            .items_center()
            .gap(px(DISCLOSURE_GAP))
            .text_color(look.detail)
            .on_click(cx.listener(|view, _, _, cx| view.choose_folders(cx)))
            .child("Choose folders")
            .child(
                svg()
                    .path(glyph)
                    .size(px(DISCLOSURE_GLYPH))
                    .text_color(look.detail),
            );
        let names = folders.open.then_some(folders.names.as_deref());
        let chosen = match names {
            None => None,
            Some(None) => Some(line("Reading the folders…").text_color(look.detail)),
            Some(Some([])) => Some(line("No folders to choose from.").text_color(look.detail)),
            Some(Some(names)) => {
                let rows = names.iter().enumerate().map(|(index, choice)| {
                    let on = !folders.left_out.contains(&choice.folder);
                    let name = &choice.label;
                    div()
                        .id(("import-folder", index))
                        .when(self.a11y, |folder| named_check(folder, name.clone(), on))
                        .relative()
                        .child(drawn(
                            format!("import-folder {name}"),
                            self.drawn_at.clone(),
                        ))
                        .on_click(cx.listener(move |view, _, _, cx| view.toggle_folder(index, cx)))
                        .child(checked_row(look, on, name.clone(), look.on, look.knob_on))
                });
                Some(group(look, rows.map(|row| div().child(row))))
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(BOX_GAP))
            .child(disclosure)
            .children(chosen)
    }

    fn favorites_offer(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let here = match self.os {
            Os::Mac => "this Mac",
            _ => "this computer",
        };
        let tiles = self.favorite_tiles(window, cx)?;
        let said = format!("Worked out on {here}. Nothing is sent anywhere.");
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(HEADER_GAP))
                .child(line("Favorites from your history").text_color(self.look.heading))
                .child(tiles)
                .child(
                    line(said)
                        .text_size(px(text::SMALL))
                        .text_color(self.look.detail),
                ),
        )
    }

    pub(crate) fn row_line(&self, source: &Source) -> String {
        let profiles: Vec<&str> = match source.profiles.len() {
            0 | 1 => Vec::new(),
            _ => (source.profiles.iter())
                .map(|profile| profile.name.as_str())
                .collect(),
        };
        let last = (self.last_imports.iter())
            .find(|(name, _)| *name == source.name())
            .map(|(_, at)| *at);
        match last {
            None => profiles.join(", "),
            Some(at) => {
                let when = imported_when(at, SystemTime::now());
                let said = format!("imported {when}; again brings only what's new");
                match profiles.is_empty() {
                    true => said,
                    false => format!("{} · {said}", profiles.join(", ")),
                }
            }
        }
    }

    pub(crate) fn row_button(&self, source: &Source) -> &'static str {
        match self
            .last_imports
            .iter()
            .any(|(name, _)| *name == source.name())
        {
            true => "Import Again…",
            false => "Import…",
        }
    }

    fn browsers(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let rows = self.sources.iter().enumerate().map(|(index, source)| {
            let line = self.row_line(source);
            let at = drawn(
                format!("import-from {}", source.name()),
                self.drawn_at.clone(),
            );
            if self.guided {
                return self.guided_row(index, source, line, at, cx);
            }
            let title = self.row_button(source);
            let spoken = format!("{} from {}…", title.trim_end_matches('…'), source.name());
            let choose = button(look, ("import-from", index), title)
                .when(self.a11y, |choose| named_button(choose, spoken))
                .relative()
                .child(at)
                .on_click(cx.listener(move |view, _, _, cx| view.pick(index, cx)))
                .into_any_element();
            let line = (!line.is_empty()).then(|| line.into());
            frame()
                .child(self.app_plate(index))
                .child(self.row_words(source, line))
                .child(end([choose]))
        });
        group(look, rows)
    }

    fn ask_icons(&mut self, scale: f32) {
        if self.icons_scale == Some(scale) {
            return;
        }
        let pixels = (GLYPH_PLATE * scale).round() as u32;
        self.icons = (self.sources.iter())
            .map(|source| self.host.app_icon(source, pixels))
            .collect();
        self.icons_scale = Some(scale);
        let iconed: Vec<String> = (self.sources.iter().zip(&self.icons))
            .filter(|(_, icon)| icon.is_some())
            .map(|(source, _)| source.name())
            .collect();
        log!("browser: import icons {pixels} px: {}", iconed.join(", "));
    }

    fn app_plate(&self, index: usize) -> gpui::AnyElement {
        match self.icons.get(index).cloned().flatten() {
            Some(icon) => gpui::img(icon)
                .flex_none()
                .size(px(GLYPH_PLATE))
                .mr(px(GLYPH_PLATE_GAP))
                .into_any_element(),
            None => glyph_plate(&self.look, "icons/globe.svg", false).into_any_element(),
        }
    }

    fn row_words(&self, source: &Source, line: Option<SharedString>) -> gpui::Div {
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(words(&self.look, source.name(), line))
            .child(drawn(
                format!("import-name {}", source.name()),
                self.drawn_at.clone(),
            ))
    }

    fn guided_row(
        &self,
        index: usize,
        source: &Source,
        line: String,
        at: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let look = &self.look;
        let picked = index == self.picked_row;
        let tick = div()
            .flex_none()
            .size(px(BADGE))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(picked, |tick| {
                tick.bg(look.ink).child(
                    svg()
                        .path("icons/check.svg")
                        .size(px(BADGE * 0.75))
                        .text_color(look.surface),
                )
            })
            .when(!picked, |tick| tick.border_1().border_color(look.detail))
            .into_any_element();
        let line = (!line.is_empty()).then(|| line.into());
        let row = frame()
            .child(self.app_plate(index))
            .child(self.row_words(source, line))
            .child(end([tick]));
        let hovered = look.hovered;
        div().child(
            div()
                .id(("import-from", index))
                .relative()
                .rounded(px(radius::ROW))
                .when(picked, |row| row.bg(look.control))
                .when(!picked, |row| row.hover(move |row| row.bg(hovered)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.picked_row = index;
                    cx.notify();
                }))
                .child(row)
                .child(at),
        )
    }

    fn file_links(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let found = !self.sources.is_empty();
        let said = match found {
            true => "Another computer? Bring a bookmarks file",
            false => "Another browser or computer? Bring a bookmarks file or a passwords file.",
        };
        let range = |part: &str| {
            let start = said.find(part).unwrap_or_default();
            start..start + part.len()
        };
        let links = match found {
            true => vec![range("Bring a bookmarks file")],
            false => vec![range("bookmarks file"), range("passwords file")],
        };
        let ink = gpui::HighlightStyle {
            color: Some(look.ink.into()),
            ..Default::default()
        };
        let styled = gpui::StyledText::new(said).with_highlights(
            links
                .iter()
                .map(|link| (link.clone(), ink))
                .collect::<Vec<_>>(),
        );
        let view = cx.entity().downgrade();
        let text = gpui::InteractiveText::new("import-files", styled).on_click(
            links,
            move |link, _, cx| {
                view.update(cx, |view, cx| match link {
                    0 => view.choose_bookmarks(cx),
                    _ => view.choose_passwords(cx),
                })
                .ok();
            },
        );
        div()
            .px(px(ROW_X))
            .text_size(px(text::SMALL))
            .text_color(look.detail)
            .child(text)
    }

    fn files(&self, cx: &mut Context<Self>) -> gpui::Div {
        let look = &self.look;
        let bookmarks = button(look, "import-bookmarks", "Bookmarks…")
            .when(self.a11y, |button| {
                named_button(button, "Import a Bookmarks File…")
            })
            .relative()
            .child(drawn("import-bookmarks".into(), self.drawn_at.clone()))
            .on_click(cx.listener(|view, _, _, cx| view.choose_bookmarks(cx)));
        let passwords = button(look, "import-passwords", "Passwords…")
            .when(self.a11y, |button| {
                named_button(button, "Import a Passwords File…")
            })
            .relative()
            .child(drawn("import-passwords".into(), self.drawn_at.clone()))
            .on_click(cx.listener(|view, _, _, cx| view.choose_passwords(cx)));
        let row = crate::settings_rows::detailed_row(
            look,
            "Import a file",
            "Bookmarks as HTML, passwords as CSV.",
            Some(
                div()
                    .flex()
                    .gap(px(CONTROL_GAP))
                    .child(bookmarks)
                    .child(passwords)
                    .into_any_element(),
            ),
        );
        let said = match self.sources.is_empty() {
            false => "Passwords come only from a file you export. Each browser's step says where.",
            true => "Passwords come only from a file you export:",
        };
        let places = (self.sources.is_empty())
            .then(|| export_places(&self.sources, self.os))
            .into_iter()
            .flatten()
            .map(line);
        div().flex().flex_col().child(group(look, [row])).child(
            div()
                .mt(px(BOX_GAP))
                .flex()
                .flex_col()
                .text_size(px(text::SMALL))
                .text_color(look.detail)
                .child(line(said))
                .children(places),
        )
    }

    pub(crate) fn choices(&self) -> Vec<(Kind, String)> {
        let Step::Pick { source, read, .. } = &self.step else {
            return Vec::new();
        };
        let kinds = read::kinds(&self.sources[*source]).iter();
        kinds
            .filter_map(|&kind| match read {
                Some(read) if kind == Kind::Bookmarks && !self.folders.left_out.is_empty() => {
                    let mut tally = read.tally;
                    for choice in self
                        .folders
                        .names
                        .iter()
                        .flatten()
                        .filter(|c| self.folders.left_out.contains(&c.folder))
                    {
                        tally.bookmarks -= choice.counts.0;
                        tally.bookmark_folders -= choice.counts.1;
                    }
                    Some((
                        kind,
                        kind_count(kind, &tally).unwrap_or_else(|| "None selected".into()),
                    ))
                }
                Some(read) => kind_count(kind, &read.tally).map(|count| (kind, count)),
                None => Some((kind, "Counting…".to_string())),
            })
            .collect()
    }

    pub(crate) fn nothing(&self) -> Option<String> {
        let Step::Pick {
            source,
            read: Some(read),
            ..
        } = &self.step
        else {
            return None;
        };
        let empty: Vec<&str> = (read::kinds(&self.sources[*source]).iter())
            .filter(|&&kind| kind_count(kind, &read.tally).is_none())
            .map(|kind| kind.label())
            .collect();
        match empty.as_slice() {
            [] => None,
            [one] => Some(format!("Nothing to bring from {one}.")),
            [rest @ .., last] => Some(format!(
                "Nothing to bring from {} or {last}.",
                rest.join(", ")
            )),
        }
    }

    pub(crate) fn left_out(&self) -> Option<String> {
        let Step::Pick {
            read: Some(read),
            picked,
            ..
        } = &self.step
        else {
            return None;
        };
        let sidebar = [Kind::Spaces, Kind::OpenTabs, Kind::Favorites];
        (sidebar.iter().any(|kind| picked.contains(kind)))
            .then(|| left_out_line(&read.found.left_out))
            .flatten()
    }

    pub(crate) fn note(&self) -> Option<String> {
        let Step::Pick {
            read: Some(read), ..
        } = &self.step
        else {
            return None;
        };
        Some(into_note(&read.into))
    }

    pub(crate) fn failed(&self) -> Option<String> {
        let Step::Pick {
            source,
            picked,
            read: Some(read),
            ..
        } = &self.step
        else {
            return None;
        };
        let failed: Vec<found::Failed> = (read.found.failed.iter())
            .filter(|failed| picked.contains(&failed.kind))
            .cloned()
            .collect();
        let line = failed_line(&failed, &self.sources[*source])?;
        Some(format!("{line} The rest still comes in."))
    }

    pub(crate) fn bookmarks_into(&self) -> Vec<String> {
        let Step::Pick {
            read: Some(read), ..
        } = &self.step
        else {
            return Vec::new();
        };
        let spaces = (read.found.spaces.iter())
            .filter(|space| space.from == found::SpaceFrom::Bookmarks && !space.pinned.is_empty());
        let names: Vec<String> = spaces.map(|space| space.name.clone()).collect();
        if names.len() > 1 { names } else { Vec::new() }
    }

    pub(crate) fn spaces_note(&self) -> Option<&'static str> {
        let Step::Pick {
            read: Some(read), ..
        } = &self.step
        else {
            return None;
        };
        read.found.note.as_ref().map(|note| note.said)
    }

    fn picking(&self, source: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let look = &self.look;
        let Step::Pick {
            picked,
            read,
            passwords,
            ..
        } = &self.step
        else {
            return div().into_any_element();
        };
        let from = &self.sources[source];
        let into = self.bookmarks_into();
        let rows = self.choices().into_iter().map(|(kind, said)| {
            let slid = match self.switched {
                Some((switched, at)) if switched == kind => {
                    (at.elapsed().as_secs_f32() / SLIDE).min(1.)
                }
                _ => 1.,
            };
            let on = picked.contains(&kind);
            let toggle = div()
                .id(("import-kind", kind as usize))
                .when(self.a11y, |toggle| named_switch(toggle, kind.label(), on))
                .on_click(cx.listener(move |view, _, _, cx| view.toggle(kind, cx)))
                .child(switch(look, on, slid, look.on));
            let chips = match (read.as_ref(), kind) {
                (Some(read), Kind::Spaces) => Some(chips(look, &read.found.spaces)),
                (Some(read), Kind::Bookmarks) if !into.is_empty() => {
                    let spaces =
                        (read.found.spaces.iter()).filter(|space| into.contains(&space.name));
                    Some(chips(look, spaces))
                }
                _ => None,
            };
            let count = div()
                .flex_none()
                .text_color(look.detail)
                .child(said)
                .into_any_element();
            frame()
                .child(glyph_plate(look, glyph(kind), on))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(kind.label()))
                        .children(chips),
                )
                .child(end([count, toggle.into_any_element()]))
        });
        let mut rows: Vec<gpui::Div> = rows.collect();
        rows.push(self.passwords_row(from, passwords.as_ref(), cx));
        let any = !picked.is_empty() || passwords.as_ref().is_some_and(|(_, on)| *on);
        let import = self
            .control("import", "Import")
            .when(self.a11y, |button| named_dimmed(button, "Import", any))
            .when(!any, |button| button.opacity(0.5))
            .when(any, |button| {
                button.on_click(cx.listener(|view, _, _, cx| view.import(cx)))
            });
        let import = div()
            .relative()
            .child(import)
            .child(drawn("import-go".into(), self.drawn_at.clone()));
        let back = self
            .control("import-back", "Back")
            .on_click(cx.listener(|view, _, _, cx| view.back(cx)));
        let bookmarks = read
            .as_ref()
            .is_some_and(|read| read.tally.bookmarks > 0 || read.tally.bookmark_folders > 0);
        let chooser =
            (bookmarks && picked.contains(&Kind::Bookmarks)).then(|| self.folder_chooser(cx));
        let spaces_note = self
            .spaces_note()
            .map(|said| marked(look, said).mt_0().px(px(ROW_X)));
        let nothing = self
            .nothing()
            .map(|nothing| marked(look, &nothing).mt_0().px(px(ROW_X)));
        let failed = self.failed().map(|failed| {
            div()
                .relative()
                .child(marked(look, &failed).mt_0().px(px(ROW_X)))
                .child(drawn("import-failed".into(), self.drawn_at.clone()))
        });
        let left_out = self
            .left_out()
            .map(|left_out| marked(look, &left_out).mt_0().px(px(ROW_X)));
        let note = self
            .note()
            .map(|note| marked(look, &note).mt_0().px(px(ROW_X)));
        let lines = (div().flex().flex_col())
            .children(spaces_note)
            .children(failed)
            .children(nothing)
            .children(left_out)
            .children(note);
        let named = (!self.headed && !self.guided).then(|| line(format!("From {}", from.name())));
        div()
            .flex()
            .flex_col()
            .gap(px(BOX_GAP))
            .children(named)
            .child(group(look, rows))
            .child(lines)
            .children(chooser)
            .when(!self.guided, |view| {
                view.child(buttons([
                    back.into_any_element(),
                    import.into_any_element(),
                ]))
            })
            .into_any_element()
    }

    fn passwords_row(
        &self,
        from: &Source,
        passwords: Option<&(PathBuf, bool)>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let look = &self.look;
        let (said, on, control) = match passwords {
            None => {
                let place = export_place(from.browser);
                let place = match place.split_once(" › ") {
                    Some((first, rest)) => format!("**{first}** › {rest}"),
                    None => format!("**{place}**"),
                };
                let choose = button(look, "import-pick-passwords", "Choose File…")
                    .when(self.a11y, |choose| {
                        named_button(choose, "Choose Passwords File…")
                    })
                    .relative()
                    .child(drawn("import-pick-passwords".into(), self.drawn_at.clone()))
                    .on_click(cx.listener(|view, _, _, cx| view.choose_picked_passwords(cx)));
                (place, true, choose.into_any_element())
            }
            Some((file, on)) => {
                let toggle = div()
                    .id("import-pick-passwords-switch")
                    .when(self.a11y, |toggle| named_switch(toggle, "Passwords", *on))
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_passwords(cx)))
                    .child(switch(look, *on, 1., look.on));
                let said = format!("**{}**, read by Chromium's importer", file_name(file));
                (said, *on, toggle.into_any_element())
            }
        };
        let name = match passwords {
            None => "Passwords, from a file",
            Some(_) => "Passwords",
        };
        frame()
            .child(glyph_plate(look, "icons/key-round.svg", on))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .child(marked(look, &said)),
            )
            .child(end([control]))
    }
}

fn line(text: impl Into<SharedString>) -> gpui::Div {
    div().px(px(ROW_X)).child(text.into())
}

fn said_row(said: impl Into<SharedString>) -> gpui::Div {
    frame().child(div().flex_1().min_w_0().child(said.into()))
}

fn buttons(controls: impl IntoIterator<Item = gpui::AnyElement>) -> gpui::Div {
    div()
        .mt(px(BUTTONS_TOP - BOX_GAP))
        .flex()
        .justify_end()
        .gap(px(CONTROL_GAP))
        .children(controls)
}

fn glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Spaces => "icons/spaces.svg",
        Kind::Favorites => "icons/grid-2x2.svg",
        Kind::Bookmarks => "icons/bookmark.svg",
        Kind::OpenTabs => "icons/app-window.svg",
        Kind::ReadingList => "icons/book-open.svg",
        Kind::History => "icons/clock.svg",
        Kind::Addresses => "icons/map-pin.svg",
        Kind::Extensions => "icons/puzzle.svg",
    }
}

fn export_places(sources: &[Source], os: Os) -> Vec<String> {
    let mut browsers: Vec<&sources::Browser> = Vec::new();
    for source in sources {
        if !browsers.iter().any(|each| each.name == source.browser.name) {
            browsers.push(source.browser);
        }
    }
    if browsers.is_empty() {
        let four = match os {
            Os::Mac => ["Arc", "Chrome", "Firefox", "Safari"],
            Os::Windows => ["Chrome", "Edge", "Firefox", "Arc"],
            Os::Linux => ["Firefox", "Chrome", "Chromium", "Brave"],
        };
        let named = |name: &str| sources::BROWSERS.iter().find(|each| each.name == name);
        browsers = four.into_iter().filter_map(named).collect();
    }
    let place = |browser: &sources::Browser| format!("{}: {}", browser.name, export_place(browser));
    browsers.into_iter().map(place).collect()
}

fn export_place(browser: &sources::Browser) -> &'static str {
    match (browser.name, browser.family) {
        ("Arc", _) => "arc://password-manager/settings › Export passwords",
        ("Brave", _) => "brave://password-manager/settings › Export passwords",
        ("Chrome" | "Chromium" | "Helium", _) => {
            "chrome://password-manager/settings › Export passwords"
        }
        (_, Family::Chromium) => "its password manager's settings › Export passwords",
        (_, Family::Firefox) => "about:logins › ••• › Export Passwords…",
        (_, Family::Safari) => "the Passwords app › File › Export All Passwords to File…",
    }
}

fn file_name(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    name.to_string_lossy().into_owned()
}

fn access_said(again: bool) -> String {
    match again {
        false => "Waiting for access…".into(),
        true => format!(
            "Still no access. If you turned it on, quit {app} and open it again.",
            app = env!("PRODUCT_NAME")
        ),
    }
}

fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut said = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % 3 == 0 {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{} {}", grouped(count), if count == 1 { one } else { many })
}

pub(crate) fn kind_count(kind: Kind, tally: &read::Tally) -> Option<String> {
    let some = |count: usize, said: String| (count > 0).then_some(said);
    match kind {
        Kind::Spaces => {
            let mut parts = vec![match tally.pinned {
                0 => counted(tally.spaces, "Space", "Spaces"),
                pinned => counted(pinned, "pinned tab", "pinned tabs"),
            }];
            if tally.link_rules > 0 {
                parts.push(counted(tally.link_rules, "link rule", "link rules"));
            }
            some(tally.spaces, parts.join(" · "))
        }
        Kind::Favorites => some(tally.favorites, grouped(tally.favorites)),
        Kind::History => some(tally.pages, counted(tally.pages, "page", "pages")),
        Kind::Addresses => some(tally.addresses, grouped(tally.addresses)),
        Kind::Extensions => some(tally.extensions, grouped(tally.extensions)),
        Kind::Bookmarks if tally.bookmarks == 0 => some(
            tally.bookmark_folders,
            counted(tally.bookmark_folders, "empty folder", "empty folders"),
        ),
        Kind::Bookmarks => {
            let mut said = grouped(tally.bookmarks);
            if tally.bookmark_folders > 0 {
                let folders = counted(tally.bookmark_folders, "folder", "folders");
                said += &format!(" in {folders}");
            }
            some(tally.bookmarks, said)
        }
        Kind::OpenTabs => some(tally.open_tabs, grouped(tally.open_tabs)),
        Kind::ReadingList => some(tally.reading_list, grouped(tally.reading_list)),
    }
}

fn number(count: usize) -> String {
    let words = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    words
        .get(count)
        .map_or(grouped(count), |word| word.to_string())
}

fn spaces(count: usize) -> String {
    match count {
        1 => "one Space".into(),
        count => format!("{} Spaces", number(count)),
    }
}

fn stopped(made: usize) -> SharedString {
    match made {
        0 => "Stopped. Nothing came in.".into(),
        1 => "Stopped. Nothing came in. The Space it made is empty, and importing again fills it."
            .into(),
        made => format!(
            "Stopped. Nothing came in. The {} it made are empty, and importing again fills them.",
            spaces(made)
        )
        .into(),
    }
}

fn imported_when(at: SystemTime, now: SystemTime) -> String {
    use chrono::{DateTime, Local};
    let local = |time: SystemTime| {
        let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        let utc = DateTime::from_timestamp(since.as_secs() as i64, since.subsec_nanos());
        utc.unwrap_or_default().with_timezone(&Local)
    };
    let (at, now) = (local(at), local(now));
    let days = now
        .date_naive()
        .signed_duration_since(at.date_naive())
        .num_days();
    let time = at.format("%-H:%M");
    match days {
        0 => format!("today at {time}"),
        1 => format!("yesterday at {time}"),
        _ if at.format("%Y").to_string() == now.format("%Y").to_string() => {
            format!("on {}", at.format("%-d %B"))
        }
        _ => format!("on {}", at.format("%-d %B %Y")),
    }
}

fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub(crate) fn left_out_line(left_out: &[found::LeftOut]) -> Option<String> {
    let items: Vec<String> = (left_out.iter())
        .filter_map(|each| match each.count {
            0 => None,
            1 => Some(each.item.one.to_string()),
            count => Some(format!("{} {}", grouped(count), each.item.many)),
        })
        .collect();
    (!items.is_empty()).then(|| format!("Won't be imported: {}", listed(&items)))
}

pub(crate) fn into_note(into: &[(String, bool)]) -> String {
    let logins = "Cards and sign-ins don't come: you sign in to each site again.";
    let bold = |made: bool| -> Vec<String> {
        (into.iter())
            .filter(|(_, new)| *new == made)
            .map(|(name, _)| format!("**{name}**"))
            .collect()
    };
    let (here, new) = (bold(false), bold(true));
    let words = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    let made = match new.len() {
        0 => None,
        1 => Some(format!("a new profile, {}", new[0])),
        count => {
            let count = words
                .get(count)
                .map_or(count.to_string(), |word| word.to_string());
            Some(format!("{count} new profiles, {}", listed(&new)))
        }
    };
    match (here.is_empty(), made) {
        (true, None) => logins.into(),
        (false, None) => format!("Into {}. {logins}", listed(&here)),
        (true, Some(made)) => format!("Into {made}. {logins}"),
        (false, Some(made)) => format!("Into {} and {made}. {logins}", listed(&here)),
    }
}

fn marked(look: &Look, said: &str) -> gpui::Div {
    let mut plain = String::new();
    let mut runs = Vec::new();
    for (at, part) in said.split("**").enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if at % 2 == 1 {
            let style = gpui::HighlightStyle {
                color: Some(look.ink.into()),
                font_weight: Some(gpui::FontWeight::MEDIUM),
                ..Default::default()
            };
            runs.push((start..plain.len(), style));
        }
    }
    div()
        .mt(px(DETAIL_TOP))
        .text_size(px(text::SMALL))
        .line_height(px(DETAIL_LINE))
        .text_color(look.detail)
        .child(gpui::StyledText::new(plain).with_highlights(runs))
}

fn chips<'a>(look: &Look, spaces: impl IntoIterator<Item = &'a found::Space>) -> gpui::Div {
    let chips = spaces.into_iter().map(|space| {
        let color = (space.theme.as_ref()).map_or(look.detail, |theme| rgb(theme.main_color()));
        div()
            .h(px(CHIP_HEIGHT))
            .px(px(CHIP_PADDING))
            .flex()
            .items_center()
            .gap(px(CHIP_GAP))
            .rounded(px(CHIP_RADIUS))
            .bg(look.control)
            .text_size(px(text::SMALL))
            .child(div().flex_none().size(px(DOT)).rounded_full().bg(color))
            .child(space.name.clone())
    });
    div()
        .mt(px(CHIP_GAP))
        .flex()
        .flex_wrap()
        .gap(px(CHIP_GAP))
        .children(chips)
}

fn passwords_summary(file: &Path, passwords: Passwords, into: Option<&str>) -> SharedString {
    let name = file_name(file);
    let count = |count: usize, one: &str, many: &str| match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    };
    let said = match passwords {
        Passwords::Imported {
            imported,
            conflicted,
            skipped,
        } => {
            let came = match imported {
                0 => "No passwords came in".to_string(),
                _ => format!("{} came in", count(imported, "password", "passwords")),
            };
            let into = into.map(|into| format!(" to {into}")).unwrap_or_default();
            let mut said = format!("{came}{into} from {name}.");
            if conflicted > 0 {
                let kept = match conflicted {
                    1 => "1 conflicted with a saved password, which was kept.".to_string(),
                    _ => format!("{conflicted} conflicted with saved passwords, which were kept."),
                };
                said = format!("{said} {kept}");
            }
            if skipped > 0 {
                let rows = count(skipped, "row wasn't a login", "rows weren't logins");
                said = format!("{said} {rows} it could read.");
            }
            said
        }
        Passwords::Unreadable => format!("Couldn't read {name}."),
        Passwords::NotExport => format!(
            "{name} isn't a passwords export: its first row needs url, username and password."
        ),
        Passwords::TooLarge => format!("{name} is larger than a passwords file can be."),
        Passwords::Failed => "The passwords couldn't be imported.".to_string(),
    };
    said.into()
}

fn passwords_came(passwords: Passwords, into: Option<&str>) -> Option<Came> {
    let Passwords::Imported {
        imported,
        conflicted,
        skipped,
    } = passwords
    else {
        return None;
    };
    if imported == 0 {
        return None;
    }
    let into = into.map(|into| format!(" to {into}")).unwrap_or_default();
    let title = format!(
        "{} came in{into}",
        counted(imported, "password", "passwords")
    );
    let mut parts = Vec::new();
    if conflicted > 0 {
        parts.push(match conflicted {
            1 => "1 matched a saved password, which was kept".to_string(),
            _ => format!("{conflicted} matched saved passwords, which were kept"),
        });
    }
    if skipped > 0 {
        parts.push(counted(
            skipped,
            "row wasn't a login",
            "rows weren't logins",
        ));
    }
    Some(Came {
        title: title.into(),
        counts: parts.join(" · ").into(),
        more: None,
    })
}

fn stalled(run: &Run) -> Vec<String> {
    match run.stalled {
        Some(_) => run.unopened.0.clone(),
        None => Vec::new(),
    }
}

fn progress(name: &str, run: &Run) -> SharedString {
    if let Some(stalled) = &run.stalled {
        return stalled.clone();
    }
    if !run.placed {
        return format!("Importing from {name}…").into();
    }
    let adding = match (run.history_left > 0, run.addresses_left > 0) {
        (true, true) => "history and addresses",
        (true, false) => "history",
        _ => "addresses",
    };
    let counts = Counts {
        pages: run.pages,
        addresses: run.addresses,
        ..run.counts
    };
    match came(counts) {
        Some(what) => format!("{what} came in from {name}. Adding its {adding}…").into(),
        None => format!("Adding {name}'s {adding}…").into(),
    }
}

fn counted_parts(counts: Counts) -> Vec<String> {
    let count = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    };
    [
        count(counts.spaces, "Space", "Spaces"),
        count(counts.pinned, "pinned tab", "pinned tabs"),
        count(
            if counts.pinned == 0 {
                counts.folders
            } else {
                0
            },
            "empty folder",
            "empty folders",
        ),
        count(counts.today, "open tab", "open tabs"),
        count(counts.favorites, "favorite", "favorites"),
        count(counts.link_rules, "link rule", "link rules"),
        count(counts.pages, "page of history", "pages of history"),
        count(counts.addresses, "address", "addresses"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn came(counts: Counts) -> Option<String> {
    let parts = counted_parts(counts);
    match parts.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        [rest @ .., last] => Some(format!("{} and {last}", rest.join(", "))),
    }
}

fn log_failed(name: &str, failed: &[found::Failed]) {
    for each in failed {
        let profile = each.profile.as_deref().unwrap_or("its sidebar");
        let kind = each.kind.label();
        log!(
            "browser: import couldn't read {name} {profile} {kind}: {}",
            each.error
        );
    }
}

fn kind_word(kind: Kind) -> String {
    match kind {
        Kind::Spaces | Kind::ReadingList => kind.label().into(),
        kind => kind.label().to_lowercase(),
    }
}

pub(crate) fn failed_line(failed: &[found::Failed], source: &Source) -> Option<String> {
    let mut owners: Vec<(String, Vec<String>)> = Vec::new();
    for each in failed {
        let whose = match &each.profile {
            Some(profile) if source.profiles.len() > 1 => profile.clone(),
            _ => source.name(),
        };
        let kind = kind_word(each.kind);
        match owners.iter_mut().find(|(owner, _)| *owner == whose) {
            Some((_, kinds)) if kinds.contains(&kind) => {}
            Some((_, kinds)) => kinds.push(kind),
            None => owners.push((whose, vec![kind])),
        }
    }
    let parts: Vec<String> = (owners.iter())
        .map(|(whose, kinds)| format!("{whose}'s {}", listed(kinds)))
        .collect();
    (!parts.is_empty()).then(|| format!("Couldn't read {}.", listed(&parts)))
}

fn trouble(failed: &[found::Failed], missed: usize, from: Option<&Source>) -> Option<String> {
    let failed = from.and_then(|from| failed_line(failed, from));
    let missed = (missed > 0).then(|| match missed {
        1 => "1 tab couldn't be added.".to_string(),
        missed => format!("{} tabs couldn't be added.", grouped(missed)),
    });
    let said: Vec<String> = [failed, missed].into_iter().flatten().collect();
    (!said.is_empty())
        .then(|| format!("{} Try again to bring only what's missing.", said.join(" ")))
}

fn summary(name: &str, counts: Counts, listed: usize) -> SharedString {
    let extensions = match listed {
        0 => None,
        1 => Some("1 extension".to_string()),
        listed => Some(format!("{listed} extensions")),
    };
    let Some(what) = came(counts) else {
        let said = match extensions {
            None => format!("Everything from {name} is here already."),
            Some(them) => format!("{them} from {name} to add from the Chrome Web Store."),
        };
        return said.into();
    };
    let with = extensions.map(|them| format!(", with {them} to add from the Chrome Web Store"));
    format!("{what} came in from {name}{}.", with.unwrap_or_default()).into()
}

fn drawn(what: String, logged: crate::settings_rows::Drawn) -> gpui::Div {
    let probe = woven_ui::probe::track_with(|| (what.replace(' ', "-"), what.clone()));
    div()
        .absolute()
        .inset_0()
        .child(crate::settings_rows::drawn(what, logged))
        .children(probe)
}

impl Render for ImportView {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.a11y = window.is_a11y_active();
        if self
            .switched
            .is_some_and(|(_, at)| at.elapsed().as_secs_f32() < SLIDE)
        {
            window.request_animation_frame();
        }
        let step = match &self.step {
            Step::List => "list",
            Step::Pick { .. } => "pick",
            Step::Running { run, .. } if run.placed => "placed",
            Step::Running { run, .. } if run.stalled.is_some() => "stalled",
            Step::Running { .. } | Step::Passwords => "running",
            Step::NoAccess { .. } => "no access",
            Step::Cancelled { .. } => "cancelled",
            Step::Done(_) if self.passwords_file.is_some() => "done with file",
            Step::Done(_) if self.again.is_some() => "done with retry",
            Step::Done(_) => "done",
        };
        if self.drawn != Some(step) {
            self.drawn = Some(step);
            self.drawn_at.borrow_mut().clear();
            log!("browser: import drawn {step}");
        }
        let look = self.look;
        self.ask_icons(window.scale_factor());
        let arrival = self.arrival(window, cx);
        let stopped_cards = self.stopped_cards(cx);
        let mut favorites = match self.step {
            Step::Done(_) => self.favorites_offer(window, cx),
            _ => None,
        };
        let content = match &self.step {
            Step::List => self.list(cx),
            Step::Pick { .. } if self.guided && self.import_when_read => self.list(cx),
            Step::Pick { source, .. } => self.picking(*source, cx),
            Step::Running { name, run, .. } => {
                let cancel = (!run.placed).then(|| {
                    self.control_said("import-cancel", "Cancel", "Cancel Import")
                        .relative()
                        .child(drawn("import-cancel".into(), self.drawn_at.clone()))
                        .on_click(cx.listener(|view, _, _, cx| view.cancel(cx)))
                        .into_any_element()
                });
                let again = run.stalled.is_some().then(|| {
                    self.control_said("import-try-again", "Try Again", "Try the Import Again")
                        .relative()
                        .child(drawn("import-try-again".into(), self.drawn_at.clone()))
                        .on_click(cx.listener(|view, _, _, cx| view.try_again(cx)))
                        .into_any_element()
                });
                let mark = || {
                    svg()
                        .flex_none()
                        .mr(px(CONTROL_GAP))
                        .path("icons/circle-alert.svg")
                        .size(px(DISCLOSURE_GLYPH))
                        .text_color(look.detail)
                };
                let progress = || div().flex_1().min_w_0().child(progress(name, run));
                let said = match (arrival.is_some(), run.stalled.is_some()) {
                    (false, true) => Some(group(&look, [frame().child(mark()).child(progress())])),
                    (false, false) => Some(group(&look, [frame().child(progress())])),
                    (true, true) if !self.guided => Some(
                        div()
                            .px(px(ROW_X))
                            .flex()
                            .items_center()
                            .child(mark())
                            .child(progress()),
                    ),
                    (true, _) => None,
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(BOX_GAP))
                    .children(arrival)
                    .children(said)
                    .when(cancel.is_some(), |column| {
                        column.child(buttons(cancel.into_iter().chain(again)))
                    })
                    .into_any_element()
            }
            Step::Passwords => {
                let said = said_row(self.running().unwrap_or_default());
                group(&look, [said]).into_any_element()
            }
            Step::NoAccess { source, again, .. } => self.no_access(*source, *again, cx),
            Step::Cancelled { made, .. } => {
                let stopped_cards = stopped_cards.unwrap_or_else(div);
                let done = self
                    .control("import-done", "Done")
                    .on_click(cx.listener(|view, _, _, cx| view.done(cx)));
                let done = div()
                    .relative()
                    .child(done)
                    .child(drawn("import-done".into(), self.drawn_at.clone()));
                let again = self
                    .control("import-again", "Import Again")
                    .on_click(cx.listener(|view, _, _, cx| view.import_again(cx)));
                let again = div()
                    .relative()
                    .child(again)
                    .child(drawn("import-again".into(), self.drawn_at.clone()));
                div()
                    .flex()
                    .flex_col()
                    .gap(px(BOX_GAP))
                    .child(stopped_cards)
                    .when(!self.guided, |view| {
                        view.child(line(stopped(*made)))
                            .child(buttons([done.into_any_element(), again.into_any_element()]))
                    })
                    .into_any_element()
            }
            Step::Done(said) => {
                let came = match &self.came {
                    Some(came) => {
                        let tick = div()
                            .flex_none()
                            .w(px(GLYPH_PLATE))
                            .mr(px(GLYPH_PLATE_GAP))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(BADGE))
                                    .rounded_full()
                                    .bg(look.on)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/check.svg")
                                            .size(px(BADGE * 0.75))
                                            .text_color(look.knob_on),
                                    ),
                            );
                        let counts = (!came.counts.is_empty()).then(|| came.counts.clone());
                        let row = frame().child(tick).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(came.title.clone())
                                .children(counts.map(|counts| marked(&look, &counts))),
                        );
                        [Some(row), came.more.clone().map(said_row)]
                    }
                    None => [Some(said_row(said.clone())), None],
                };
                let file = self.passwords_file.as_ref().map(|file| {
                    let spoken = format!("Delete {}", file_name(file));
                    let delete = self
                        .control_said("import-delete-passwords", "Delete File", spoken)
                        .relative()
                        .child(drawn("import-delete".into(), self.drawn_at.clone()))
                        .on_click(cx.listener(|view, _, _, cx| view.delete_passwords_file(cx)));
                    frame()
                        .child(glyph_plate(&look, "icons/circle-alert.svg", true))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(format!("{} is plain text", file_name(file)))
                                .child(marked(&look, "Delete it now they're in.")),
                        )
                        .child(end([delete.into_any_element()]))
                });
                let favorites = favorites.take();
                let add = self.offered().map(|_| {
                    let any = !self.ticked().is_empty();
                    let title = self.add_favorites_title();
                    primary(&look, "import-add-favorites", title.clone())
                        .when(self.a11y, |button| named_dimmed(button, title, any))
                        .when(!any, |button| button.opacity(0.5))
                        .when(any, |button| {
                            button.on_click(cx.listener(|view, _, _, cx| view.add_ticked(cx)))
                        })
                        .into_any_element()
                });
                let done = self.control("import-done", "Done");
                let done = div()
                    .relative()
                    .child(done.on_click(cx.listener(|view, _, _, cx| view.done(cx))))
                    .child(drawn("import-done".into(), self.drawn_at.clone()))
                    .into_any_element();
                let retry = self.again.is_some().then(|| {
                    self.control_said("import-retry", "Try Again", "Try the Import Again")
                        .relative()
                        .child(drawn("import-retry".into(), self.drawn_at.clone()))
                        .on_click(cx.listener(|view, _, _, cx| view.retry(cx)))
                        .into_any_element()
                });
                let extensions = self.extensions_box(cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(BOX_GAP))
                    .child(group(&look, came.into_iter().flatten().chain(file)))
                    .children(favorites)
                    .children(extensions)
                    .child(buttons(retry.into_iter().chain([done]).chain(add)))
                    .into_any_element()
            }
        };
        let skip = (self.skip
            && matches!(
                self.step,
                Step::List | Step::Pick { .. } | Step::NoAccess { .. }
            ))
        .then(|| {
            button(&look, "import-skip", "Skip")
                .when(self.a11y, |skip| named_button(skip, "Skip Import"))
                .relative()
                .child(drawn("import-skip".into(), self.drawn_at.clone()))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ImportEvent::Skipped)))
        });
        let escape = cx.listener(|view, event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            if key.key == "escape" && !key.modifiers.modified() && view.escape(cx) {
                cx.stop_propagation();
            }
        });
        div()
            .when_some(self.focus.as_ref(), |view, focus| {
                view.track_focus(focus).on_key_down(escape)
            })
            .flex()
            .flex_col()
            .text_color(look.ink)
            .child(content)
            .children(skip.map(|skip| div().mt(px(BUTTONS_TOP)).flex().justify_end().child(skip)))
    }
}
