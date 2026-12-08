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
    AboutInfo, AddressPill, AppStarts, ArchiveAfter, Change, Choice, HookRow, LinkRule, ListedSite,
    NOT_RUN, Notify, PageZoom, Pref, Preferences, Profile, ProfilePrefs, Provider, ReleaseTrack,
    Request, SearchEngine, SettingsHost, SettingsRoom, SettingsState, SettingsView, Sidebar,
    SiteList, SiteLists, Startup,
};

use crate::account::{self, Status};
use crate::agents::{self, Agents, Client};
use crate::dialog::{self, Return};
use crate::link_rules::{self, Condition, Rule};
use crate::needs_you::Notify as Nudge;
use crate::shell::Command;
use crate::theme::Appearance as Look;
use crate::tokens::settings::{MIN_HEIGHT, MIN_WIDTH};
use crate::updates::{self, Action, Track};
use crate::user_settings;
use crate::{bc, bc_safe, build_info, daily_count, log, profile_dir, shell};

pub const ACTIVITY_SHOWN: usize = 50;

const PREFS_FILE: &str = "ui2-settings";

const ARCHIVE_SECONDS: [(ArchiveAfter, f64); 5] = [
    (ArchiveAfter::Hours12, 12. * 3600.),
    (ArchiveAfter::Hours24, 24. * 3600.),
    (ArchiveAfter::Days7, 7. * 24. * 3600.),
    (ArchiveAfter::Days30, 30. * 24. * 3600.),
    (ArchiveAfter::Never, -1.),
];

const ZOOM_FACTORS: [(PageZoom, f64); 11] = [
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
    fn open_tab(&self, url: &'static str, cx: &mut App);
    fn choose_downloads(&self, cx: &mut App);
    fn run(&self, command: Command, cx: &mut App);
    fn stage(&self, cx: &mut App);
    fn reset_shortcuts(&self, cx: &mut App);
    fn is_default_browser(&self) -> bool;
    fn make_default_browser(&self);
    fn front_space(&self, cx: &App) -> u64;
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
    pub hide_window_buttons: bool,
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
            hide_window_buttons: prefs.hide_window_buttons,
            hover_video_preview: prefs.hover_video_preview,
            thread_access: prefs.thread_access,
            effort: prefs.effort,
            private_threads: prefs.private_threads,
        }
    }
}

impl Global for Ui2Prefs {}

impl Ui2Prefs {
    pub fn to_text(&self) -> String {
        [
            ("surface", Choice::label(self.surface)),
            ("sidebar", self.sidebar.label()),
            ("address-pill", self.address_pill.label()),
            ("drag-to-split", on_off(self.drag_to_split)),
            ("show-full-url", on_off(self.show_full_url)),
            ("hide-window-buttons", on_off(self.hide_window_buttons)),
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
                "hide-window-buttons" => prefs.hide_window_buttons = value == "on",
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
    pub activity: Vec<ActivityEntry>,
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
            activity: Vec::new(),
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
    pub nightly: bool,
    pub automatic_updates: bool,
    pub is_default: bool,
    pub appearance: Look,
    pub ui2: Ui2Prefs,
    pub search_engine: Option<SearchEngine>,
    pub restore_windows: bool,
    pub warn_before_quitting: bool,
    pub ask_where_to_save: bool,
    pub archive_after: f64,
    pub unload_idle_tabs: bool,
    pub page_zoom: f64,
    pub warn_moving_profiles: bool,
    pub ad_blocking: bool,
    pub hide_cookie_notices: Option<bool>,
    pub clean_links: bool,
    pub notification_prompts: bool,
    pub link_previews: bool,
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
    pub link_rules: Vec<LinkRule>,
}

impl Default for Live {
    fn default() -> Self {
        let prefs = Preferences::default();
        Live {
            version: build_info::version().into(),
            engine: "".into(),
            nightly: false,
            automatic_updates: prefs.auto_update,
            is_default: false,
            appearance: Look::Automatic,
            ui2: Ui2Prefs::default(),
            search_engine: None,
            restore_windows: prefs.startup == Startup::Restore,
            warn_before_quitting: prefs.ask_before_quitting,
            ask_where_to_save: prefs.ask_where_to_save,
            archive_after: 12. * 3600.,
            unload_idle_tabs: prefs.unload_idle_tabs,
            page_zoom: 1.,
            warn_moving_profiles: prefs.ask_before_profile_move,
            ad_blocking: prefs.shield,
            hide_cookie_notices: prefs.hide_cookie_notices,
            clean_links: prefs.clean_links,
            notification_prompts: prefs.site_notifications,
            link_previews: prefs.link_peek,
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
            link_rules: Vec::new(),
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

pub fn search_choice(name: &str) -> Option<SearchEngine> {
    let name = name.to_lowercase();
    (SearchEngine::ALL.iter().copied()).find(|engine| {
        let first = engine.label().split_whitespace().next().unwrap_or_default();
        name.contains(&first.to_lowercase())
    })
}

pub fn engine_keyword(engines: &[(String, String)], engine: SearchEngine) -> Option<String> {
    (engines.iter())
        .find(|(_, name)| search_choice(name) == Some(engine))
        .map(|(keyword, _)| keyword.clone())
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
                agent_autofill: false,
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
    let agents = &live.agents;
    let ui2 = &live.ui2;
    let default_model = (agents.chosen_model.as_ref())
        .and_then(|chosen| agents.models.iter().position(|model| model.id == *chosen))
        .unwrap_or(0);
    state.prefs = Preferences {
        theme: theme_choice(live.appearance),
        surface: ui2.surface,
        search_engine: live.search_engine.unwrap_or(SearchEngine::DuckDuckGo),
        startup: match live.restore_windows {
            true => Startup::Restore,
            false => Startup::Fresh,
        },
        ask_before_quitting: live.warn_before_quitting,
        ask_where_to_save: live.ask_where_to_save,
        archive_after: archive_choice(live.archive_after),
        unload_idle_tabs: live.unload_idle_tabs,
        page_zoom: nearest(&ZOOM_FACTORS, live.page_zoom),
        ask_before_profile_move: live.warn_moving_profiles,
        shield: live.ad_blocking,
        hide_cookie_notices: live.hide_cookie_notices,
        clean_links: live.clean_links,
        site_notifications: live.notification_prompts,
        webrtc_public_interface_only: true,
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
        drag_to_split: ui2.drag_to_split,
        show_full_url: ui2.show_full_url,
        hide_window_buttons: ui2.hide_window_buttons,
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
    state.account = live.account.signed_in();
    state.link_rules = live.link_rules.clone();
    state
}

pub fn carry(state: &mut SettingsState, fresh: SettingsState) {
    let same_places = state.spaces() == fresh.spaces() && state.profiles() == fresh.profiles();
    if !same_places {
        let (room, filter) = (state.room, state.activity_filter);
        *state = fresh;
        state.room = room;
        state.activity_filter = filter;
        return;
    }
    state.prefs = fresh.prefs;
    state.providers = fresh.providers;
    state.models = fresh.models;
    state.grants = fresh.grants;
    state.hooks = fresh.hooks;
    state.activity = fresh.activity;
    state.is_default = fresh.is_default;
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
    WarnMovingProfiles,
    AdBlocking,
    HideCookieNotices,
    NotificationPrompts,
    LinkPreviews,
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
    Revoke { agent: Arc<str>, site: Arc<str> },
    Fence { profile: Arc<str>, site: Arc<str> },
    Unfence { profile: Arc<str>, site: Arc<str> },
    Unmark { profile: Arc<str>, site: Arc<str> },
    AddHook(agents::hooks::HookEvent, Arc<str>),
    RemoveHook(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Core(CoreSwitch, bool),
    ArchiveAfter(f64),
    PageZoom(f64),
    Appearance(i32),
    SearchEngine(Arc<str>, SearchEngine),
    Saving(Arc<str>, Saving, bool),
    Telemetry(Telemetry, bool),
    App(AppSwitch, bool),
    Ui2(Ui2Prefs),
    Agents(AgentEdit),
    AutomaticUpdates(bool),
    Follow(Track),
    CheckForUpdates,
    SignIn,
    MakeDefault,
    LinkRules(Vec<LinkRule>),
    Open(&'static str),
    Tab(&'static str),
    ChooseDownloads,
    Shell(Command),
    Stage,
    ResetShortcuts,
    Room(SettingsRoom),
    Connect(Option<Arc<str>>),
    CopyConfig,
    InstallCli,
    SignOut,
    RecoveryWords,
    DeleteAccount,
    Scope(Arc<str>),
    DeleteProfile(Arc<str>),
    Ungrant(Arc<str>, SiteList, Arc<str>),
    Kept(Pref),
    Close,
}

pub enum SettingsAction<'a> {
    Change(&'a Change, &'a SettingsState),
    Request(&'a Request),
}

pub const SITE_PERMISSIONS: &str = "chrome://settings/content";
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
        hide_window_buttons: p.hide_window_buttons,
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
        Pref::AskBeforeProfileMove => {
            core(CoreSwitch::WarnMovingProfiles, p.ask_before_profile_move)
        }
        Pref::Shield => core(CoreSwitch::AdBlocking, p.shield),
        Pref::HideCookieNotices => match p.hide_cookie_notices {
            Some(on) => core(CoreSwitch::HideCookieNotices, on),
            None => Effect::Kept(pref),
        },
        Pref::SiteNotifications => core(CoreSwitch::NotificationPrompts, p.site_notifications),
        Pref::LinkPeek => core(CoreSwitch::LinkPreviews, p.link_peek),
        Pref::Startup => core(CoreSwitch::RestoreWindows, p.startup == Startup::Restore),
        Pref::ArchiveAfter => Effect::ArchiveAfter(archive_seconds(p.archive_after)),
        Pref::PageZoom => Effect::PageZoom(zoom_factor(p.page_zoom)),
        Pref::Theme => Effect::Appearance(appearance_code(p.theme)),
        Pref::SearchEngine => Effect::SearchEngine(state.scope().name.clone(), p.search_engine),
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
        | Pref::HideWindowButtons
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
        Pref::CheckNow => Effect::CheckForUpdates,
        Pref::Website => Effect::Open(woven_ui::settings::WEBSITE),
        Pref::Source => Effect::Open(woven_ui::settings::SOURCE),
        Pref::PrivacyPolicy => Effect::Open(build_info::PRIVACY_POLICY),
        Pref::SitePermissions => Effect::Tab(SITE_PERMISSIONS),
        Pref::ClearData => Effect::Tab(CLEAR_DATA),
        Pref::ManagePasswords => Effect::Tab(PASSWORDS),
        Pref::ManagePasskeys => Effect::Tab(PASSKEYS),
        Pref::Licences => Effect::Tab(CREDITS),
        Pref::Downloads => Effect::ChooseDownloads,
        Pref::NewSpace => Effect::Shell(Command::NewSpace),
        Pref::NewProfile => Effect::Shell(Command::ChangeProfile(None)),
        Pref::Import => Effect::Shell(Command::Import),
        Pref::Export => Effect::Shell(Command::ExportSpace),
        Pref::RestoreBackup => Effect::Shell(Command::RestoreEarlierSidebar),
        Pref::ResetShortcuts => Effect::ResetShortcuts,
        Pref::AddProvider => Effect::Connect(None),
        Pref::DefaultModel => Effect::Connect(None),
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
        },
        SettingsAction::Request(request) => match request {
            Request::Pref(pref) => request_effect(*pref),
            Request::Provider(name) => Effect::Connect(Some(name.clone())),
            Request::DeleteProfile(name) => Effect::DeleteProfile(name.clone()),
            Request::Stage => Effect::Stage,
            Request::Close => Effect::Close,
        },
    }
}

pub fn merged_rules(mut rules: link_rules::Rules, shown: &[LinkRule]) -> link_rules::Rules {
    rules.rules.retain(|rule| !shown_rule(rule));
    rules.rules.extend(shown.iter().map(|rule| Rule {
        condition: Condition::Contains,
        text: rule.site.to_string(),
        space: rule.space,
    }));
    rules
}

fn shown_rule(rule: &Rule) -> bool {
    let special = rule.space == link_rules::FRONT || rule.space == link_rules::LITTLE;
    rule.condition == Condition::Contains && !special
}

pub fn shown_rules(rules: &link_rules::Rules) -> Vec<LinkRule> {
    (rules.rules.iter())
        .filter(|rule| shown_rule(rule))
        .map(|rule| LinkRule {
            site: rule.text.to_lowercase().into(),
            space: rule.space,
        })
        .collect()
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
    (profile_ids().into_iter())
        .find(|(_, each)| each == name)
        .map(|(id, _)| id)
}

fn search_engines(profile: u64) -> Vec<(String, String)> {
    (bc_safe::profile_search_engines(profile).lines())
        .filter_map(|line| line.split_once('\t'))
        .map(|(keyword, name)| (keyword.to_owned(), name.to_owned()))
        .collect()
}

fn live_search_engine(profile: u64) -> Option<SearchEngine> {
    let keyword = bc_safe::profile_search_engine(profile);
    let engines = search_engines(profile);
    let (_, name) = engines.iter().find(|(each, _)| *each == keyword)?;
    search_choice(name)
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

fn live_agents(cx: &App) -> LiveAgents {
    let Some(agents) = agents::global(cx) else {
        return LiveAgents::default();
    };
    let agents = agents.read(cx);
    let connected = |cli: Cli| agents.found(cli) == woven_agents::ready::Ready::SignedIn;
    let providers = (Cli::ALL.into_iter())
        .map(|cli| {
            use woven_agents::sign_in::Row;
            let (busy, status): (bool, Arc<str>) = match agents.sign_in_row(cli) {
                Row::Installing => (true, "Installing…".into()),
                Row::SigningIn => (true, "Signing in…".into()),
                Row::SigningOut => (true, "Signing out…".into()),
                Row::InstallFailed(msg) | Row::Failed(msg) => {
                    (false, msg.as_deref().unwrap_or("Couldn't connect").into())
                }
                Row::Idle | Row::Closed => (false, "".into()),
            };
            Provider {
                name: cli.name().into(),
                connected: connected(cli),
                busy,
                status,
                ..Provider::default()
            }
        })
        .chain(agents::accounts::offered().map(|wire| account_provider(&agents, wire)))
        .collect();
    let account_models = (agents.loop_accounts().iter()).flat_map(|account| {
        (account.models.iter()).map(|model| ModelChoice {
            provider: account.maker.as_ref().into(),
            id: model.id.as_str().into(),
            label: plain(&model.name),
        })
    });
    let models = (Cli::ALL.into_iter().filter(|cli| connected(*cli)))
        .flat_map(|cli| {
            (agents.task_listing(cli).listed.into_iter()).map(move |(id, label)| ModelChoice {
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
    let activity: Vec<ActivityEntry> = (agents.recent().take(ACTIVITY_SHOWN))
        .map(|entry| activity_entry(entry, &agents.agent_name(&entry.agent), now))
        .collect();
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
    let followed = updates::followed(cx).unwrap_or(updates::built(cx));
    Live {
        version: build_info::version().into(),
        engine: (build_info::ENGINE_VERSION.clone())
            .unwrap_or_default()
            .into(),
        nightly: followed == Track::Nightly,
        automatic_updates: updates::automatic(cx).unwrap_or(true),
        is_default: app.is_default_browser(),
        appearance: shell::app_appearance(cx),
        ui2: ui2_prefs(cx),
        search_engine: live_search_engine(front_profile),
        restore_windows: user_settings::get(|it| it.restore_windows),
        warn_before_quitting: user_settings::get(|it| it.warn_before_quitting),
        ask_where_to_save: user_settings::get(|it| it.ask_where_to_save),
        archive_after: user_settings::get(|it| it.archive_after),
        unload_idle_tabs: user_settings::get(|it| it.unload_idle_tabs),
        page_zoom: user_settings::get(|it| it.page_zoom),
        warn_moving_profiles: user_settings::get(|it| it.warn_moving_profiles),
        ad_blocking: user_settings::get(|it| it.ad_blocking),
        hide_cookie_notices: services.app.cookie_notices_hidden(),
        clean_links: app.switch(AppSwitch::CleanLinks, cx),
        notification_prompts: user_settings::get(|it| it.notification_prompts),
        link_previews: user_settings::get(|it| it.link_previews),
        crash_reports: (user_settings::get(|it| it.send_crash_reports)
            && !bc_safe::crash_reports_collector().is_empty()),
        daily_counts: daily_count::on(std::path::Path::new(&profile_dir())),
        pinned_in_number_keys: app.switch(AppSwitch::PinnedInNumberKeys, cx),
        last_tab_on_nine: app.switch(AppSwitch::LastTabOnNine, cx),
        sign_in_peek: app.switch(AppSwitch::SignInPeek, cx),
        account: LiveAccount {
            status: synced.status,
            email: synced.email.as_ref().into(),
            server: synced.server.as_ref().into(),
        },
        agents: live_agents(cx),
        profiles: (profiles.into_iter())
            .map(|(id, name)| {
                let (blocked, sensitive) = listed_for(&name, cx);
                LiveProfile {
                    name: name.into(),
                    blocked,
                    sensitive,
                    lists: site_lists(services, id),
                    save_passwords: offers_to_save(id, Saving::Passwords),
                    save_addresses: offers_to_save(id, Saving::Addresses),
                    save_payments: offers_to_save(id, Saving::Payments),
                }
            })
            .collect(),
        spaces,
        front_space,
        link_rules: shown_rules(&services.link_rules.rules()),
    }
}

fn set_core(switch: CoreSwitch, on: bool) {
    match switch {
        CoreSwitch::RestoreWindows => user_settings::change(|it| it.restore_windows = on),
        CoreSwitch::WarnBeforeQuitting => user_settings::change(|it| it.warn_before_quitting = on),
        CoreSwitch::AskWhereToSave => user_settings::change(|it| it.ask_where_to_save = on),
        CoreSwitch::UnloadIdleTabs => user_settings::change(|it| it.unload_idle_tabs = on),
        CoreSwitch::WarnMovingProfiles => user_settings::change(|it| it.warn_moving_profiles = on),
        CoreSwitch::AdBlocking => user_settings::change(|it| it.ad_blocking = on),
        CoreSwitch::HideCookieNotices => {}
        CoreSwitch::NotificationPrompts => user_settings::change(|it| it.notification_prompts = on),
        CoreSwitch::LinkPreviews => user_settings::change(|it| it.link_previews = on),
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
        Effect::Core(switch, on) => set_core(switch, on),
        Effect::ArchiveAfter(seconds) => user_settings::change(|it| it.archive_after = seconds),
        Effect::PageZoom(factor) => user_settings::change(|it| it.page_zoom = factor),
        Effect::Appearance(code) => {
            user_settings::change(|it| it.appearance = code);
            services.app.appearance_changed(cx);
        }
        Effect::SearchEngine(profile, engine) => {
            let sent = profile_id(&profile).and_then(|id| {
                let keyword = engine_keyword(&search_engines(id), engine)?;
                bc_safe::profile_set_search_engine(id, &keyword)
            });
            if sent.is_none() {
                log!("browser: ui2 settings {profile} has no {}", engine.label());
                refresh_window(services, cx);
            }
        }
        Effect::Saving(profile, saving, on) => {
            if let Some(id) = profile_id(&profile) {
                bc_safe::profile_set_offers_to_save(id, saving_code(saving), on);
            }
        }
        Effect::Telemetry(Telemetry::CrashReports, on) => {
            user_settings::change(|it| it.send_crash_reports = on)
        }
        Effect::Telemetry(Telemetry::DailyCount, on) => {
            let dir = profile_dir();
            if let Err(error) = daily_count::answer(std::path::Path::new(&dir), on) {
                log!("couldn't keep the daily count answer: {error}");
            }
        }
        Effect::App(which, on) => services.app.set_switch(which, on, cx),
        Effect::Ui2(prefs) => save_ui2_prefs(prefs, cx),
        Effect::Agents(edit) => edit_agents(edit, cx),
        Effect::AutomaticUpdates(on) => updates::set_automatic(on, cx),
        Effect::Follow(track) => updates::follow(track, cx),
        Effect::CheckForUpdates => updates::act(Action::Check, cx),
        Effect::SignIn => match account::synced(cx).status {
            Status::SignedOut => services.account.sign_in(),
            _ => sign_out(services, cx),
        },
        Effect::SignOut => sign_out(services, cx),
        Effect::RecoveryWords => copy_recovery_words(services, cx),
        Effect::DeleteAccount => delete_account(services, cx),
        Effect::MakeDefault => services.app.make_default_browser(),
        Effect::LinkRules(shown) => {
            let host = &services.link_rules;
            host.set_rules(&merged_rules(host.rules(), &shown));
        }
        Effect::Open(url) => open_url(url, cx),
        Effect::Tab(url) => services.app.open_tab(url, cx),
        Effect::ChooseDownloads => services.app.choose_downloads(cx),
        Effect::Shell(command) => services.app.run(command, cx),
        Effect::Stage => {
            close_settings_window(cx);
            services.app.stage(cx);
        }
        Effect::ResetShortcuts => services.app.reset_shortcuts(cx),
        Effect::Room(room) => show_room(room, cx),
        Effect::Connect(provider) => connect(provider, cx),
        Effect::CopyConfig => copy_config(cx),
        Effect::InstallCli => install_cli(cx),
        Effect::DeleteProfile(name) => match profile_id(&name) {
            Some(id) => services.app.run(Command::DeleteProfile(Some(id)), cx),
            None => log!("browser: ui2 settings: no profile named {name}"),
        },
        Effect::Scope(profile) => log!("browser: ui2 settings for profile {profile}"),
        Effect::Ungrant(profile, list, key) => {
            ungrant(services, &profile, list, &key, cx);
            refresh_window(services, cx);
        }
        Effect::Kept(_) => refresh_window(services, cx),
        Effect::Close => close_settings_window(cx),
    }
}

fn email(cx: &App) -> String {
    account::synced(cx).email.to_string()
}

fn sign_out(services: &Services, cx: &mut App) {
    let host = services.account.clone();
    dialog::ask_returning(
        None,
        format!("Sign out of {}?", email(cx)),
        "Sync stops on this device. What's here stays.".into(),
        "Sign Out",
        Return::Action,
        Box::new(move |_| host.sign_out()),
        cx,
    );
}

fn copy_recovery_words(services: &Services, cx: &mut App) {
    let host = services.account.clone();
    dialog::ask_returning(
        None,
        "Copy your recovery words?".into(),
        "Anyone who sees them can read what you sync, passwords too.".into(),
        "Copy",
        Return::Action,
        Box::new(move |cx| {
            let words = host.recovery_words();
            if !words.is_empty() {
                host.copy_secret(&words, account::WORDS_KEPT, cx);
                log!("browser: ui2 settings recovery words copied");
            }
        }),
        cx,
    );
}

fn delete_account(services: &Services, cx: &mut App) {
    let host = services.account.clone();
    dialog::ask_returning(
        None,
        format!("Delete the account {}?", email(cx)),
        "This deletes the account, its synced data and its devices. This browser keeps its \
         Spaces, bookmarks and passwords."
            .into(),
        "Delete Account",
        Return::Nothing,
        Box::new(move |_| host.delete_account()),
        cx,
    );
}

fn connect(provider: Option<Arc<str>>, cx: &mut App) {
    let Some(agents) = agents::global(cx) else {
        return;
    };
    let account = (agents::accounts::offered()).find(|wire| match &provider {
        Some(name) => wire.name() == &**name,
        None => false,
    });
    if let Some(wire) = account {
        return connect_account(wire, cx);
    }
    let disconnect = agents.update(cx, |agents, cx| {
        use woven_agents::sign_in::Row;
        let signed_in = |cli: &Cli| agents.found(*cli) == woven_agents::ready::Ready::SignedIn;
        let cli = (Cli::ALL.into_iter()).find(|cli| match &provider {
            Some(name) => cli.name() == &**name,
            None => !signed_in(cli),
        });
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
        dialog::ask_returning(
            None,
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
        Row::SignedIn => dialog::ask_returning(
            None,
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

fn install_cli(cx: &mut App) {
    let Some(agents) = agents::global(cx) else {
        return;
    };
    agents.update(cx, |agents, cx| {
        if !agents.is_connected(Client::Command) {
            agents.connect(Client::Command, cx);
        }
    });
}

struct Glue {
    services: Services,
}

impl SettingsHost for Glue {
    fn changed(&self, change: &Change, state: &SettingsState, cx: &mut App) {
        apply_settings_action(SettingsAction::Change(change, state), &self.services, cx);
    }

    fn request(&self, request: Request, cx: &mut App) {
        apply_settings_action(SettingsAction::Request(&request), &self.services, cx);
    }
}

struct SettingsWindow {
    window: WindowHandle<SettingsView>,
    services: Services,
}

impl Global for SettingsWindow {}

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
    let host: Rc<dyn SettingsHost> = Rc::new(Glue {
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
            cx.observe(&cx.entity(), move |view: &mut SettingsView, _, _| {
                let room = view.state().room;
                if kept_room.replace(Some(room)) != Some(room) {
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
            cx.set_global(SettingsWindow { window, services });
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
