use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use gpui::{
    App, Bounds, ClipboardItem, Context, Focusable, Global, Pixels, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    prelude::*, px, size,
};
use woven_agents::runner::Cli;
use woven_agents::tier::Tier;
use woven_ui::field::{Effort, ModelChoice};
use woven_ui::model::{ActivityEntry, SiteGrant, SpaceSummary, SurfaceStyle};
use woven_ui::settings::{
    AboutInfo, ActivityClear, ActivityExport, ActivityLog, AddressPill, AppStarts, ArchiveAfter,
    Change, Choice, CloseAgentTabs, HookRow, LinkRule, ListedSite, NOT_RUN, Notify, PageZoom, Pref,
    Preferences, Profile, ProfilePrefs, Provider, ReleaseTrack, Request, SearchEngines, Secret,
    SectionOrder, SettingsHost, SettingsRoom, SettingsState, SettingsView, Sidebar, SiteList,
    SiteLists, StartMode, Startup, TabCycle, TabEdge, TabLayout, TaskDensity, TaskOrder,
    UpdateAction, UpdateInfo,
};

use crate::account::{self, Status};
use crate::agents::vaults::Vault;
use crate::agents::{self, Agents, Client};
use crate::dialog::{self, Return};
use crate::link_rules;
use crate::needs_you::Notify as Nudge;
use crate::shell::Command;
use crate::theme::Appearance as Look;
use crate::tokens::settings::{MIN_HEIGHT, MIN_WIDTH};
use crate::updates::{self, Action, Track};
use crate::{bc, bc_safe, build_info, daily_count, log, profile_dir, shell};

pub const ACTIVITY_SHOWN: usize = woven_ui::settings::ACTIVITY_PAGE;

const PREFS_FILE: &str = "ui2-settings";

const AGENT_SECONDS: [(CloseAgentTabs, f64); 7] = [
    (CloseAgentTabs::M5, 300.),
    (CloseAgentTabs::M10, 600.),
    (CloseAgentTabs::M15, 900.),
    (CloseAgentTabs::M30, 1800.),
    (CloseAgentTabs::H1, 3600.),
    (CloseAgentTabs::H2, 7200.),
    (CloseAgentTabs::Never, 0.),
];
const ARCHIVE_SECONDS: [(ArchiveAfter, f64); 5] = [
    (ArchiveAfter::Hours12, 12. * 3600.),
    (ArchiveAfter::Hours24, 24. * 3600.),
    (ArchiveAfter::Days7, 7. * 24. * 3600.),
    (ArchiveAfter::Days30, 30. * 24. * 3600.),
    (ArchiveAfter::Never, -1.),
];

const ZOOM_FACTORS: [(PageZoom, f64); 17] = [
    (PageZoom::P25, 0.25),
    (PageZoom::P33, 1. / 3.),
    (PageZoom::P50, 0.5),
    (PageZoom::P67, 2. / 3.),
    (PageZoom::P75, 0.75),
    (PageZoom::P80, 0.8),
    (PageZoom::P90, 0.9),
    (PageZoom::P100, 1.),
    (PageZoom::P110, 1.1),
    (PageZoom::P125, 1.25),
    (PageZoom::P150, 1.5),
    (PageZoom::P175, 1.75),
    (PageZoom::P200, 2.),
    (PageZoom::P250, 2.5),
    (PageZoom::P300, 3.),
    (PageZoom::P400, 4.),
    (PageZoom::P500, 5.),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppSwitch {
    CleanLinks,
    PinnedInNumberKeys,
    LastTabOnNine,
    SignInPeek,
}

pub trait AppHost {
    fn switch(&self, which: AppSwitch, cx: &App) -> bool;
    fn set_switch(&self, which: AppSwitch, on: bool, cx: &mut App);
    fn appearance_changed(&self, cx: &mut App);
    fn quit_warning_changed(&self, _cx: &mut App) {}
    fn set_daily_count(&self, on: bool, _cx: &mut App) {
        let dir = profile_dir();
        if let Err(error) = daily_count::answer(std::path::Path::new(&dir), on) {
            log!("couldn't keep the daily count answer: {error}");
        }
    }
    fn open_tab(&self, url: &'static str, cx: &mut App);
    fn choose_downloads(&self, cx: &mut App);
    fn run(&self, command: Command, cx: &mut App);
    fn reset_shortcuts(&self, cx: &mut App);
    fn extension_shortcuts(&self, _cx: &App) -> Vec<(String, String)> {
        Vec::new()
    }
    fn extension_status(
        &self,
        _space: u64,
        _id: &str,
        _cx: &App,
    ) -> Option<crate::shell::ExtensionStatus> {
        None
    }
    fn apply_shortcuts(&self, _keys: &crate::shell::UserKeys, _cx: &mut App) -> bool {
        false
    }
    fn is_default_browser(&self) -> bool;
    fn make_default_browser(&self);
    fn front_space(&self, cx: &App) -> u64;
    fn personal_profile(&self, _cx: &App) -> Option<u64> {
        None
    }
    fn vault_origin(&self, _cx: &App) -> Option<String> {
        None
    }
    fn selection_actions(&self, _text: bool, _modifier: u8) {}
    fn page_selection_available(&self) -> bool {
        cfg!(target_os = "macos")
    }
    fn archive_keeps_edits(&self) -> bool {
        false
    }
    fn lasso(&self, _cx: &mut App) -> Result<(), &'static str> {
        Err("Open a regular web page first.")
    }
    fn mini_shortcut(&self, _kind: u8) -> bool {
        false
    }
    fn mini_popup(&self, _cx: &mut App) -> Result<(), &'static str> {
        Err("Open a regular browser window first.")
    }
    fn library_task(&self, _space: u64, _launch: shell::ask::Launch, _cx: &mut App) -> bool {
        false
    }
    fn kept_room(&self) -> Option<SettingsRoom> {
        None
    }
    fn keep_room(&self, _room: SettingsRoom) {}
    fn app_opens(&self, _profile: u64) -> String {
        String::new()
    }
    fn forget_app_open(&self, _profile: u64, _origin: &str, _scheme: &str) {}
    fn zoomed_sites(&self, _profile: u64) -> String {
        String::new()
    }
    fn reset_zoom(&self, _profile: u64, _host: &str, _cx: &mut App) {}
    fn cookie_notices_hidden(&self) -> Option<bool> {
        None
    }
    fn set_cookie_notices_hidden(&self, _on: bool) {}
    fn ad_filters(&self) -> Vec<ListedSite> {
        Vec::new()
    }
    fn remove_ad_filter(&self, _line: &str) {}
    fn restore_pinned_urls(&self) -> Option<bool> {
        None
    }
    fn set_restore_pinned_urls(&self, _on: bool) {}
}

pub fn room_to_open(asked: Option<SettingsRoom>, kept: Option<SettingsRoom>) -> SettingsRoom {
    asked.or(kept).unwrap_or(SettingsRoom::General)
}

#[derive(Clone)]
pub struct Services {
    pub app: Rc<dyn AppHost>,
    pub account: Rc<dyn account::Host>,
    pub link_rules: Rc<dyn link_rules::Host>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ui2Prefs {
    pub surface: SurfaceStyle,
    pub sidebar: Sidebar,
    pub address_pill: AddressPill,
    pub drag_to_split: bool,
    pub show_full_url: bool,
    pub show_capture_menu: bool,
    pub task_order: TaskOrder,
    pub task_density: TaskDensity,
    pub show_pins: bool,
    pub shrink_tabs: bool,
    pub tab_preview: bool,
    pub toolbar_passwords: bool,
    pub toolbar_extensions: bool,
    pub toolbar_downloads: bool,
    pub toolbar_ask: bool,
    pub tab_cycle: TabCycle,
    pub tab_edge: TabEdge,
    pub shared_ask: bool,
    pub tab_layout: TabLayout,
    pub sections: SectionOrder,
    pub show_favorites: bool,
    pub show_tasks: bool,
    pub start_mode: StartMode,
    pub hide_window_buttons: bool,
    pub page_tint: bool,
    pub hover_video_preview: bool,
    pub thread_access: Tier,
    pub effort: Effort,
    pub private_threads: bool,
}

impl Default for Ui2Prefs {
    fn default() -> Self {
        let prefs = Preferences::default();
        Ui2Prefs {
            surface: prefs.surface,
            sidebar: prefs.sidebar,
            address_pill: prefs.address_pill,
            drag_to_split: prefs.drag_to_split,
            show_full_url: prefs.show_full_url,
            show_capture_menu: prefs.show_capture_menu,
            task_order: prefs.task_order,
            task_density: prefs.task_density,
            show_pins: prefs.show_pins,
            shrink_tabs: prefs.shrink_tabs,
            tab_preview: prefs.tab_preview,
            toolbar_passwords: prefs.toolbar_passwords,
            toolbar_extensions: prefs.toolbar_extensions,
            toolbar_downloads: prefs.toolbar_downloads,
            toolbar_ask: prefs.toolbar_ask,
            tab_cycle: prefs.tab_cycle,
            tab_edge: prefs.tab_edge,
            shared_ask: prefs.shared_ask,
            tab_layout: prefs.tab_layout,
            sections: prefs.sections,
            show_favorites: prefs.show_favorites,
            show_tasks: prefs.show_tasks,
            start_mode: prefs.start_mode,
            hide_window_buttons: prefs.hide_window_buttons,
            page_tint: prefs.page_tint,
            hover_video_preview: prefs.hover_video_preview,
            thread_access: prefs.thread_access,
            effort: prefs.effort,
            private_threads: prefs.private_threads,
        }
    }
}

impl Global for Ui2Prefs {}

impl Ui2Prefs {
    pub fn restore_toolbar(&mut self) {
        let defaults = Self::default();
        self.toolbar_passwords = defaults.toolbar_passwords;
        self.toolbar_extensions = defaults.toolbar_extensions;
        self.toolbar_downloads = defaults.toolbar_downloads;
        self.toolbar_ask = defaults.toolbar_ask;
    }
    pub fn to_text(&self) -> String {
        [
            ("surface", Choice::label(self.surface)),
            ("sidebar", self.sidebar.label()),
            ("address-pill", self.address_pill.label()),
            ("drag-to-split", on_off(self.drag_to_split)),
            ("show-full-url", on_off(self.show_full_url)),
            ("show-capture-menu", on_off(self.show_capture_menu)),
            ("task-order", Choice::label(self.task_order)),
            ("task-density", Choice::label(self.task_density)),
            ("show-pins", on_off(self.show_pins)),
            ("shrink-tabs", on_off(self.shrink_tabs)),
            ("tab-preview", on_off(self.tab_preview)),
            ("toolbar-passwords", on_off(self.toolbar_passwords)),
            ("toolbar-extensions", on_off(self.toolbar_extensions)),
            ("toolbar-downloads", on_off(self.toolbar_downloads)),
            ("toolbar-ask", on_off(self.toolbar_ask)),
            ("tab-cycle", Choice::label(self.tab_cycle)),
            ("tab-edge", Choice::label(self.tab_edge)),
            ("shared-ask", on_off(self.shared_ask)),
            ("tab-layout", Choice::label(self.tab_layout)),
            ("sections", Choice::label(self.sections)),
            ("show-favorites", on_off(self.show_favorites)),
            ("show-tasks", on_off(self.show_tasks)),
            ("start-mode", Choice::label(self.start_mode)),
            ("hide-window-buttons", on_off(self.hide_window_buttons)),
            ("page-tint", on_off(self.page_tint)),
            ("hover-video-preview", on_off(self.hover_video_preview)),
            ("thread-access", self.thread_access.id()),
            ("effort", Choice::label(self.effort)),
            ("private-threads", on_off(self.private_threads)),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect()
    }

    pub fn parse(text: &str) -> Ui2Prefs {
        let mut prefs = Ui2Prefs::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "surface" => prefs.surface = labelled(value).unwrap_or(prefs.surface),
                "sidebar" => prefs.sidebar = labelled(value).unwrap_or(prefs.sidebar),
                "address-pill" => {
                    prefs.address_pill = labelled(value).unwrap_or(prefs.address_pill)
                }
                "drag-to-split" => prefs.drag_to_split = value == "on",
                "show-full-url" => prefs.show_full_url = value == "on",
                "show-capture-menu" => prefs.show_capture_menu = value == "on",
                "task-order" => prefs.task_order = labelled(value).unwrap_or(prefs.task_order),
                "task-density" => {
                    prefs.task_density = labelled(value).unwrap_or(prefs.task_density)
                }
                "show-pins" => prefs.show_pins = value == "on",
                "shrink-tabs" => prefs.shrink_tabs = value == "on",
                "tab-preview" => prefs.tab_preview = value == "on",
                "toolbar-passwords" => prefs.toolbar_passwords = value == "on",
                "toolbar-extensions" => prefs.toolbar_extensions = value == "on",
                "toolbar-downloads" => prefs.toolbar_downloads = value == "on",
                "toolbar-ask" => prefs.toolbar_ask = value == "on",
                "tab-cycle" => prefs.tab_cycle = labelled(value).unwrap_or(prefs.tab_cycle),
                "tab-edge" => prefs.tab_edge = labelled(value).unwrap_or(prefs.tab_edge),
                "shared-ask" => prefs.shared_ask = value == "on",
                "tab-layout" => prefs.tab_layout = labelled(value).unwrap_or(prefs.tab_layout),
                "sections" => {
                    let order = value.replace("Bookmarks", "Pins");
                    prefs.sections = labelled(&order).unwrap_or(prefs.sections);
                }
                "show-favorites" => prefs.show_favorites = value == "on",
                "show-tasks" => prefs.show_tasks = value == "on",
                "start-mode" => prefs.start_mode = labelled(value).unwrap_or(prefs.start_mode),
                "hide-window-buttons" => prefs.hide_window_buttons = value == "on",
                "page-tint" => prefs.page_tint = value == "on",
                "hover-video-preview" => prefs.hover_video_preview = value == "on",
                "thread-access" => {
                    prefs.thread_access = Tier::from_id(value).unwrap_or(prefs.thread_access)
                }
                "effort" => prefs.effort = labelled(value).unwrap_or(prefs.effort),
                "private-threads" => prefs.private_threads = value == "on",
                _ => {}
            }
        }
        prefs
    }
}

fn on_off(on: bool) -> &'static str {
    match on {
        true => "on",
        false => "off",
    }
}

fn labelled<C: Choice>(label: &str) -> Option<C> {
    C::ALL.iter().copied().find(|it| it.label() == label)
}

fn prefs_path() -> String {
    format!("{}/{PREFS_FILE}", profile_dir())
}

pub fn ui2_prefs(cx: &App) -> Ui2Prefs {
    match cx.try_global::<Ui2Prefs>() {
        Some(prefs) => prefs.clone(),
        None => Ui2Prefs::parse(&std::fs::read_to_string(prefs_path()).unwrap_or_default()),
    }
}

pub fn save_ui2_prefs(prefs: Ui2Prefs, cx: &mut App) {
    if let Err(error) = std::fs::write(prefs_path(), prefs.to_text()) {
        log!("couldn't save the ui2 settings: {error}");
    }
    cx.set_global(prefs);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveAccount {
    pub status: Status,
    pub email: Arc<str>,
    pub server: Arc<str>,
}

impl LiveAccount {
    pub fn signed_in(&self) -> Option<Arc<str>> {
        let signed_in = self.status != Status::SignedOut && !self.email.trim().is_empty();
        signed_in.then(|| self.email.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveAgents {
    pub threads: bool,
    pub other_apps: bool,
    pub your_tabs: bool,
    pub page_tools: bool,
    pub notify: Nudge,
    pub providers: Vec<Provider>,
    pub models: Vec<ModelChoice>,
    pub chosen_model: Option<Arc<str>>,
    pub activity: ActivityLog,
    pub grants: Vec<SiteGrant>,
    pub hooks: Vec<HookRow>,
    pub others_start: Tier,
    pub starts: AppStarts,
}

impl Default for LiveAgents {
    fn default() -> Self {
        LiveAgents {
            threads: true,
            other_apps: false,
            your_tabs: true,
            page_tools: true,
            notify: Nudge::Away,
            providers: Vec::new(),
            models: Vec::new(),
            chosen_model: None,
            activity: ActivityLog::default(),
            grants: Vec::new(),
            hooks: Vec::new(),
            others_start: Tier::default(),
            starts: AppStarts::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveProfile {
    pub name: Arc<str>,
    pub save_passwords: bool,
    pub save_addresses: bool,
    pub save_payments: bool,
    pub saved_logins: bool,
    pub sign_in_one_password: bool,
    pub sign_in_bitwarden: bool,
    pub bitwarden_unlock: Option<bool>,
    pub blocked: Vec<Arc<str>>,
    pub sensitive: Vec<Arc<str>>,
    pub lists: SiteLists,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveSpace {
    pub id: u64,
    pub name: Arc<str>,
    pub profile: Arc<str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub version: Arc<str>,
    pub engine: Arc<str>,
    pub archive_keeps_edits: bool,
    pub document_bound_sign_in: bool,
    pub nightly: bool,
    pub automatic_updates: bool,
    pub updates: UpdateInfo,
    pub is_default: bool,
    pub appearance: Look,
    pub ui2: Ui2Prefs,
    pub search: SearchEngines,
    pub restore_windows: bool,
    pub warn_before_quitting: bool,
    pub ask_where_to_save: bool,
    pub archive_after: f64,
    pub close_agent_tabs: f64,
    pub unload_idle_tabs: bool,
    pub restore_pinned_urls: Option<bool>,
    pub page_zoom: f64,
    pub warn_moving_profiles: bool,
    pub ad_blocking: bool,
    pub hide_cookie_notices: Option<bool>,
    pub clean_links: bool,
    pub notification_prompts: bool,
    pub relay_calls: bool,
    pub link_previews: bool,
    pub auto_picture_in_picture: bool,
    pub crash_reports: bool,
    pub daily_counts: bool,
    pub pinned_in_number_keys: bool,
    pub last_tab_on_nine: bool,
    pub sign_in_peek: bool,
    pub account: LiveAccount,
    pub agents: LiveAgents,
    pub profiles: Vec<LiveProfile>,
    pub spaces: Vec<LiveSpace>,
    pub front_space: u64,
    pub link_rules: link_rules::Rules,
    pub little_windows: bool,
}

impl Default for Live {
    fn default() -> Self {
        let prefs = Preferences::default();
        Live {
            version: build_info::version().into(),
            engine: "".into(),
            archive_keeps_edits: true,
            document_bound_sign_in: true,
            nightly: false,
            automatic_updates: prefs.auto_update,
            updates: UpdateInfo::default(),
            is_default: false,
            appearance: Look::Automatic,
            ui2: Ui2Prefs::default(),
            search: SearchEngines::default(),
            restore_windows: prefs.startup == Startup::Restore,
            warn_before_quitting: prefs.ask_before_quitting,
            ask_where_to_save: prefs.ask_where_to_save,
            archive_after: 12. * 3600.,
            close_agent_tabs: 900.,
            unload_idle_tabs: prefs.unload_idle_tabs,
            restore_pinned_urls: prefs.restore_pinned_urls,
            page_zoom: 1.,
            warn_moving_profiles: prefs.ask_before_profile_move,
            ad_blocking: prefs.shield,
            hide_cookie_notices: prefs.hide_cookie_notices,
            clean_links: prefs.clean_links,
            notification_prompts: prefs.site_notifications,
            relay_calls: prefs.relay_calls,
            link_previews: prefs.link_peek,
            auto_picture_in_picture: prefs.auto_picture_in_picture,
            crash_reports: false,
            daily_counts: false,
            pinned_in_number_keys: prefs.pinned_in_number_keys,
            last_tab_on_nine: prefs.last_tab_on_nine,
            sign_in_peek: prefs.sign_in_peek,
            account: LiveAccount::default(),
            agents: LiveAgents::default(),
            profiles: Vec::new(),
            spaces: Vec::new(),
            front_space: 0,
            link_rules: link_rules::Rules::default(),
            little_windows: false,
        }
    }
}

pub fn plain(text: &str) -> Arc<str> {
    let kept: String = (text.chars())
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || c.is_ascii_punctuation())
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").into()
}

fn theme_choice(look: Look) -> woven_ui::settings::Appearance {
    match look {
        Look::Automatic => woven_ui::settings::Appearance::System,
        Look::Light => woven_ui::settings::Appearance::Light,
        Look::Dark => woven_ui::settings::Appearance::Dark,
    }
}

pub fn appearance_code(theme: woven_ui::settings::Appearance) -> i32 {
    match theme {
        woven_ui::settings::Appearance::System => 0,
        woven_ui::settings::Appearance::Light => 1,
        woven_ui::settings::Appearance::Dark => 2,
    }
}

fn nearest<C: Copy>(table: &[(C, f64)], value: f64) -> C {
    let distance = |entry: &&(C, f64)| (entry.1 - value).abs();
    let near = table
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)));
    near.expect("tables are never empty").0
}

fn archive_choice(seconds: f64) -> ArchiveAfter {
    match seconds < 0. {
        true => ArchiveAfter::Never,
        false => nearest(&ARCHIVE_SECONDS[..4], seconds),
    }
}

fn archive_seconds(after: ArchiveAfter) -> f64 {
    let found = ARCHIVE_SECONDS.iter().find(|(each, _)| *each == after);
    found.map_or(12. * 3600., |(_, seconds)| *seconds)
}

fn zoom_factor(zoom: PageZoom) -> f64 {
    let found = ZOOM_FACTORS.iter().find(|(each, _)| *each == zoom);
    found.map_or(1., |(_, factor)| *factor)
}

fn notify_choice(nudge: Nudge) -> Notify {
    match nudge {
        Nudge::Always => Notify::Always,
        Nudge::Away => Notify::NeedsMe,
        Nudge::Never => Notify::Never,
    }
}

fn nudge(notify: Notify) -> Nudge {
    match notify {
        Notify::Always => Nudge::Always,
        Notify::NeedsMe => Nudge::Away,
        Notify::Never => Nudge::Never,
    }
}

fn profile_search(profile: u64, current: &str, list: &str) -> SearchEngines {
    let mut choices = Vec::new();
    let mut selected = None;
    let mut keys = std::collections::HashSet::new();
    for (keyword, name) in list.lines().filter_map(|s| s.split_once('\t')) {
        if keyword.is_empty() || name.trim().is_empty() || !keys.insert(keyword) {
            continue;
        }
        if keyword == current {
            selected = Some(choices.len());
        }
        choices.push((Arc::from(keyword), Arc::from(name)));
    }
    SearchEngines {
        profile,
        selected,
        choices,
    }
}

pub fn activity_entry(activity: &agents::Activity, name: &str, now: SystemTime) -> ActivityEntry {
    ActivityEntry {
        agent: plain(name),
        action: plain(&activity.action),
        site: plain(&activity.site),
        refused: plain(&activity.refused),
        when: agents::ago(activity.at, now).into(),
    }
}

pub fn hook_row(hook: &agents::hooks::Hook, now: SystemTime) -> HookRow {
    use agents::hooks::Last;
    let ago = |at| agents::ago(at, now).to_lowercase();
    let status = match (&hook.last, hook.running) {
        (_, 1..) => "Running…".to_string(),
        (None, _) => NOT_RUN.to_string(),
        (Some(Last::Ran(at)), _) => format!("Last ran {}", ago(*at)),
        (Some(Last::Failed(at, why)), _) => format!("Failed {}: {why}", ago(*at)),
    };
    HookRow {
        id: hook.id,
        event: hook.event,
        command: hook.command.as_str().into(),
        status: status.into(),
    }
}

fn update_info(
    updater: updates::Updater,
    stage: &updates::Stage,
    track: Option<Track>,
    automatic: Option<bool>,
) -> UpdateInfo {
    let (status, action) = updates::words(updater, stage);
    let managed_here = updater == updates::Updater::Own;
    UpdateInfo {
        status: match updater {
            updates::Updater::None => Some("Updates are managed outside the app.".into()),
            _ => status,
        },
        action: action.map(|(action, label)| {
            let action = match action {
                Action::Check => UpdateAction::Check,
                Action::Show => UpdateAction::Show,
                Action::Restart => UpdateAction::Restart,
            };
            (action, label)
        }),
        can_choose_track: managed_here && track.is_some(),
        can_set_automatic: managed_here && automatic.is_some(),
    }
}

pub fn build_settings_snapshot(live: &Live) -> SettingsState {
    let spaces = (live.spaces.iter())
        .map(|space| SpaceSummary {
            id: space.id,
            name: plain(&space.name),
            profile: space.profile.clone(),
            ..Default::default()
        })
        .collect();
    let profiles = (live.profiles.iter())
        .map(|profile| Profile {
            name: profile.name.clone(),
            prefs: ProfilePrefs {
                save_passwords: profile.save_passwords,
                agent_autofill: profile.saved_logins,
                sign_in_one_password: profile.sign_in_one_password,
                sign_in_bitwarden: profile.sign_in_bitwarden,
                bitwarden_unlock: profile.bitwarden_unlock,
                save_addresses: profile.save_addresses,
                save_payments: profile.save_payments,
                blocked: profile.blocked.clone(),
                sensitive: profile.sensitive.clone(),
                lists: profile.lists.clone(),
            },
        })
        .collect();
    let about = AboutInfo {
        version: live.version.clone(),
        engine: live.engine.clone(),
    };
    let mut state = SettingsState::new(spaces, profiles, live.front_space, about);
    state.archive_keeps_edits = live.archive_keeps_edits;
    state.document_bound_sign_in = live.document_bound_sign_in;
    let agents = &live.agents;
    let ui2 = &live.ui2;
    let default_model = (agents.chosen_model.as_ref())
        .and_then(|chosen| agents.models.iter().position(|model| model.id == *chosen))
        .unwrap_or(0);
    state.prefs = Preferences {
        theme: theme_choice(live.appearance),
        surface: ui2.surface,
        search: live.search.clone(),
        startup: match live.restore_windows {
            true => Startup::Restore,
            false => Startup::Fresh,
        },
        ask_before_quitting: live.warn_before_quitting,
        ask_where_to_save: live.ask_where_to_save,
        archive_after: archive_choice(live.archive_after),
        close_agent_tabs: nearest(&AGENT_SECONDS, live.close_agent_tabs),
        unload_idle_tabs: live.unload_idle_tabs,
        restore_pinned_urls: live.restore_pinned_urls,
        page_zoom: nearest(&ZOOM_FACTORS, live.page_zoom),
        ask_before_profile_move: live.warn_moving_profiles,
        shield: live.ad_blocking,
        hide_cookie_notices: live.hide_cookie_notices,
        clean_links: live.clean_links,
        site_notifications: live.notification_prompts,
        relay_calls: live.relay_calls,
        crash_reports: live.crash_reports,
        daily_counts: live.daily_counts,
        pinned_in_number_keys: live.pinned_in_number_keys,
        last_tab_on_nine: live.last_tab_on_nine,
        sync: live.account.status == Status::On,
        sync_server: match live.account.server.trim() {
            "" => "Not set".into(),
            server => server.into(),
        },
        mcp: agents.other_apps,
        mcp_access: agents.others_start,
        starts: agents.starts,
        threads: agents.threads,
        thread_access: ui2.thread_access,
        default_model,
        effort: ui2.effort,
        see_tabs: agents.your_tabs,
        page_tools: agents.page_tools,
        notify: notify_choice(agents.notify),
        private_threads: ui2.private_threads,
        sidebar: ui2.sidebar,
        address_pill: ui2.address_pill,
        link_peek: live.link_previews,
        auto_picture_in_picture: live.auto_picture_in_picture,
        drag_to_split: ui2.drag_to_split,
        show_full_url: ui2.show_full_url,
        show_capture_menu: ui2.show_capture_menu,
        task_order: ui2.task_order,
        task_density: ui2.task_density,
        show_pins: ui2.show_pins,
        shrink_tabs: ui2.shrink_tabs,
        tab_preview: ui2.tab_preview,
        toolbar_passwords: ui2.toolbar_passwords,
        toolbar_extensions: ui2.toolbar_extensions,
        toolbar_downloads: ui2.toolbar_downloads,
        toolbar_ask: ui2.toolbar_ask,
        tab_cycle: ui2.tab_cycle,
        tab_edge: ui2.tab_edge,
        shared_ask: ui2.shared_ask,
        tab_layout: ui2.tab_layout,
        sections: ui2.sections,
        show_favorites: ui2.show_favorites,
        show_tasks: ui2.show_tasks,
        start_mode: ui2.start_mode,
        hide_window_buttons: ui2.hide_window_buttons,
        page_tint: ui2.page_tint,
        hover_video_preview: ui2.hover_video_preview,
        sign_in_peek: live.sign_in_peek,
        auto_update: live.automatic_updates,
        release_track: match live.nightly {
            true => ReleaseTrack::Nightly,
            false => ReleaseTrack::Official,
        },
        ..state.prefs
    };
    state.providers = agents.providers.clone();
    state.models = agents.models.clone();
    state.grants = agents.grants.clone();
    state.hooks = agents.hooks.clone();
    state.activity = agents.activity.clone();
    state.is_default = live.is_default;
    state.updates = live.updates.clone();
    state.account = live.account.signed_in();
    state.prefs.links_from_apps = live.link_rules.otherwise;
    state.prefs.little_windows = live.little_windows;
    state.link_rules = live.link_rules.rules.clone();
    state
}

pub fn carry(state: &mut SettingsState, fresh: SettingsState) {
    let same_places = state.spaces() == fresh.spaces() && state.profiles() == fresh.profiles();
    if !same_places {
        let old = std::mem::replace(state, fresh);
        state.room = old.room;
        state.carry_activity(&old);
        return;
    }
    state.prefs = fresh.prefs;
    state.providers = fresh.providers;
    state.models = fresh.models;
    state.grants = fresh.grants;
    state.hooks = fresh.hooks;
    state.take_activity(fresh.activity);
    state.is_default = fresh.is_default;
    state.updates = fresh.updates;
    state.account = fresh.account;
    state.link_rules = fresh.link_rules;
    state.about = fresh.about;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreSwitch {
    RestoreWindows,
    WarnBeforeQuitting,
    AskWhereToSave,
    UnloadIdleTabs,
    RestorePinnedUrls,
    WarnMovingProfiles,
    AdBlocking,
    HideCookieNotices,
    NotificationPrompts,
    RelayCalls,
    LinkPreviews,
    AutoPictureInPicture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Telemetry {
    CrashReports,
    DailyCount,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saving {
    Passwords,
    Addresses,
    Payments,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentEdit {
    Threads(bool),
    OtherApps(bool),
    YourTabs(bool),
    PageTools(bool),
    Notify(Nudge),
    Model(Cli, Arc<str>),
    OthersStart(Tier),
    StartsAt(Client, Tier),
    Revoke {
        agent: Arc<str>,
        site: Arc<str>,
    },
    Fence {
        profile: Arc<str>,
        site: Arc<str>,
    },
    Unfence {
        profile: Arc<str>,
        site: Arc<str>,
    },
    Unmark {
        profile: Arc<str>,
        site: Arc<str>,
    },
    AddHook(agents::hooks::HookEvent, Arc<str>),
    RemoveHook(u64),
    SavedLogins {
        profile: Arc<str>,
        on: bool,
    },
    SignInVault {
        profile: Arc<str>,
        vault: Vault,
        on: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    BitwardenUnlock(Arc<str>, Secret),
    Core(CoreSwitch, bool),
    ArchiveAfter(f64),
    CloseAgentTabs(f64),
    PageZoom(f64),
    Appearance(i32),
    SearchEngine(u64, Arc<str>),
    Saving(Arc<str>, Saving, bool),
    Telemetry(Telemetry, bool),
    App(AppSwitch, bool),
    Ui2(Ui2Prefs),
    Agents(AgentEdit),
    AutomaticUpdates(bool),
    Follow(Track),
    Update(Action),
    SignIn,
    MakeDefault,
    LinkRules(Vec<LinkRule>),
    LinkDestination(u64),
    Open(&'static str),
    Tab(&'static str),
    ChooseDownloads,
    Shell(Command),
    ResetShortcuts,
    ResetToolbar,
    Room(SettingsRoom),
    OpenModels,
    Connect(Arc<str>),
    CopyConfig,
    InstallCli,
    SignOut,
    RecoveryWords,
    DeleteAccount,
    Scope(Arc<str>),
    DeleteProfile(Arc<str>),
    ExportActivity(ActivityExport),
    ClearActivity(ActivityClear),
    Ungrant(Arc<str>, SiteList, Arc<str>),
    Kept(Pref),
    Close,
}

pub enum SettingsAction<'a> {
    Change(&'a Change, &'a SettingsState),
    Request(&'a Request),
}

pub const SITE_PERMISSIONS: &str = "chrome://settings/content";
pub const SITE_STORAGE: &str = "chrome://settings/content/all";
pub const CLEAR_DATA: &str = "chrome://settings/clearBrowserData";
pub const PASSWORDS: &str = "chrome://password-manager/passwords";
pub const PASSKEYS: &str = "chrome://settings/passkeys";
pub const CREDITS: &str = "chrome://credits";

fn ui2_of(state: &SettingsState) -> Ui2Prefs {
    let p = &state.prefs;
    Ui2Prefs {
        surface: p.surface,
        sidebar: p.sidebar,
        address_pill: p.address_pill,
        drag_to_split: p.drag_to_split,
        show_full_url: p.show_full_url,
        show_capture_menu: p.show_capture_menu,
        task_order: p.task_order,
        task_density: p.task_density,
        show_pins: p.show_pins,
        shrink_tabs: p.shrink_tabs,
        tab_preview: p.tab_preview,
        toolbar_passwords: p.toolbar_passwords,
        toolbar_extensions: p.toolbar_extensions,
        toolbar_downloads: p.toolbar_downloads,
        toolbar_ask: p.toolbar_ask,
        tab_cycle: p.tab_cycle,
        tab_edge: p.tab_edge,
        shared_ask: p.shared_ask,
        tab_layout: p.tab_layout,
        sections: p.sections,
        show_favorites: p.show_favorites,
        show_tasks: p.show_tasks,
        start_mode: p.start_mode,
        hide_window_buttons: p.hide_window_buttons,
        page_tint: p.page_tint,
        hover_video_preview: p.hover_video_preview,
        thread_access: p.thread_access,
        effort: p.effort,
        private_threads: p.private_threads,
    }
}

fn profile_switch(state: &SettingsState, profile: &Arc<str>, pref: Pref) -> Effect {
    let prefs = (state.profile(profile)).map_or(ProfilePrefs::default(), |it| it.prefs.clone());
    let (saving, on) = match pref {
        Pref::SavePasswords => (Saving::Passwords, prefs.save_passwords),
        Pref::SaveAddresses => (Saving::Addresses, prefs.save_addresses),
        Pref::SavePayments => (Saving::Payments, prefs.save_payments),
        Pref::AgentAutofill => {
            let (profile, on) = (profile.clone(), prefs.agent_autofill);
            return Effect::Agents(AgentEdit::SavedLogins { profile, on });
        }
        Pref::SignInOnePassword | Pref::SignInBitwarden => {
            let (vault, on) = match pref {
                Pref::SignInOnePassword => (Vault::OnePassword, prefs.sign_in_one_password),
                _ => (Vault::Bitwarden, prefs.sign_in_bitwarden),
            };
            let profile = profile.clone();
            return Effect::Agents(AgentEdit::SignInVault { profile, vault, on });
        }
        _ => return Effect::Kept(pref),
    };
    Effect::Saving(profile.clone(), saving, on)
}

fn model_effect(state: &SettingsState) -> Effect {
    let chosen = state.models.get(state.prefs.default_model);
    let cli = chosen.and_then(|model| {
        (Cli::ALL.into_iter())
            .find(|cli| cli.name() == &*model.provider)
            .map(|cli| (cli, model.id.clone()))
    });
    match cli {
        Some((cli, id)) => Effect::Agents(AgentEdit::Model(cli, id)),
        None => Effect::Room(SettingsRoom::Providers),
    }
}

fn pref_effect(pref: Pref, state: &SettingsState) -> Effect {
    let p = &state.prefs;
    let core = |switch: CoreSwitch, on: bool| Effect::Core(switch, on);
    match pref {
        Pref::AskBeforeQuitting => core(CoreSwitch::WarnBeforeQuitting, p.ask_before_quitting),
        Pref::AskWhereToSave => core(CoreSwitch::AskWhereToSave, p.ask_where_to_save),
        Pref::UnloadIdleTabs => core(CoreSwitch::UnloadIdleTabs, p.unload_idle_tabs),
        Pref::RestorePinnedUrls => match p.restore_pinned_urls {
            Some(on) => core(CoreSwitch::RestorePinnedUrls, on),
            None => Effect::Kept(pref),
        },
        Pref::AskBeforeProfileMove => {
            core(CoreSwitch::WarnMovingProfiles, p.ask_before_profile_move)
        }
        Pref::Shield => core(CoreSwitch::AdBlocking, p.shield),
        Pref::HideCookieNotices => match p.hide_cookie_notices {
            Some(on) => core(CoreSwitch::HideCookieNotices, on),
            None => Effect::Kept(pref),
        },
        Pref::SiteNotifications => core(CoreSwitch::NotificationPrompts, p.site_notifications),
        Pref::RelayCalls => core(CoreSwitch::RelayCalls, p.relay_calls),
        Pref::LinkPeek => core(CoreSwitch::LinkPreviews, p.link_peek),
        Pref::AutoPictureInPicture => {
            core(CoreSwitch::AutoPictureInPicture, p.auto_picture_in_picture)
        }
        Pref::Startup => core(CoreSwitch::RestoreWindows, p.startup == Startup::Restore),
        Pref::ArchiveAfter => Effect::ArchiveAfter(archive_seconds(p.archive_after)),
        Pref::CloseAgentTabs => Effect::CloseAgentTabs(
            AGENT_SECONDS
                .iter()
                .find(|(k, _)| *k == p.close_agent_tabs)
                .map_or(900., |(_, s)| *s),
        ),
        Pref::LinksFromApps => Effect::LinkDestination(p.links_from_apps),
        Pref::PageZoom => Effect::PageZoom(zoom_factor(p.page_zoom)),
        Pref::Theme => Effect::Appearance(appearance_code(p.theme)),
        Pref::SearchEngine => match p.search.keyword() {
            Some(keyword) => Effect::SearchEngine(p.search.profile, keyword.clone()),
            None => Effect::Kept(pref),
        },
        Pref::CrashReports => Effect::Telemetry(Telemetry::CrashReports, p.crash_reports),
        Pref::DailyCounts => Effect::Telemetry(Telemetry::DailyCount, p.daily_counts),
        Pref::CleanLinks => Effect::App(AppSwitch::CleanLinks, p.clean_links),
        Pref::PinnedInNumberKeys => {
            Effect::App(AppSwitch::PinnedInNumberKeys, p.pinned_in_number_keys)
        }
        Pref::LastTabOnNine => Effect::App(AppSwitch::LastTabOnNine, p.last_tab_on_nine),
        Pref::SignInPeek => Effect::App(AppSwitch::SignInPeek, p.sign_in_peek),
        Pref::Surface
        | Pref::Sidebar
        | Pref::AddressPill
        | Pref::DragToSplit
        | Pref::ShowFullUrl
        | Pref::ShowCaptureMenu
        | Pref::TaskOrder
        | Pref::TaskDensity
        | Pref::ShowPins
        | Pref::ShrinkTabs
        | Pref::TabPreview
        | Pref::ToolbarPasswords
        | Pref::ToolbarExtensions
        | Pref::ToolbarDownloads
        | Pref::ToolbarAsk
        | Pref::TabCycle
        | Pref::TabEdge
        | Pref::SharedAsk
        | Pref::TabLayout
        | Pref::SectionOrder
        | Pref::ShowFavorites
        | Pref::ShowTasks
        | Pref::StartMode
        | Pref::HideWindowButtons
        | Pref::PageTint
        | Pref::HoverVideoPreview
        | Pref::ThreadAccess
        | Pref::ReasoningEffort
        | Pref::PrivateThreads => Effect::Ui2(ui2_of(state)),
        Pref::Threads => Effect::Agents(AgentEdit::Threads(p.threads)),
        Pref::Mcp => Effect::Agents(AgentEdit::OtherApps(p.mcp)),
        Pref::McpAccess => Effect::Agents(AgentEdit::OthersStart(p.mcp_access)),
        Pref::ClaudeCodeStarts | Pref::CodexStarts | Pref::OtherAppStarts | Pref::CommandStarts => {
            match (client_of(pref), p.starts.of(pref)) {
                (Some(client), Some(tier)) => Effect::Agents(AgentEdit::StartsAt(client, tier)),
                _ => Effect::Kept(pref),
            }
        }
        Pref::SeeTabs => Effect::Agents(AgentEdit::YourTabs(p.see_tabs)),
        Pref::PageTools => Effect::Agents(AgentEdit::PageTools(p.page_tools)),
        Pref::NotifyMe => Effect::Agents(AgentEdit::Notify(nudge(p.notify))),
        Pref::DefaultModel => model_effect(state),
        Pref::AutoUpdate => Effect::AutomaticUpdates(p.auto_update),
        Pref::ReleaseTrack => Effect::Follow(match p.release_track {
            ReleaseTrack::Nightly => Track::Nightly,
            ReleaseTrack::Official => Track::Release,
        }),
        Pref::Sync => match (p.sync, state.account.is_some()) {
            (true, false) => Effect::SignIn,
            (false, true) => Effect::SignOut,
            _ => Effect::Kept(pref),
        },
        Pref::ProfileScope => Effect::Scope(state.scope().name.clone()),
        _ => Effect::Kept(pref),
    }
}

fn client_of(pref: Pref) -> Option<Client> {
    match pref {
        Pref::ClaudeCodeStarts => Some(Client::ClaudeCode),
        Pref::CodexStarts => Some(Client::Codex),
        Pref::OtherAppStarts => Some(Client::Other),
        Pref::CommandStarts => Some(Client::Command),
        _ => None,
    }
}

fn request_effect(pref: Pref) -> Effect {
    match pref {
        Pref::DefaultBrowser => Effect::MakeDefault,
        Pref::Account => Effect::SignIn,
        Pref::CheckNow => Effect::Update(Action::Check),
        Pref::Website => Effect::Open(woven_ui::settings::WEBSITE),
        Pref::Source => Effect::Open(woven_ui::settings::SOURCE),
        Pref::PrivacyPolicy => Effect::Open(build_info::PRIVACY_POLICY),
        Pref::SitePermissions => Effect::Tab(SITE_PERMISSIONS),
        Pref::SiteStorage => Effect::Tab(SITE_STORAGE),
        Pref::ClearData => Effect::Tab(CLEAR_DATA),
        Pref::ManagePasswords => Effect::Tab(PASSWORDS),
        Pref::SearchEngine | Pref::ManageSearchEngines => {
            Effect::Shell(Command::SiteSearchSettings)
        }
        Pref::ManagePasskeys => Effect::Tab(PASSKEYS),
        Pref::Licences => Effect::Tab(CREDITS),
        Pref::Downloads => Effect::ChooseDownloads,
        Pref::NewSpace => Effect::Shell(Command::NewSpace),
        Pref::NewProfile => Effect::Shell(Command::ChangeProfile(None)),
        Pref::Import => Effect::Shell(Command::Import),
        Pref::Export => Effect::Shell(Command::ExportSpace),
        Pref::RestoreBackup => Effect::Shell(Command::RestoreEarlierSidebar),
        Pref::ResetShortcuts => Effect::ResetShortcuts,
        Pref::ResetToolbar => Effect::ResetToolbar,
        Pref::AddProvider | Pref::DefaultModel => Effect::OpenModels,
        Pref::CopyConfig => Effect::CopyConfig,
        Pref::InstallCli => Effect::InstallCli,
        Pref::RecoveryWords => Effect::RecoveryWords,
        Pref::DeleteAccount => Effect::DeleteAccount,
        _ => Effect::Kept(pref),
    }
}

pub fn route(action: SettingsAction) -> Effect {
    match action {
        SettingsAction::Change(change, state) => match change {
            Change::Pref(pref) => pref_effect(*pref, state),
            Change::Profile(profile, pref) => profile_switch(state, profile, *pref),
            Change::Revoke(grant) => Effect::Agents(AgentEdit::Revoke {
                agent: grant.agent.clone(),
                site: grant.site.clone(),
            }),
            Change::Block { profile, site } => Effect::Agents(AgentEdit::Fence {
                profile: profile.clone(),
                site: site.clone(),
            }),
            Change::Unblock { profile, site } => Effect::Agents(AgentEdit::Unfence {
                profile: profile.clone(),
                site: site.clone(),
            }),
            Change::Unmark { profile, site } => Effect::Agents(AgentEdit::Unmark {
                profile: profile.clone(),
                site: site.clone(),
            }),
            Change::Ungrant { profile, list, key } => {
                Effect::Ungrant(profile.clone(), *list, key.clone())
            }
            Change::LinkRules => Effect::LinkRules(state.link_rules.clone()),
            Change::AddHook { event, command } => {
                Effect::Agents(AgentEdit::AddHook(*event, command.clone()))
            }
            Change::RemoveHook(id) => Effect::Agents(AgentEdit::RemoveHook(*id)),
            Change::BitwardenUnlock { profile, password } => {
                Effect::BitwardenUnlock(profile.clone(), password.clone())
            }
        },
        SettingsAction::Request(request) => match request {
            Request::Pref(pref) => request_effect(*pref),
            Request::Update(action) => Effect::Update(match action {
                UpdateAction::Check => Action::Check,
                UpdateAction::Show => Action::Show,
                UpdateAction::Restart => Action::Restart,
            }),
            Request::Provider(name) => Effect::Connect(name.clone()),
            Request::DeleteProfile(name) => Effect::DeleteProfile(name.clone()),
            Request::ExportActivity(export) => Effect::ExportActivity(export.clone()),
            Request::ClearActivity(clear) => Effect::ClearActivity(clear.clone()),
            Request::Close => Effect::Close,
        },
    }
}

fn saving_code(saving: Saving) -> u32 {
    match saving {
        Saving::Passwords => bc::BC_SAVE_PASSWORDS,
        Saving::Addresses => bc::BC_SAVE_ADDRESSES,
        Saving::Payments => bc::BC_SAVE_CARDS,
    }
}

fn offers_to_save(profile: u64, saving: Saving) -> bool {
    bc_safe::profile_offers_to_save(profile, saving_code(saving)).unwrap_or(false)
}

fn profile_ids() -> Vec<(u64, String)> {
    (bc_safe::profiles().into_iter())
        .map(|id| (id, bc_safe::profile_name(id)))
        .collect()
}

fn profile_id(name: &str) -> Option<u64> {
    let mut matches = profile_ids().into_iter().filter(|(_, other)| other == name);
    let (id, _) = matches.next()?;
    matches.next().is_none().then_some(id)
}

fn live_search(profile: u64) -> SearchEngines {
    if profile == 0 {
        return SearchEngines::default();
    }
    profile_search(
        profile,
        &bc_safe::profile_search_engine(profile),
        &bc_safe::profile_search_engines(profile),
    )
}

pub fn plain_sites(lines: &str) -> Vec<ListedSite> {
    (lines.lines().map(str::trim).filter(|line| !line.is_empty()))
        .map(|site| ListedSite {
            site: site.into(),
            cue: "".into(),
            key: site.into(),
        })
        .collect()
}

pub fn app_open_sites(lines: &str) -> Vec<ListedSite> {
    (lines.lines())
        .filter_map(|line| {
            let (origin, scheme) = line.split_once('\t')?;
            let host = origin.split_once("://").map_or(origin, |(_, host)| host);
            (!host.is_empty() && !scheme.is_empty()).then(|| ListedSite {
                site: host.into(),
                cue: format!("Opens {scheme}: links without asking").into(),
                key: line.into(),
            })
        })
        .collect()
}

pub fn zoomed_sites(lines: &str) -> Vec<ListedSite> {
    (lines.lines())
        .filter_map(|line| {
            let (host, percent) = line.split_once('\t')?;
            let percent: u32 = percent.trim().parse().ok()?;
            (!host.is_empty()).then(|| ListedSite {
                site: host.into(),
                cue: format!("{percent}%").into(),
                key: host.into(),
            })
        })
        .collect()
}

fn site_lists(services: &Services, profile: u64) -> SiteLists {
    let engine = bc_safe::system_engine_available();
    SiteLists {
        app_opens: app_open_sites(&services.app.app_opens(profile)),
        developer_mode: plain_sites(&bc_safe::developer_mode_sites(profile)),
        system_engine: match engine {
            true => plain_sites(&bc_safe::system_engine_sites(profile)),
            false => Vec::new(),
        },
        zoom: zoomed_sites(&services.app.zoomed_sites(profile)),
        filters: services.app.ad_filters(),
    }
}

fn ungrant(services: &Services, profile: &str, list: SiteList, key: &str, cx: &mut App) {
    let Some(id) = profile_id(profile) else {
        return log!("browser: ui2 settings: no profile named {profile}");
    };
    match list {
        SiteList::AppOpens => {
            if let Some((origin, scheme)) = key.split_once('\t') {
                services.app.forget_app_open(id, origin, scheme);
            }
        }
        SiteList::Zoom => services.app.reset_zoom(id, key, cx),
        SiteList::DeveloperMode => _ = bc_safe::developer_mode_turn_off_site(id, key),
        SiteList::SystemEngine => _ = bc_safe::system_engine_use_site(id, key, false),
        SiteList::Filters => services.app.remove_ad_filter(key),
    }
}

fn save_bitwarden_unlock(profile: &str, password: &Secret, cx: &App) {
    let folder = agents::global(cx).and_then(|agents| agents.read(cx).folder_named(profile));
    if let Some(folder) = folder
        && !crate::vault_unlock::save(Vault::Bitwarden, &folder, password.as_str())
    {
        log!("couldn't keep the Bitwarden master password in the Keychain");
    }
}

fn saved_logins_for(profile: &str, cx: &App) -> bool {
    let Some(agents) = agents::global(cx) else {
        return false;
    };
    let agents = agents.read(cx);
    (agents.folder_named(profile)).is_some_and(|folder| agents.saved_logins(&folder))
}

fn sign_in_vaults_for(profile: &str, cx: &App) -> (bool, bool, Option<bool>) {
    let Some(agents) = agents::global(cx) else {
        return (false, false, None);
    };
    let agents = agents.read(cx);
    let Some(folder) = agents.folder_named(profile) else {
        return (false, false, None);
    };
    let bitwarden = agents.sign_in_vault(&folder, Vault::Bitwarden);
    let kept = (crate::vault_unlock::kept_here())
        .then(|| bitwarden && crate::vault_unlock::saved(Vault::Bitwarden, &folder));
    (
        agents.sign_in_vault(&folder, Vault::OnePassword),
        bitwarden,
        kept,
    )
}

fn listed_for(profile: &str, cx: &App) -> (Vec<Arc<str>>, Vec<Arc<str>>) {
    let Some(agents) = agents::global(cx) else {
        return Default::default();
    };
    let agents = agents.read(cx);
    let Some(folder) = agents.folder_named(profile) else {
        return Default::default();
    };
    let folder = folder.as_str();
    let shown = |sites: &[String]| sites.iter().map(|site| site.as_str().into()).collect();
    (
        shown(agents.fenced(folder)),
        shown(&agents.sensitive_sites(folder)),
    )
}

fn account_provider(agents: &Agents, wire: &'static dyn agents::model::Wire) -> Provider {
    use agents::accounts::Row;
    let maker = agents::provider::maker_of(wire.maker());
    let (connected, busy, status): (bool, bool, Arc<str>) = match agents.account_row(wire.id()) {
        Row::SignedIn => (true, false, "".into()),
        Row::SigningIn => (false, true, "Signing in…".into()),
        Row::Failed(said) => (false, false, said.into()),
        Row::Idle => (false, false, "".into()),
    };
    Provider {
        name: wire.name().into(),
        connected,
        busy,
        status,
        by: maker.map(|(name, ..)| name),
        glyph: maker.map(|(_, mark, size)| (mark, size)),
        signs_in: wire.sign_in().map(|oauth| oauth.words),
    }
}

fn live_agents(profile: u64, cx: &App) -> LiveAgents {
    let Some(agents) = agents::global(cx) else {
        return LiveAgents::default();
    };
    let agents = agents.read(cx);
    let connected = |cli: Cli| agents.found(cli) == woven_agents::ready::Ready::SignedIn;
    let providers = agents::accounts::offered()
        .map(|wire| account_provider(&agents, wire))
        .collect();
    let account_models = (agents.loop_accounts().iter()).flat_map(|account| {
        (account.models.iter()).map(|model| ModelChoice {
            efforts: Effort::supported(model.caps.efforts.iter().map(String::as_str)),
            provider: account.maker.as_ref().into(),
            id: model.id.as_str().into(),
            label: plain(&model.name),
        })
    });
    let models = (Cli::ALL.into_iter().filter(|cli| connected(*cli)))
        .flat_map(|cli| {
            (agents.task_listing(cli).listed.into_iter()).map(move |(id, label)| ModelChoice {
                efforts: Effort::supported(cli.caps().efforts.iter().copied()),
                provider: cli.name().into(),
                id: id.into(),
                label: plain(&label),
            })
        })
        .chain(account_models)
        .collect();
    let chosen_model = (Cli::ALL.into_iter())
        .find(|cli| connected(*cli))
        .map(|cli| agents.task_model(cli))
        .filter(|chosen| !chosen.is_empty())
        .map(Arc::from);
    let now = SystemTime::now();
    let activity = activity::log_of(&agents, profile, now);
    let grants = (agents.granted().into_iter())
        .map(|(agent, site, may)| SiteGrant {
            name: agents.answers_name(&agent).into(),
            agent: agent.into(),
            site: site.as_ref().into(),
            never: !may,
        })
        .collect();
    let hooks = (agents.hooks().iter())
        .map(|hook| hook_row(hook, now))
        .collect();
    let start = |client: Client| {
        (agents.is_connected(client) || agents.is_stale(client)).then(|| agents.starts_at(client))
    };
    let starts = AppStarts {
        claude_code: start(Client::ClaudeCode),
        codex: start(Client::Codex),
        other: start(Client::Other),
        command: start(Client::Command),
    };
    LiveAgents {
        threads: agents.threads(),
        other_apps: agents.other_apps(),
        your_tabs: agents.your_tabs(),
        page_tools: agents.page_tools(),
        notify: agents.notify(),
        providers,
        models,
        chosen_model,
        activity,
        grants,
        hooks,
        others_start: agents.others_start(),
        starts,
    }
}

pub fn gather(services: &Services, cx: &App) -> Live {
    let synced = account::synced(cx);
    let profiles: Vec<(u64, String)> = profile_ids();
    let front_space = services.app.front_space(cx);
    let front_profile = bc_safe::space_profile(front_space);
    let spaces = (bc_safe::spaces().into_iter())
        .filter(|space| bc_safe::space_agent(*space).is_empty())
        .map(|space| {
            let profile = bc_safe::space_profile(space);
            LiveSpace {
                id: space,
                name: bc_safe::space_name(space).into(),
                profile: bc_safe::profile_name(profile).into(),
            }
        })
        .collect();
    let app = &services.app;
    let followed = updates::followed(cx);
    let automatic = updates::automatic(cx);
    Live {
        version: build_info::version().into(),
        engine: (build_info::ENGINE_VERSION.clone())
            .unwrap_or_default()
            .into(),
        nightly: followed.unwrap_or(updates::built(cx)) == Track::Nightly,
        updates: update_info(
            updates::updater(cx),
            &updates::stage(cx),
            followed,
            automatic,
        ),
        archive_keeps_edits: app.archive_keeps_edits(),
        document_bound_sign_in: agents::global(cx)
            .is_some_and(|agents| agents.read(cx).document_bound_sign_in()),
        automatic_updates: automatic.unwrap_or(false),
        is_default: app.is_default_browser(),
        appearance: shell::app_appearance(cx),
        ui2: ui2_prefs(cx),
        search: live_search(front_profile),
        restore_windows: bc_safe::restore_windows(),
        warn_before_quitting: bc_safe::warn_before_quitting(),
        ask_where_to_save: bc_safe::ask_where_to_save(),
        archive_after: if front_profile != 0 {
            bc_safe::profile_archive_after(front_profile)
        } else {
            bc_safe::archive_after()
        },
        close_agent_tabs: bc_safe::agent_tabs_close_after(),
        unload_idle_tabs: bc_safe::unload_idle_tabs(),
        restore_pinned_urls: services.app.restore_pinned_urls(),
        page_zoom: bc_safe::page_zoom(),
        warn_moving_profiles: bc_safe::warn_moving_profiles(),
        ad_blocking: bc_safe::ad_blocking(),
        hide_cookie_notices: services.app.cookie_notices_hidden(),
        clean_links: app.switch(AppSwitch::CleanLinks, cx),
        notification_prompts: bc_safe::notification_prompts(),
        relay_calls: bc_safe::relay_calls(),
        link_previews: bc_safe::link_previews(),
        auto_picture_in_picture: bc_safe::auto_picture_in_picture(),
        crash_reports: bc_safe::send_crash_reports(),
        daily_counts: daily_count::on(std::path::Path::new(&profile_dir())),
        pinned_in_number_keys: app.switch(AppSwitch::PinnedInNumberKeys, cx),
        last_tab_on_nine: app.switch(AppSwitch::LastTabOnNine, cx),
        sign_in_peek: app.switch(AppSwitch::SignInPeek, cx),
        account: LiveAccount {
            status: synced.status,
            email: synced.email.as_ref().into(),
            server: synced.server.as_ref().into(),
        },
        agents: live_agents(app.personal_profile(cx).unwrap_or_default(), cx),
        profiles: (profiles.into_iter())
            .map(|(id, name)| {
                let (blocked, sensitive) = listed_for(&name, cx);
                let saved_logins = saved_logins_for(&name, cx);
                let (sign_in_one_password, sign_in_bitwarden, bitwarden_unlock) =
                    sign_in_vaults_for(&name, cx);
                LiveProfile {
                    name: name.into(),
                    blocked,
                    sensitive,
                    lists: site_lists(services, id),
                    save_passwords: offers_to_save(id, Saving::Passwords),
                    save_addresses: offers_to_save(id, Saving::Addresses),
                    save_payments: offers_to_save(id, Saving::Payments),
                    saved_logins,
                    sign_in_one_password,
                    sign_in_bitwarden,
                    bitwarden_unlock,
                }
            })
            .collect(),
        spaces,
        front_space,
        link_rules: services.link_rules.rules(),
        little_windows: services.link_rules.little_windows(),
    }
}

fn set_core(switch: CoreSwitch, on: bool) {
    match switch {
        CoreSwitch::RestoreWindows => bc_safe::set_restore_windows(on),
        CoreSwitch::WarnBeforeQuitting => bc_safe::set_warn_before_quitting(on),
        CoreSwitch::AskWhereToSave => bc_safe::set_ask_where_to_save(on),
        CoreSwitch::UnloadIdleTabs => bc_safe::set_unload_idle_tabs(on),
        CoreSwitch::RestorePinnedUrls => {}
        CoreSwitch::WarnMovingProfiles => bc_safe::set_warn_moving_profiles(on),
        CoreSwitch::AdBlocking => bc_safe::set_ad_blocking(on),
        CoreSwitch::HideCookieNotices => {}
        CoreSwitch::NotificationPrompts => bc_safe::set_notification_prompts(on),
        CoreSwitch::RelayCalls => bc_safe::set_relay_calls(on),
        CoreSwitch::LinkPreviews => bc_safe::set_link_previews(on),
        CoreSwitch::AutoPictureInPicture => bc_safe::set_auto_picture_in_picture(on),
    }
}

fn edit_agents(edit: AgentEdit, cx: &mut App) {
    let Some(agents) = agents::global(cx) else {
        return;
    };
    agents.update(cx, |agents: &mut Agents, cx| match edit {
        AgentEdit::Threads(on) => agents.set_threads(on, cx),
        AgentEdit::OtherApps(on) => agents.set_other_apps(on, cx),
        AgentEdit::YourTabs(on) => agents.set_your_tabs(on, cx),
        AgentEdit::PageTools(on) => agents.set_page_tools(on, cx),
        AgentEdit::Notify(nudge) => agents.set_notify(nudge, cx),
        AgentEdit::Model(cli, id) => agents.set_task_model(cli, &id, cx),
        AgentEdit::OthersStart(tier) => agents.set_others_start(tier, cx),
        AgentEdit::StartsAt(client, tier) => agents.set_starts_at(client, tier, cx),
        AgentEdit::Revoke { agent, site } => agents.revoke(&agent, Some(&site), cx),
        AgentEdit::AddHook(event, command) => _ = agents.add_hook(event, &command, cx),
        AgentEdit::RemoveHook(id) => agents.remove_hook(id, cx),
        AgentEdit::Fence { profile, site } => {
            if let Some(folder) = agents.folder_named(&profile) {
                agents.fence(&folder, &site, cx);
            }
        }
        AgentEdit::Unfence { profile, site } => {
            if let Some(folder) = agents.folder_named(&profile) {
                agents.unfence(&folder, &site, cx);
            }
        }
        AgentEdit::Unmark { profile, site } => {
            if let Some(folder) = agents.folder_named(&profile) {
                agents.mark_sensitive(&folder, &site, false, cx);
            }
        }
        AgentEdit::SavedLogins { profile, on } => {
            if let Some(folder) = agents.folder_named(&profile) {
                agents.set_saved_logins(&folder, on, cx);
            }
        }
        AgentEdit::SignInVault { profile, vault, on } => {
            if let Some(folder) = agents.folder_named(&profile) {
                agents.set_sign_in_vault(&folder, vault, on, cx);
            }
        }
    });
}

fn open_url(url: &str, cx: &mut App) {
    let url = match url.contains("://") {
        true => url.to_owned(),
        false => format!("https://{url}"),
    };
    cx.open_url(&url);
}

pub fn apply_settings_action(action: SettingsAction, services: &Services, cx: &mut App) {
    let effect = route(action);
    log!("browser: ui2 settings {effect:?}");
    run(effect, services, cx);
}

fn run(effect: Effect, services: &Services, cx: &mut App) {
    match effect {
        Effect::Core(CoreSwitch::HideCookieNotices, on) => {
            services.app.set_cookie_notices_hidden(on)
        }
        Effect::Core(CoreSwitch::RestorePinnedUrls, on) => services.app.set_restore_pinned_urls(on),
        Effect::Core(CoreSwitch::WarnBeforeQuitting, on) => {
            set_core(CoreSwitch::WarnBeforeQuitting, on);
            services.app.quit_warning_changed(cx);
        }
        Effect::Core(switch, on) => set_core(switch, on),
        Effect::ArchiveAfter(seconds) => {
            let profile = bc_safe::space_profile(services.app.front_space(cx));
            if profile == 0 || !bc_safe::profile_set_archive_after(profile, seconds) {
                crate::toast::show(
                    "Open a regular profile to change inactive tabs.",
                    None,
                    std::time::Duration::from_secs(3),
                    cx,
                );
            }
        }
        Effect::CloseAgentTabs(seconds) => bc_safe::set_agent_tabs_close_after(seconds),
        Effect::PageZoom(factor) => bc_safe::set_page_zoom(factor),
        Effect::Appearance(code) => {
            bc_safe::set_appearance(code);
            services.app.appearance_changed(cx);
        }
        Effect::SearchEngine(profile, keyword) => {
            if profile == 0
                || bc_safe::space_profile(services.app.front_space(cx)) != profile
                || bc_safe::profile_set_search_engine(profile, &keyword) != Some(true)
            {
                crate::toast::show(
                    "That search engine is unavailable in this profile. Choose another or open Manage search engines.",
                    None,
                    std::time::Duration::from_secs(4),
                    cx,
                );
                refresh_window(services, cx);
            }
        }
        Effect::Saving(profile, saving, on) => {
            if let Some(id) = profile_id(&profile) {
                bc_safe::profile_set_offers_to_save(id, saving_code(saving), on);
            }
        }
        Effect::Telemetry(Telemetry::CrashReports, on) => bc_safe::set_send_crash_reports(on),
        Effect::Telemetry(Telemetry::DailyCount, on) => services.app.set_daily_count(on, cx),
        Effect::App(which, on) => services.app.set_switch(which, on, cx),
        Effect::Ui2(prefs) => save_ui2_prefs(prefs, cx),
        Effect::Agents(edit) => edit_agents(edit, cx),
        Effect::BitwardenUnlock(profile, password) => {
            save_bitwarden_unlock(&profile, &password, cx)
        }
        Effect::AutomaticUpdates(on) => updates::set_automatic(on, cx),
        Effect::Follow(track) => updates::follow(track, cx),
        Effect::Update(action) => updates::act(action, cx),
        Effect::SignIn => {
            let state = account::synced(cx);
            if state.status != Status::SignedOut {
                sign_out(&services.account, cx);
            } else if devices::configured(&state) {
                services.account.sign_in();
            }
        }
        Effect::SignOut => sign_out(&services.account, cx),
        Effect::RecoveryWords => copy_recovery_words(&services.account, cx),
        Effect::DeleteAccount => delete_account(&services.account, cx),
        Effect::MakeDefault => services.app.make_default_browser(),
        Effect::LinkRules(rows) => {
            let host = &services.link_rules;
            let mut rules = host.rules();
            rules.rules = rows;
            host.set_rules(&rules);
        }
        Effect::LinkDestination(target) => {
            let host = &services.link_rules;
            if target == link_rules::FRONT
                || (target == link_rules::LITTLE && host.little_windows())
                || host.spaces().iter().any(|(id, _)| *id == target)
            {
                let mut rules = host.rules();
                rules.otherwise = target;
                host.set_rules(&rules);
            } else {
                refresh_window(services, cx);
            }
        }
        Effect::Open(url) => open_url(url, cx),
        Effect::Tab(url) => {
            let app = services.app.clone();
            close_settings_window(cx);
            cx.defer(move |cx| app.open_tab(url, cx));
        }
        Effect::ChooseDownloads => services.app.choose_downloads(cx),
        Effect::Shell(command) => {
            let app = services.app.clone();
            close_settings_window(cx);
            cx.defer(move |cx| app.run(command, cx));
        }
        Effect::ResetShortcuts => services.app.reset_shortcuts(cx),
        Effect::ResetToolbar => {
            let mut prefs = ui2_prefs(cx);
            prefs.restore_toolbar();
            save_ui2_prefs(prefs, cx);
        }
        Effect::Room(room) => show_room(room, cx),
        Effect::OpenModels => show_room(SettingsRoom::Providers, cx),
        Effect::Connect(provider) => connect(&provider, cx),
        Effect::CopyConfig => copy_config(cx),
        Effect::InstallCli => show_room(SettingsRoom::BrowsingDev, cx),
        Effect::DeleteProfile(name) => match profile_id(&name) {
            Some(id) => run(
                Effect::Shell(Command::DeleteProfile(Some(id))),
                services,
                cx,
            ),
            None => log!("browser: ui2 settings: no profile named {name}"),
        },
        Effect::Scope(profile) => log!("browser: ui2 settings for profile {profile}"),
        Effect::Ungrant(profile, list, key) => {
            ungrant(services, &profile, list, &key, cx);
            refresh_window(services, cx);
        }
        Effect::Kept(_) => refresh_window(services, cx),
        Effect::ExportActivity(export) => activity::export(export, cx),
        Effect::ClearActivity(clear) => activity::clear(clear, cx),
        Effect::Close => close_settings_window(cx),
    }
}

fn confirm(
    message: String,
    detail: String,
    action: &'static str,
    on_return: Return,
    confirmed: Box<dyn FnOnce(&mut App)>,
    cx: &mut App,
) {
    let Some(target) = cx.try_global::<SettingsWindow>().map(|s| s.window) else {
        return dialog::ask_returning(None, message, detail, action, on_return, confirmed, cx);
    };
    cx.defer(move |cx| {
        _ = target.update(cx, |_, window, cx| {
            let Some(settings) = cx
                .try_global::<SettingsWindow>()
                .filter(|s| s.window == target)
            else {
                return;
            };
            let prompt = match settings.prompt.clone() {
                Some(prompt) => prompt,
                None => {
                    struct InSettings;
                    impl dialog::Host for InSettings {
                        fn show(&self, _: Option<u64>, _: Option<Bounds<Pixels>>, _: bool) {}
                        fn hide(&self) {}
                    }
                    let prompt = dialog::in_window(Rc::new(InSettings), cx);
                    let mut visible = false;
                    cx.observe_in(&prompt, window, move |view, prompt, window, cx| {
                        let showing = dialog::asks(&prompt, cx);
                        if visible && !showing {
                            dialog::give_back(&prompt, &view.focus_handle(cx), window, cx);
                        }
                        visible = showing;
                    })
                    .detach();
                    cx.global_mut::<SettingsWindow>().prompt = Some(prompt.clone());
                    prompt
                }
            };
            dialog::ask_in(
                &prompt, message, detail, action, on_return, confirmed, window, cx,
            );
        });
    });
}

fn sign_out(host: &Rc<dyn account::Host>, cx: &mut App) {
    let host = host.clone();
    let shown = account::synced(cx);
    if shown.status == Status::SignedOut {
        return;
    }
    confirm(
        format!("Disconnect from {}?", shown.server),
        "Sync stops on this device. Your local data stays here. Save your recovery words before disconnecting your last device.".into(),
        "Disconnect",
        Return::Cancel,
        Box::new(move |cx| if account::synced(cx)==shown {host.sign_out()}),
        cx,
    );
}

fn copy_recovery_words(host: &Rc<dyn account::Host>, cx: &mut App) {
    let host = host.clone();
    let shown = account::synced(cx);
    if !matches!(shown.status, Status::FirstDevice | Status::On) {
        return;
    }
    let first = shown.status == Status::FirstDevice;
    confirm(
        if first {"Start encrypted sync and copy the recovery words?"}else{"Copy your recovery words?"}.into(),
        concat!("Anyone with the words can read your synced data, including passwords. Save them securely. ", env!("PRODUCT_TITLE"), " clears its copy from the clipboard after 90 seconds.").into(),
        if first{"Start Sync and Copy"}else{"Copy"},
        Return::Cancel,
        Box::new(move |cx| {
            if account::synced(cx)!=shown{return;}
            let words = zeroize::Zeroizing::new(host.recovery_words());
            if !words.is_empty() {
                host.copy_secret(&words, account::WORDS_KEPT, cx);
                log!("browser: ui2 settings recovery words copied");
            }
        }),
        cx,
    );
}

fn delete_account(host: &Rc<dyn account::Host>, cx: &mut App) {
    let host = host.clone();
    let shown = account::synced(cx);
    if shown.status != Status::On {
        return;
    }
    confirm(
        format!("Delete the sync account {} from {}?",shown.email,shown.server),
        "This deletes the account, its synced data and its devices from the server. This browser keeps its Spaces, pinned tabs and passwords.".into(),
        "Delete Sync Account",
        Return::Nothing,
        Box::new(move |cx| if account::synced(cx)==shown {host.delete_account()}),
        cx,
    );
}

fn connect(provider: &str, cx: &mut App) {
    let Some(agents) = agents::global(cx) else {
        return;
    };
    let account = agents::accounts::offered().find(|wire| wire.name() == provider);
    if let Some(wire) = account {
        return connect_account(wire, cx);
    }
    let disconnect = agents.update(cx, |agents, cx| {
        use woven_agents::sign_in::Row;
        let signed_in = |cli: &Cli| agents.found(*cli) == woven_agents::ready::Ready::SignedIn;
        let cli = Cli::ALL.into_iter().find(|cli| cli.name() == provider);
        let Some(cli) = cli else {
            log!("browser: ui2 settings has no provider to connect");
            return None;
        };
        if matches!(agents.sign_in_row(cli), Row::Installing | Row::SigningIn) {
            agents.cancel_sign_in(cli);
            return None;
        }
        if signed_in(&cli) {
            return Some(cli);
        }
        agents.sign_in(cli, cx);
        None
    });
    if let Some(cli) = disconnect {
        confirm(
            format!("Disconnect {}?", cli.name()),
            "Agent threads using this provider will stop until you sign in again.".into(),
            "Disconnect",
            Return::Action,
            Box::new(move |cx| {
                if let Some(agents) = agents::global(cx) {
                    agents.update(cx, |agents, cx| agents.sign_out(cli, cx));
                }
            }),
            cx,
        );
    }
}

fn connect_account(wire: &'static dyn agents::model::Wire, cx: &mut App) {
    use agents::accounts::Row;
    let Some(agents) = agents::global(cx) else {
        return;
    };
    let row = agents.read(cx).account_row(wire.id());
    match row {
        Row::SigningIn => agents.update(cx, |agents, _| agents.cancel_account_sign_in(wire.id())),
        Row::SignedIn => confirm(
            format!("Sign out of {}?", wire.name()),
            "Agent threads using this account will stop until you sign in again.".into(),
            "Sign Out",
            Return::Action,
            Box::new(move |cx| {
                if let Some(agents) = agents::global(cx) {
                    agents.update(cx, |agents, cx| agents.sign_out_account(wire.id(), cx));
                }
            }),
            cx,
        ),
        Row::Idle | Row::Failed(_) => {
            agents.update(cx, |agents, cx| agents.sign_in_account(wire.id(), cx))
        }
    }
}

fn copy_config(cx: &mut App) {
    let Some(agents) = agents::global(cx) else {
        return;
    };
    match agents.read(cx).setup(Client::Other) {
        Some(setup) => {
            cx.write_to_clipboard(ClipboardItem::new_string(setup));
            log!("browser: ui2 settings MCP config copied");
        }
        None => agents.update(cx, |agents, cx| agents.connect(Client::Other, cx)),
    }
}

mod lock;
pub(crate) mod panels;
pub mod profiles;
pub(crate) mod rules;
mod shortcuts;
mod timeline;
mod utility;
mod vault;
pub(crate) use timeline::review_ocr;
mod activity;
pub mod blocker;
mod connectors;
mod developer;
mod devices;
mod diagnostics;
pub mod languages;
mod library;
mod peers;
mod quick;

pub use activity::{ACTIVITY_EXPORT, inspect_task_activity};
pub use diagnostics::{DIAGNOSTICS_EXPORT, RuntimeEvent, Section as DiagnosticsSection};

pub fn select_diagnostics(section: DiagnosticsSection, cx: &mut App) {
    if let Some(view) = cx
        .try_global::<SettingsWindow>()
        .and_then(|s| s.diagnostics.upgrade())
    {
        view.update(cx, |v, cx| v.select(section, cx));
    }
}

struct Glue {
    channels: gpui::Entity<peers::Channels>,
    developer: gpui::Entity<developer::Developers>,
    devices: gpui::Entity<devices::Devices>,
    connectors: gpui::Entity<connectors::Manager>,
    shortcuts: gpui::Entity<shortcuts::Editor>,
    quick: gpui::Entity<quick::Editor>,
    timeline: gpui::Entity<timeline::Timeline>,
    vault: gpui::Entity<vault::VaultView>,
    library: std::collections::HashMap<SettingsRoom, gpui::Entity<library::LibraryView>>,
    models: gpui::Entity<panels::Models>,
    utilities: std::collections::HashMap<SettingsRoom, gpui::Entity<utility::Utility>>,
    languages: gpui::Entity<languages::Languages>,
    blocker: gpui::Entity<blocker::Blocker>,
    diagnostics: gpui::Entity<diagnostics::Diagnostics>,
    services: Services,
}

impl SettingsHost for Glue {
    fn cover(&self, cx: &App) -> Option<gpui::AnyElement> {
        dialog::cover(cx.try_global::<SettingsWindow>()?.prompt.as_ref()?, cx)
    }

    fn panel(&self, room: SettingsRoom, _cx: &App) -> Option<gpui::AnyElement> {
        match room {
            SettingsRoom::Channels => Some(self.channels.clone().into_any_element()),
            SettingsRoom::BrowsingDev => Some(self.developer.clone().into_any_element()),
            SettingsRoom::SyncAccount => Some(self.devices.clone().into_any_element()),
            SettingsRoom::Shortcuts => Some(self.shortcuts.clone().into_any_element()),
            SettingsRoom::Mcps => Some(self.connectors.clone().into_any_element()),
            SettingsRoom::Lasso => Some(self.quick.clone().into_any_element()),
            SettingsRoom::Context => Some(self.timeline.clone().into_any_element()),
            SettingsRoom::Vault => Some(self.vault.clone().into_any_element()),
            SettingsRoom::Providers => Some(self.models.clone().into_any_element()),
            SettingsRoom::Languages => Some(self.languages.clone().into_any_element()),
            SettingsRoom::Blocker => Some(self.blocker.clone().into_any_element()),
            SettingsRoom::Diagnostics => Some(self.diagnostics.clone().into_any_element()),
            _ => self
                .utilities
                .get(&room)
                .map(|view| view.clone().into_any_element())
                .or_else(|| {
                    self.library
                        .get(&room)
                        .map(|view| view.clone().into_any_element())
                }),
        }
    }
    fn editing(&self, window: &gpui::Window, cx: &App) -> bool {
        woven_text_input::typing_in(window, cx)
    }
    fn search_terms(&self, room: SettingsRoom) -> &'static str {
        match room {
            SettingsRoom::Channels => {
                "personal assistant sender channels private pairing remote hosts alerts roles worker Apple Messages Slack Telegram Discord"
            }
            SettingsRoom::BrowsingDev => {
                "developers local client browser command terminal cli mcp history grant timeline memory memories skills read only"
            }
            SettingsRoom::Providers => {
                "models providers account claude openai gemini anthropic api key connection local server ollama lm studio self hosted commands sandbox runner trust terminal cli antigravity agy"
            }
            SettingsRoom::Shortcuts => {
                "hotkey keyboard shortcuts key bindings remap conflicts command keys"
            }
            SettingsRoom::Vault => {
                "encrypted vault item verification codes secure notes api key login authenticator passphrase weak reused check passwords backup restore import export recovery rotate"
            }
            SettingsRoom::Context => {
                "context awareness local timeline recall visit history retention storage encryption page text pause summary summarize review search queries lasso text recognition ocr"
            }
            SettingsRoom::SpacesProfiles => {
                "tidy tabs groups rules sort site organization profiles rename icon color move switch"
            }
            SettingsRoom::Mini => "mini popup shortcut quick task window global option space",
            SettingsRoom::Lasso => {
                "lasso selection copy shortcut image text prompt modifier translate"
            }
            SettingsRoom::Usage => {
                "csv tokens price costs model estimate requests budget daily spending limit"
            }
            SettingsRoom::Capabilities => "skills instructions customization import system",
            SettingsRoom::Integration => {
                "integration this mac computer use password managers extensions bitwarden 1password icloud apple passwords keepassxc messages"
            }
            SettingsRoom::Mcps => {
                "connectors servers tools model context protocol mcp command remote figma granola blender"
            }
            SettingsRoom::Projects => "workspace tasks routines folders instructions",
            SettingsRoom::Memories => {
                "memory knowledge markdown notes search recall history linked folder obsidian index sources letta gbrain supermemory local namespace"
            }
            SettingsRoom::Routines => "schedules tasks prompts automation run",
            SettingsRoom::Permissions => {
                "folder access read edit view tool rules allow ask deny approve request"
            }
            SettingsRoom::Notifications => "sound tasks sites",
            SettingsRoom::SyncAccount => concat!(
                env!("PRODUCT_TITLE"),
                " account sign in login log in self hosted sync server devices pair revoke disconnect recovery words encrypted"
            ),
            SettingsRoom::Languages => {
                "languages language website accept order translate translation translate into interface locale"
            }
            SettingsRoom::About => {
                "version chromium check for updates release channel automatic updates"
            }
            SettingsRoom::Diagnostics => diagnostics::SEARCH_TERMS,
            SettingsRoom::Blocker => {
                "content blocker ad block filter lists ublock custom filters rules test unsupported cache reset site exceptions sites that show ads"
            }
            _ => "",
        }
    }
    fn changed(&self, change: &Change, state: &SettingsState, cx: &mut App) {
        apply_settings_action(SettingsAction::Change(change, state), &self.services, cx);
    }

    fn request(&self, request: Request, cx: &mut App) {
        apply_settings_action(SettingsAction::Request(&request), &self.services, cx);
    }
}

pub fn inspect_project(space: u64, id: Option<&str>, cx: &mut App) {
    if let Some(view) = cx
        .try_global::<SettingsWindow>()
        .and_then(|s| s.projects.upgrade())
    {
        view.update(cx, |v, cx| v.jump(space, id, cx));
    }
}

struct SettingsWindow {
    prompt: Option<gpui::Entity<dialog::Dialog>>,
    diagnostics: gpui::WeakEntity<diagnostics::Diagnostics>,
    developer: gpui::WeakEntity<developer::Developers>,
    channels: gpui::WeakEntity<peers::Channels>,
    models: gpui::WeakEntity<panels::Models>,
    devices: gpui::WeakEntity<devices::Devices>,
    connectors: gpui::WeakEntity<connectors::Manager>,
    projects: gpui::WeakEntity<library::LibraryView>,
    memories: gpui::WeakEntity<library::LibraryView>,
    vault: gpui::WeakEntity<vault::VaultView>,
    timeline: gpui::WeakEntity<timeline::Timeline>,
    window: WindowHandle<SettingsView>,
    services: Services,
}

impl Global for SettingsWindow {}

pub fn sync_devices_changed(peers: Vec<account::Device>, cx: &mut App) {
    if let Some(view) = cx
        .try_global::<SettingsWindow>()
        .and_then(|s| s.devices.upgrade())
    {
        view.update(cx, |v, cx| v.receive(peers, cx));
    }
}

pub fn lock_private_stores(cx: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    crate::dictation::cancel();
    #[cfg(target_os = "macos")]
    crate::window_picker::cancel();
    shell::ask::mini::lock(cx);
    shell::quick::cancel(cx);
    if let Some(window) = cx.try_global::<SettingsWindow>() {
        let memories = window.memories.clone();
        let channels = window.channels.clone();
        let devices = window.devices.clone();
        let (vault, timeline, connectors, models, developer) = (
            window.vault.clone(),
            window.timeline.clone(),
            window.connectors.clone(),
            window.models.clone(),
            window.developer.clone(),
        );
        _ = memories.update(cx, |v, cx| v.close_memory_forms(true, cx));
        _ = developer.update(cx, |v, cx| v.reset(cx));
        _ = channels.update(cx, |v, cx| v.reset(cx));
        _ = devices.update(cx, |v, cx| v.reset(cx));
        _ = models.update(cx, |v, cx| v.leave(cx));
        _ = connectors.update(cx, |v, cx| v.reset(cx));
        _ = vault.update(cx, |v, cx| v.close(cx));
        _ = timeline.update(cx, |v, cx| v.close(cx));
    }
    if let Some(a) = agents::global(cx) {
        a.update(cx, |a, cx| {
            a.stop_connectors(cx);
            a.revoke_local_clients(cx);
            a.cancel_tool_reviews(cx);
            a.revoke_runners(cx);
            a.lock_codex(cx);
            a.lock_history(cx);
            a.lock_shares(cx)
        });
    }
}

fn refresh(view: &mut SettingsView, services: &Services, cx: &mut Context<SettingsView>) {
    let fresh = build_settings_snapshot(&gather(services, cx));
    view.update_state(cx, |state| carry(state, fresh));
}

fn refresh_window(services: &Services, cx: &mut App) {
    let Some(window) = cx.try_global::<SettingsWindow>().map(|open| open.window) else {
        return;
    };
    let services = services.clone();
    cx.defer(move |cx| {
        _ = window.update(cx, |view, _, cx| refresh(view, &services, cx));
    });
}

fn show_room(room: SettingsRoom, cx: &mut App) {
    let Some(window) = cx.try_global::<SettingsWindow>().map(|open| open.window) else {
        return;
    };
    cx.defer(move |cx| {
        _ = window.update(cx, |view, _, cx| {
            view.update_state(cx, |state| state.open(room))
        });
    });
}

pub fn refresh_settings_window(cx: &mut App) {
    if let Some(services) = cx
        .try_global::<SettingsWindow>()
        .map(|open| open.services.clone())
    {
        refresh_window(&services, cx);
    }
}

pub fn window_options(bounds: Bounds<Pixels>, title: gpui::SharedString) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.), px(16.))),
        }),
        #[cfg(target_os = "linux")]
        window_decorations: Some(gpui::WindowDecorations::Client),
        kind: WindowKind::Normal,
        window_background: WindowBackgroundAppearance::Transparent,
        is_resizable: true,
        is_minimizable: false,
        window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
        ..Default::default()
    }
}

pub fn close_settings_window(cx: &mut App) {
    let Some(open) = cx.try_global::<SettingsWindow>() else {
        return;
    };
    let window = open.window;
    cx.remove_global::<SettingsWindow>();
    log!("browser: ui2 settings closed");
    cx.defer(move |cx| {
        _ = window.update(cx, |_, window, _| window.remove_window());
        back_to_browser();
    });
}

thread_local! {
    static AFTER_CLOSE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

pub fn after_close(hand_back: fn()) {
    AFTER_CLOSE.set(Some(hand_back));
}

fn back_to_browser() {
    if let Some(hand_back) = AFTER_CLOSE.get() {
        hand_back();
    }
}

pub fn settings_room(cx: &App) -> Option<SettingsRoom> {
    let open = cx.try_global::<SettingsWindow>()?;
    Some(open.window.read(cx).ok()?.state().room)
}

pub struct SettingsTyping {
    pub text: String,
    pub composing: bool,
    pub results: Option<usize>,
}

pub fn settings_typing(cx: &App) -> Option<SettingsTyping> {
    let open = cx.try_global::<SettingsWindow>()?;
    let view = open.window.read(cx).ok()?;
    let state = view.state();
    Some(SettingsTyping {
        text: state.typed().to_owned(),
        composing: view.composing(cx),
        results: state.results().map(|found| found.len()),
    })
}

pub fn open_settings_window(services: Services, room: Option<SettingsRoom>, cx: &mut App) {
    if let Some(window) = cx.try_global::<SettingsWindow>().map(|open| open.window) {
        let services = cx.global::<SettingsWindow>().services.clone();
        let shown = window.update(cx, |view, window, cx| {
            window.activate_window();
            refresh(view, &services, cx);
            if let Some(room) = room {
                view.update_state(cx, |state| state.open(room));
                if room == SettingsRoom::About {
                    log!(
                        "browser: ui2 settings about {}",
                        view.state().version_line()
                    );
                }
            }
        });
        if shown.is_ok() {
            log!("browser: ui2 settings opened");
            return;
        }
        cx.remove_global::<SettingsWindow>();
    }
    let mut first = build_settings_snapshot(&gather(&services, cx));
    let room = room_to_open(room, services.app.kept_room());
    first.open(room);
    let about_line = (room == SettingsRoom::About).then(|| first.version_line());
    let connectors = cx.new(|cx| connectors::Manager::new(services.clone(), cx));
    let connectors_ref = connectors.downgrade();
    let vault = cx.new(|cx| vault::VaultView::new(services.clone(), cx));
    let timeline = cx.new(|cx| timeline::Timeline::new(services.clone(), cx));
    let vault_ref = vault.downgrade();
    let timeline_ref = timeline.downgrade();
    let shortcuts = cx.new(|cx| shortcuts::Editor::new(services.clone(), cx));
    let projects =
        cx.new(|cx| library::LibraryView::new(SettingsRoom::Projects, services.clone(), cx));
    let project_ref = projects.downgrade();
    let memories =
        cx.new(|cx| library::LibraryView::new(SettingsRoom::Memories, services.clone(), cx));
    let memories_ref = memories.downgrade();
    let devices = cx.new(|cx| devices::Devices::new(services.account.clone(), cx));
    let devices_ref = devices.downgrade();
    let developer = cx.new(|cx| developer::Developers::new(services.clone(), cx));
    let developer_ref = developer.downgrade();
    let channels = cx.new(|cx| peers::Channels::new(services.clone(), cx));
    let channels_ref = channels.downgrade();
    let languages = cx.new(languages::Languages::new);
    let blocker = cx.new(blocker::Blocker::new);
    let diagnostics = cx.new(diagnostics::Diagnostics::new);
    let diagnostics_ref = diagnostics.downgrade();
    let models = cx.new(panels::Models::new);
    let models_ref = models.downgrade();
    let host: Rc<dyn SettingsHost> = Rc::new(Glue {
        devices: devices.clone(),
        connectors: connectors.clone(),
        shortcuts: shortcuts.clone(),
        quick: cx.new(|cx| quick::Editor::new(services.clone(), cx)),
        vault: vault.clone(),
        library: [SettingsRoom::Capabilities, SettingsRoom::Routines]
            .into_iter()
            .map(|room| {
                (
                    room,
                    cx.new(|cx| library::LibraryView::new(room, services.clone(), cx)),
                )
            })
            .chain([
                (SettingsRoom::Projects, projects),
                (SettingsRoom::Memories, memories.clone()),
            ])
            .collect(),
        timeline: timeline.clone(),
        models: models.clone(),
        utilities: [
            SettingsRoom::Integration,
            SettingsRoom::SpacesProfiles,
            SettingsRoom::Usage,
            SettingsRoom::Permissions,
            SettingsRoom::Notifications,
            SettingsRoom::Mini,
        ]
        .into_iter()
        .map(|room| {
            (
                room,
                cx.new(|cx| utility::Utility::new(room, services.clone(), cx)),
            )
        })
        .collect(),
        developer: developer.clone(),
        channels: channels.clone(),
        languages: languages.clone(),
        blocker: blocker.clone(),
        diagnostics: diagnostics.clone(),
        services: services.clone(),
    });
    let display = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
        .and_then(|handle| {
            handle
                .update(cx, |_, window, cx| window.display(cx).map(|d| d.id()))
                .ok()
        })
        .flatten();
    let bounds = Bounds::centered(
        display,
        size(
            px(woven_ui::settings::WIDTH),
            px(woven_ui::settings::HEIGHT),
        ),
        cx,
    );
    let mut options = window_options(bounds, room.name().into());
    options.display_id = display;
    let watched = services.clone();
    let window = cx.open_window(options, move |window, cx| {
        woven_ui::probe::register(window, "settings", cx);
        cx.new(|cx: &mut Context<SettingsView>| {
            let live = watched.clone();
            if let Some(agents) = agents::global(cx) {
                cx.observe(&agents, move |view, _, cx| refresh(view, &live, cx))
                    .detach();
            }
            cx.observe_global::<Ui2Prefs>(|view, cx| {
                let prefs = ui2_prefs(cx);
                view.update_state(cx, |state| {
                    state.prefs.toolbar_passwords = prefs.toolbar_passwords;
                    state.prefs.toolbar_extensions = prefs.toolbar_extensions;
                    state.prefs.toolbar_downloads = prefs.toolbar_downloads;
                    state.prefs.toolbar_ask = prefs.toolbar_ask;
                });
            })
            .detach();
            let live = watched.clone();
            cx.observe_global::<account::Synced>(move |view, cx| refresh(view, &live, cx))
                .detach();
            let live = watched.clone();
            updates::observe_view(cx, move |view, cx| refresh(view, &live, cx)).detach();
            let live = watched.clone();
            cx.observe_global::<shell::AppAppearance>(move |view, cx| refresh(view, &live, cx))
                .detach();
            let kept = watched.app.clone();
            let kept_room = std::cell::Cell::new(None);
            let vault_window = vault.clone();
            let keys_window = shortcuts.clone();
            let devices_window = devices.clone();
            let blocker_window = blocker.clone();
            let models_window = models.clone();
            let memory_window = memories.clone();
            cx.observe_window_activation(window, move |view: &mut SettingsView, window, cx| {
                if window.is_window_active() && view.state().room == SettingsRoom::Blocker {
                    blocker_window.update(cx, |v, cx| v.reload(cx));
                }
                if !window.is_window_active() {
                    memory_window.update(cx, |v, cx| v.close_memory_forms(false, cx));
                    models_window.update(cx, |v, cx| {
                        v.reset_commands(cx);
                        v.close_portable(false, cx)
                    });
                    vault_window.update(cx, |v, cx| v.close(cx));
                    keys_window.update(cx, |v, cx| v.cancel(cx));
                    devices_window.update(cx, |v, cx| v.reset(cx));
                }
            })
            .detach();
            cx.observe(&cx.entity(), move |view: &mut SettingsView, _, cx| {
                let room = view.state().room;
                let previous = kept_room.replace(Some(room));
                if previous != Some(room) {
                    if previous == Some(SettingsRoom::Memories) {
                        memories.update(cx, |v, cx| v.close_memory_forms(true, cx));
                    }
                    if previous == Some(SettingsRoom::SyncAccount) {
                        devices.update(cx, |v, cx| v.reset(cx));
                    }
                    if previous == Some(SettingsRoom::Mcps) {
                        connectors.update(cx, |v, cx| v.reset(cx));
                    }
                    if previous == Some(SettingsRoom::Context) {
                        timeline.update(cx, |v, cx| v.close(cx));
                    }
                    if previous == Some(SettingsRoom::Vault) {
                        vault.update(cx, |v, cx| v.close(cx));
                    }
                    if previous == Some(SettingsRoom::Shortcuts) {
                        shortcuts.update(cx, |v, cx| v.cancel(cx));
                    }
                    if room == SettingsRoom::Providers
                        && let Some(a) = agents::global(cx)
                    {
                        a.update(cx, |a, _| a.refresh_runner_access());
                    }
                    if previous == Some(SettingsRoom::Providers) {
                        models.update(cx, |v, cx| v.leave(cx));
                    }
                    if previous == Some(SettingsRoom::Channels) {
                        channels.update(cx, |v, cx| v.reset(cx));
                    }
                    if previous == Some(SettingsRoom::BrowsingDev) {
                        developer.update(cx, |v, cx| v.reset(cx));
                    }
                    if previous == Some(SettingsRoom::Languages) {
                        languages.update(cx, |v, cx| v.reset(cx));
                    }
                    if room == SettingsRoom::Blocker {
                        blocker.update(cx, |v, cx| v.reset(cx));
                    }
                    if previous == Some(SettingsRoom::Diagnostics) {
                        diagnostics.update(cx, |v, cx| v.reset(cx));
                    }
                    kept.keep_room(room);
                }
            })
            .detach();
            cx.observe_window_appearance(window, |_, _, cx| cx.notify())
                .detach();
            window.on_window_should_close(cx, |_, cx| {
                cx.remove_global::<SettingsWindow>();
                log!("browser: ui2 settings closed");
                cx.defer(|_| back_to_browser());
                true
            });
            let view = SettingsView::new(host, first, cx);
            window.activate_window();
            window.focus(&view.focus_handle(cx), cx);
            view
        })
    });
    match window {
        Ok(window) => {
            cx.set_global(SettingsWindow {
                window,
                prompt: None,
                services,
                diagnostics: diagnostics_ref,
                developer: developer_ref,
                channels: channels_ref,
                models: models_ref,
                devices: devices_ref,
                connectors: connectors_ref,
                projects: project_ref,
                memories: memories_ref,
                vault: vault_ref,
                timeline: timeline_ref,
            });
            log!("browser: ui2 settings opened");
            if let Some(line) = about_line {
                log!("browser: ui2 settings about {line}");
            }
        }
        Err(error) => log!("browser: ui2 settings couldn't open: {error}"),
    }
}

#[cfg(test)]
mod tests;
