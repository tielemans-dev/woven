use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, PathBuilder, Render, SharedString, Stateful, Subscription, Window,
    canvas, div, point, prelude::*, px, relative, rgba, svg,
};
use woven_agents::hooks::Event as HookEvent;
use woven_agents::tier::Tier;
use woven_primitives as wp;
use woven_primitives::prelude::{Key, Primitive};
use woven_primitives::text::{TextEvent, TextInput};
pub use woven_state::routing::Rule as LinkRule;
use woven_state::routing::{FRONT, LITTLE};

use crate::cell::line;
use crate::edge_sense::Slimming;
use crate::field::{Effort, ModelChoice};
use crate::glass;
use crate::icon::{Icon, icon};
use crate::model::{SiteGrant, SpaceSummary as Space, SurfaceStyle};
use crate::tokens::Theme;
use crate::view::theme_of;

mod controls;
pub use controls::{
    action, callout_surface, choice_bar, disclosure, group_surface, heading, list_surface,
    primary_action,
};

pub const WIDTH: f32 = 1040.;
pub const HEIGHT: f32 = 740.;
pub const CORNER: f32 = 24.;
pub const RAIL_WIDTH: f32 = 244.;
pub const RAIL_PAD_X: f32 = 12.;
pub const RAIL_PAD_Y: f32 = 16.;
pub const RAIL_GAP: f32 = 1.;
pub const TRAFFIC_ROOM: f32 = 34.;
pub const NAV_ITEM: f32 = 28.;
pub const NAV_TEXT: f32 = 12.8;
pub const CATEGORY_TEXT: f32 = 10.5;
pub const PANE_PAD_X: f32 = 40.;
pub const PANE_PAD_Y: f32 = 30.;
pub const PANE_GAP: f32 = 12.;
pub const SECTION_TOP: f32 = 16.;
pub const HEADING: f32 = 15.;
pub const HEADING_LINE: f32 = 20.;
pub const TITLE: f32 = 22.;
pub const GROUP_GAP: f32 = 4.;
pub const CARD_RADIUS: f32 = 12.;
pub const ROW: f32 = 44.;
pub const ROW_PAD: f32 = 8.;
pub const ROW_GAP: f32 = 16.;
pub const ROW_TITLE: f32 = 13.5;
pub const ROW_CUE: f32 = 12.;
pub const HAIR: f32 = 0.5;
pub const CONTROL: f32 = 30.;
pub const CONTROL_TEXT: f32 = 12.;
pub const DROPDOWN: f32 = 128.;
pub const SEGMENT: f32 = 24.;
pub const SWITCH_WIDTH: f32 = 36.;
pub const SWITCH_HEIGHT: f32 = 21.;
pub const KNOB: f32 = 16.;
pub const FILTER: f32 = 34.;
pub const TILE: f32 = 28.;
pub const MARK_TILE: f32 = 64.;
pub const MARK: f32 = 41.;
pub const MARK_STROKE: f32 = 0.055;
pub const MARK_GAP: f32 = 0.025;
pub const MARK_PAPER: u32 = 0xF5F6F8FF;
pub const MARK_INK: u32 = 0x161618FF;
pub const WEBSITE: &str = "wovenbrowser.com";
pub const SOURCE: &str = "github.com/tielemans-dev/woven";
pub const LICENSE: &str = "GPL-3.0-or-later";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    General,
    Agents,
    Features,
}

impl Category {
    pub const ALL: [Category; 3] = [Category::General, Category::Agents, Category::Features];

    pub fn name(self) -> &'static str {
        match self {
            Category::General => "General",
            Category::Agents => "Agent",
            Category::Features => "Features",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsRoom {
    General,
    Usage,
    SyncAccount,
    Notifications,
    PrivacyPasswords,
    Providers,
    Capabilities,
    Memories,
    Permissions,
    BrowsingDev,
    Vault,
    Context,
    Routines,
    Channels,
    Projects,
    Mini,
    Lasso,
    About,
    SpacesProfiles,
    Shortcuts,
    Threads,
    ActivityLog,
    LinkRouting,
    Integration,
    Mcps,
    Languages,
    Blocker,
    Diagnostics,
}

impl SettingsRoom {
    pub const ALL: [SettingsRoom; 28] = [
        Self::General,
        Self::Usage,
        Self::SyncAccount,
        Self::Notifications,
        Self::PrivacyPasswords,
        Self::Providers,
        Self::Capabilities,
        Self::Memories,
        Self::Permissions,
        Self::BrowsingDev,
        Self::Vault,
        Self::Context,
        Self::Routines,
        Self::Channels,
        Self::Projects,
        Self::Mini,
        Self::Lasso,
        Self::About,
        Self::SpacesProfiles,
        Self::Shortcuts,
        Self::Threads,
        Self::ActivityLog,
        Self::LinkRouting,
        Self::Integration,
        Self::Mcps,
        Self::Languages,
        Self::Blocker,
        Self::Diagnostics,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Usage => "usage",
            Self::SyncAccount => "sync-account",
            Self::Notifications => "notifications",
            Self::PrivacyPasswords => "privacy-passwords",
            Self::Providers => "providers",
            Self::Capabilities => "capabilities",
            Self::Integration => "integration",
            Self::Mcps => "mcps",
            Self::Memories => "memories",
            Self::Permissions => "permissions",
            Self::BrowsingDev => "browsing-dev",
            Self::Vault => "vault",
            Self::Context => "context-awareness",
            Self::Routines => "routines",
            Self::Channels => "channels",
            Self::Projects => "projects",
            Self::Mini => "mini-popup",
            Self::Lasso => "lasso",
            Self::About => "about",
            Self::SpacesProfiles => "spaces-profiles",
            Self::Shortcuts => "shortcuts",
            Self::Threads => "threads",
            Self::ActivityLog => "activity-log",
            Self::LinkRouting => "link-routing",
            Self::Languages => "languages",
            Self::Blocker => "content-blocker",
            Self::Diagnostics => "diagnostics",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Usage => "Usage",
            Self::SyncAccount => "Devices",
            Self::Notifications => "Notifications",
            Self::PrivacyPasswords => "Privacy",
            Self::Providers => "Models",
            Self::Capabilities => "Capabilities",
            Self::Integration => "Integration",
            Self::Mcps => "MCPs",
            Self::Memories => "Memories",
            Self::Permissions => "Permissions",
            Self::BrowsingDev => "Developers",
            Self::Vault => "Woven Vault",
            Self::Context => "Context Awareness",
            Self::Routines => "Routines",
            Self::Channels => "Channels",
            Self::Projects => "Projects",
            Self::Mini => "Mini popup",
            Self::Lasso => "Lasso",
            Self::About => "About Woven",
            Self::SpacesProfiles => "Spaces & Profiles",
            Self::Shortcuts => "Shortcuts",
            Self::Threads => "Task defaults",
            Self::ActivityLog => "Activity Log",
            Self::LinkRouting => "Link Routing",
            Self::Languages => "Languages",
            Self::Blocker => "Content blocker",
            Self::Diagnostics => "Diagnostics",
        }
    }

    pub fn category(self) -> Option<Category> {
        match self {
            Self::General => Some(Category::General),
            Self::Usage => Some(Category::General),
            Self::SyncAccount => Some(Category::General),
            Self::Notifications => Some(Category::General),
            Self::PrivacyPasswords => Some(Category::General),
            Self::Providers => Some(Category::Agents),
            Self::Capabilities => Some(Category::Agents),
            Self::Integration | Self::Mcps => None,
            Self::Memories => Some(Category::Agents),
            Self::Permissions => Some(Category::Agents),
            Self::BrowsingDev => Some(Category::Agents),
            Self::Vault => Some(Category::Features),
            Self::Context => Some(Category::Features),
            Self::Routines => Some(Category::Features),
            Self::Channels => Some(Category::Features),
            Self::Projects => Some(Category::Features),
            Self::Mini => Some(Category::Features),
            Self::Lasso => Some(Category::Features),
            Self::About => None,
            Self::SpacesProfiles => None,
            Self::Shortcuts => None,
            Self::Threads => None,
            Self::ActivityLog => None,
            Self::LinkRouting => None,
            Self::Languages => None,
            Self::Blocker => None,
            Self::Diagnostics => None,
        }
    }

    pub fn parent(self) -> Option<SettingsRoom> {
        match self {
            Self::General => None,
            Self::Usage => None,
            Self::SyncAccount => None,
            Self::Notifications => None,
            Self::PrivacyPasswords => None,
            Self::Providers => None,
            Self::Capabilities => None,
            Self::Integration | Self::Mcps => Some(Self::Capabilities),
            Self::Memories => None,
            Self::Permissions => None,
            Self::BrowsingDev => None,
            Self::Vault => None,
            Self::Context => None,
            Self::Routines => None,
            Self::Channels => None,
            Self::Projects => None,
            Self::Mini => None,
            Self::Lasso => None,
            Self::About => None,
            Self::SpacesProfiles => Some(Self::General),
            Self::Shortcuts => Some(Self::General),
            Self::Threads => Some(Self::Providers),
            Self::ActivityLog => Some(Self::Permissions),
            Self::LinkRouting => Some(Self::General),
            Self::Languages => Some(Self::General),
            Self::Blocker => Some(Self::PrivacyPasswords),
            Self::Diagnostics => Some(Self::General),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Settings,
            Self::Usage => Icon::Log,
            Self::SyncAccount => Icon::Sync,
            Self::Notifications => Icon::Bell,
            Self::PrivacyPasswords => Icon::Shield,
            Self::Providers => Icon::Agent,
            Self::Capabilities | Self::Integration | Self::Mcps => Icon::Puzzle,
            Self::Memories => Icon::History,
            Self::Permissions => Icon::Tune,
            Self::BrowsingDev => Icon::Keyboard,
            Self::Vault => Icon::Lock,
            Self::Context => Icon::EyeOff,
            Self::Routines => Icon::Reload,
            Self::Channels => Icon::Globe,
            Self::Projects => Icon::Folder,
            Self::Mini => Icon::Expand,
            Self::Lasso => Icon::Camera,
            Self::About => Icon::Info,
            Self::SpacesProfiles => Icon::Folder,
            Self::Shortcuts => Icon::Keyboard,
            Self::Threads => Icon::Agent,
            Self::ActivityLog => Icon::Log,
            Self::LinkRouting => Icon::Link,
            Self::Languages => Icon::Globe,
            Self::Blocker => Icon::Shield,
            Self::Diagnostics => Icon::Info,
        }
    }

    pub fn groups(self) -> &'static [&'static str] {
        match self {
            Self::General => &[
                "Appearance",
                "Browsing",
                "Tabs and sidebar",
                "Toolbar",
                "Default browser",
                "Downloads",
            ],
            Self::Usage => &[],
            Self::SyncAccount => &["Encrypted sync"],
            Self::Notifications => &["Tasks and websites"],
            Self::PrivacyPasswords => &["Privacy", "Site data"],
            Self::Providers => &[
                "Connected accounts",
                "Default model & external tools",
                STARTS,
            ],
            Self::Capabilities | Self::Integration | Self::Mcps => &[],
            Self::Memories => &[],
            Self::Permissions => &["Defaults", "Guardrails"],
            Self::BrowsingDev => &["Chrome & Navigation", "Developer Mode", HOOKS],
            Self::Vault => &["Passwords & Agents"],
            Self::Context => &[],
            Self::Routines => &[],
            Self::Channels => &[],
            Self::Projects => &[],
            Self::Mini => &[],
            Self::Lasso => &[],
            Self::About => &["Updates", "Links"],
            Self::SpacesProfiles => &[PROFILES, "Spaces", "Bring in, take out"],
            Self::Shortcuts => &[
                "Navigation & One Field",
                "Spaces & Tabs",
                "Peek & Splits",
                "Keys",
            ],
            Self::Threads => &["Defaults"],
            Self::ActivityLog => &["Activity"],
            Self::LinkRouting => &["Rules", "Links"],
            Self::Languages => &[],
            Self::Blocker => &[],
            Self::Diagnostics => &[],
        }
    }
    pub fn from_slug(slug: &str) -> Option<SettingsRoom> {
        Self::ALL.into_iter().find(|room| room.slug() == slug)
    }

    pub fn labels(self, group: &str) -> bool {
        !matches!(
            (self, group),
            (SettingsRoom::LinkRouting, "Rules")
                | (SettingsRoom::ActivityLog, _)
                | (SettingsRoom::SpacesProfiles, PROFILES)
        )
    }
}

const PROFILES: &str = "Profiles (cookies, logins & extensions)";
const STARTS: &str = "New tasks start at";
const HOOKS: &str = "Hooks";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AppStarts {
    pub claude_code: Option<Tier>,
    pub codex: Option<Tier>,
    pub other: Option<Tier>,
    pub command: Option<Tier>,
}

impl AppStarts {
    pub fn of(&self, pref: Pref) -> Option<Tier> {
        match pref {
            Pref::ClaudeCodeStarts => self.claude_code,
            Pref::CodexStarts => self.codex,
            Pref::OtherAppStarts => self.other,
            Pref::CommandStarts => self.command,
            _ => None,
        }
    }

    fn slot(&mut self, pref: Pref) -> Option<&mut Option<Tier>> {
        let slot = match pref {
            Pref::ClaudeCodeStarts => &mut self.claude_code,
            Pref::CodexStarts => &mut self.codex,
            Pref::OtherAppStarts => &mut self.other,
            Pref::CommandStarts => &mut self.command,
            _ => return None,
        };
        slot.is_some().then_some(slot)
    }
}

pub const LINK_ROUTING_INTRO: &str = "Route links clicked in other apps (Slack, Mail, Linear, Terminal) straight to the right Space.";

pub const NOT_RUN: &str = "Hasn't run yet";

pub const SELF_HOST_NOTE: &str = "Disconnect this device before changing servers. Keep your recovery words and server address somewhere safe.";

pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Navigation & One Field", "New Tab / One Field", "⌘ T"),
    ("Navigation & One Field", "Edit URL", "⌘ L"),
    ("Navigation & One Field", "Find on Page", "⌘ F"),
    ("Navigation & One Field", "Show or Hide the Sidebar", "⌘ S"),
    ("Navigation & One Field", "Search Tabs", "⇧ ⌘ A"),
    ("Spaces & Tabs", "Next Space", "⌥ ⌘ →"),
    ("Spaces & Tabs", "Previous Space", "⌥ ⌘ ←"),
    ("Spaces & Tabs", "Reopen Closed Tab", "⇧ ⌘ T"),
    ("Spaces & Tabs", "Close Tab", "⌘ W"),
    ("Peek & Splits", "Link Peek", "⇧ Click"),
    ("Peek & Splits", "Add a Split Pane", "⌃ +"),
    ("Peek & Splits", "Close the Split Pane", "⌃ ⇧ −"),
];

pub trait Choice: Copy + PartialEq + 'static {
    const ALL: &'static [Self];
    fn label(self) -> &'static str;

    fn index(self) -> usize {
        Self::ALL.iter().position(|&it| it == self).unwrap_or(0)
    }

    fn labels() -> Vec<Arc<str>> {
        Self::ALL.iter().map(|it| it.label().into()).collect()
    }
}

macro_rules! choice {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),+
        }

        impl Choice for $name {
            const ALL: &'static [Self] = &[$($name::$variant),+];

            fn label(self) -> &'static str {
                match self {
                    $($name::$variant => $label),+
                }
            }
        }
    };
}

macro_rules! labels {
    ($name:ty { $($variant:path => $label:literal),+ $(,)? }) => {
        impl Choice for $name {
            const ALL: &'static [Self] = &[$($variant),+];

            fn label(self) -> &'static str {
                match self {
                    $($variant => $label),+
                }
            }
        }
    };
}

choice!(Startup { Restore => "Bring back my windows", Fresh => "Start fresh" });
choice!(Appearance { System => "System", Light => "Light", Dark => "Dark" });
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchEngines {
    pub profile: u64,
    pub selected: Option<usize>,
    pub choices: Vec<(Arc<str>, Arc<str>)>,
}

impl SearchEngines {
    pub fn keyword(&self) -> Option<&Arc<str>> {
        self.choices.get(self.selected?).map(|(key, _)| key)
    }
}

choice!(CloseAgentTabs {
    M5 => "After 5 minutes",
    M10 => "After 10 minutes",
    M15 => "After 15 minutes",
    M30 => "After 30 minutes",
    H1 => "After 1 hour",
    H2 => "After 2 hours",
    Never => "Never",
});
choice!(ArchiveAfter {
    Hours12 => "After 12 hours",
    Hours24 => "After 24 hours",
    Days7 => "After 7 days",
    Days30 => "After 30 days",
    Never => "Never",
});
choice!(PageZoom {
    P25 => "25%",
    P33 => "33%",
    P50 => "50%",
    P67 => "67%",
    P75 => "75%",
    P80 => "80%",
    P90 => "90%",
    P100 => "100%",
    P110 => "110%",
    P125 => "125%",
    P150 => "150%",
    P175 => "175%",
    P200 => "200%",
    P250 => "250%",
    P300 => "300%",
    P400 => "400%",
    P500 => "500%",
});
choice!(ReleaseTrack { Official => "Official", Nightly => "Nightly" });
choice!(TaskOrder { Recent => "Recent activity", Created => "Date created", Unread => "Unread first" });
choice!(TaskDensity { Compact => "Compact", Standard => "Standard", Preview => "Two lines" });
impl Default for TaskOrder {
    fn default() -> Self {
        Self::Recent
    }
}
impl Default for TaskDensity {
    fn default() -> Self {
        Self::Standard
    }
}
choice!(TabLayout { Vertical => "Vertical", Horizontal => "Horizontal" });
choice!(TabEdge { First => "Top", Last => "Bottom" });
choice!(TabCycle { Recent => "Recently used", Order => "Tab order" });
choice!(StartMode { Search => "Search", Ask => "Ask" });
choice!(SectionOrder {
    PinsFirst => "Pins, Tasks, Tabs",
    TabsLast => "Tasks, Pins, Tabs",
    TasksLast => "Pins, Tabs, Tasks",
    TabsFirst => "Tabs, Pins, Tasks",
    PinsLast => "Tasks, Tabs, Pins",
    TasksMiddle => "Tabs, Tasks, Pins",
});
impl Default for SectionOrder {
    fn default() -> Self {
        Self::PinsFirst
    }
}
choice!(Sidebar { AutoHide => "Auto-hide", Pinned => "Pinned" });
choice!(AddressPill { Smart => "Smart", Minimal => "Minimal" });
choice!(Notify { Always => "Always", NeedsMe => "When I’m away from the task", Never => "Never" });
choice!(ActivityFilter { All => "All events", Actions => "Allowed", Refused => "Refused" });

labels!(SurfaceStyle { SurfaceStyle::Glass => "Glass", SurfaceStyle::Solid => "Solid" });
labels!(Tier { Tier::Look => "Look", Tier::Work => "Work", Tier::Full => "Full" });
impl Choice for Effort {
    const ALL: &'static [Self] = &Self::PREFERENCES;
    fn label(self) -> &'static str {
        Effort::label(self)
    }
}

impl Sidebar {
    pub fn slimming(self) -> Slimming {
        match self {
            Sidebar::AutoHide => Slimming::Automatic,
            Sidebar::Pinned => Slimming::AlwaysRail,
        }
    }
}

impl ActivityFilter {
    pub fn keeps(self, row: &ActivityRow) -> bool {
        match self {
            ActivityFilter::All => true,
            ActivityFilter::Actions => !row.refused,
            ActivityFilter::Refused => row.refused,
        }
    }
}

pub const ACTIVITY_PAGE: usize = 50;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityRow {
    pub id: u64,
    pub task: Option<Arc<str>>,
    pub agent: Arc<str>,
    pub origin: Arc<str>,
    pub action: Arc<str>,
    pub refused: bool,
    pub failed: bool,
    pub tier: Option<Tier>,
    pub grant: Option<(Arc<str>, bool)>,
    pub held: bool,
    pub when: Arc<str>,
    pub time: Arc<str>,
}

impl ActivityRow {
    pub fn decision(&self) -> &'static str {
        match self.refused {
            true => "Refused",
            false => "Allowed",
        }
    }

    pub fn result(&self) -> &'static str {
        match (self.refused, self.failed) {
            (true, _) => "Not done",
            (false, true) => "Failed",
            (false, false) => "Done",
        }
    }

    pub fn access(&self) -> &'static str {
        self.tier.map_or("Not recorded", Tier::label)
    }

    pub fn site_rule(&self) -> &'static str {
        match (self.origin.is_empty(), &self.grant) {
            (true, _) => "No site",
            (false, Some((_, true))) => "Always allowed on this site",
            (false, Some((_, false))) => "Never on this site",
            (false, None) => "Asks as usual",
        }
    }

    pub fn site(&self) -> &str {
        match self.origin.is_empty() {
            true => "No site",
            false => &self.origin,
        }
    }

    pub fn title(&self) -> String {
        match self.origin.is_empty() {
            true => self.action.to_string(),
            false => format!("{} · {}", self.origin, self.action),
        }
    }

    pub fn cue(&self) -> String {
        match (self.refused, self.failed) {
            (false, true) => format!("{} · Allowed · Failed", self.agent),
            _ => format!("{} · {}", self.agent, self.decision()),
        }
    }

    pub fn details(&self) -> [(&'static str, String); 8] {
        [
            ("Time", self.time.to_string()),
            ("Agent", self.agent.to_string()),
            ("Site", self.site().to_string()),
            ("Action", self.action.to_string()),
            ("Decision", self.decision().to_string()),
            ("Result", self.result().to_string()),
            ("Access level", self.access().to_string()),
            ("Site permission", self.site_rule().to_string()),
        ]
    }

    pub fn matches(&self, query: &str) -> bool {
        let haystack = format!(
            "{} {} {} {} {} {}",
            self.agent,
            self.origin,
            self.action,
            self.decision(),
            self.result(),
            self.access()
        )
        .to_lowercase();
        let query = query.to_lowercase();
        query.split_whitespace().all(|word| haystack.contains(word))
    }

    pub fn line(&self) -> String {
        let mut line = format!("{} | {}", self.time, self.agent);
        for (_, value) in &self.details()[2..] {
            line.push_str(" | ");
            line.push_str(value);
        }
        line
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityLog {
    pub profile_id: u64,
    pub profile: Arc<str>,
    pub rows: Vec<ActivityRow>,
}

#[derive(Clone, PartialEq)]
pub struct ActivityExport {
    pub profile_id: u64,
    pub profile: Arc<str>,
    pub scope: String,
    pub rows: Vec<ActivityRow>,
}

impl std::fmt::Debug for ActivityExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ActivityExport({} rows)", self.rows.len())
    }
}

impl ActivityExport {
    pub fn text(&self, exported: &str) -> String {
        let mut text = format!(
            "Woven activity\nProfile: {}\nScope: {}\nEntries: {}\nExported: {exported}\n\n",
            self.profile,
            self.scope,
            self.rows.len()
        );
        text.push_str(
            "Time | Agent | Site | Action | Decision | Result | Access level | Site permission\n",
        );
        for row in &self.rows {
            text.push_str(&row.line());
            text.push('\n');
        }
        text
    }
}

#[derive(Clone, PartialEq)]
pub struct ActivityClear {
    pub profile_id: u64,
    pub profile: Arc<str>,
    pub scope: String,
    pub ids: Vec<u64>,
    pub kept: usize,
}

impl std::fmt::Debug for ActivityClear {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ActivityClear({} rows, {} kept)",
            self.ids.len(),
            self.kept
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ActivityConfirm {
    Clear(ActivityClear),
    Export(ActivityExport),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Switch(bool),
    Unavailable,
    Choice(Vec<Arc<str>>, usize),
    Value(Arc<str>),
    Button(&'static str),
    Buttons(Vec<(&'static str, Pref)>),
    Add,
}

macro_rules! prefs {
    ($($pref:ident => ($room:ident, $group:expr, $label:literal, $cue:literal, $terms:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Pref {
            $($pref),+
        }

        impl Pref {
            pub const ALL: &'static [Pref] = &[$(Pref::$pref),+];

            fn info(self) -> (SettingsRoom, &'static str, &'static str, &'static str, &'static str) {
                match self {
                    $(Pref::$pref => (SettingsRoom::$room, $group, $label, $cue, $terms)),+
                }
            }
        }
    };
}

prefs! {
    TabLayout => (General, "Tabs and sidebar", "Tab layout", "Show open tabs in the sidebar or across the top of the window.", "horizontal vertical strip"),
    SectionOrder => (General, "Tabs and sidebar", "Sidebar order", "Arrange the sections under Favorites.", "tasks tabs pins reorder"),
    ShowFavorites => (General, "Tabs and sidebar", "Show Favorites", "Sites you keep across all Spaces in this profile.", "favorites sidebar"),
    ShowTasks => (General, "Tabs and sidebar", "Show tasks", "Recent work in the sidebar.", "threads chats sidebar"),
    StartMode => (General, "Tabs and sidebar", "New tab", "Choose what opens in a new tab. Private windows always start in Search.", "ask default new tab"),
    SharedAsk => (General, "Tabs and sidebar", "Share one Ask thread across tabs", "Keep a separate conversation for each profile. Choose the pages to include in each message.", "ask chat conversation per tab"),
    ShrinkTabs => (General, "Tabs and sidebar", "Shrink tabs to fit", "Keep more tabs visible across the top. Scroll when only the icons fit.", "overflow horizontal"),
    TabPreview => (General, "Tabs and sidebar", "Show the tab switcher", "Hold Control as you press Tab to preview the list.", "ctrl tab switcher preview"),
    ToolbarPasswords => (General, "Toolbar", "Vault", "Open passwords and saved items from the toolbar.", "passwords vault credential"),
    ToolbarExtensions => (General, "Toolbar", "Extensions", "Show the extensions shortcut next to the address.", "chrome addons shortcuts"),
    ToolbarDownloads => (General, "Toolbar", "Downloads", "Keep a shortcut to your downloads in the toolbar.", "files downloads"),
    ToolbarAsk => (General, "Toolbar", "Ask Woven", "Ask about the page from the toolbar.", "chat composer"),
    ResetToolbar => (General, "Toolbar", "Restore toolbar defaults", "Restore the four optional shortcuts across all windows.", "restore reset shortcuts downloads extensions vault ask"),
    TabCycle => (General, "Tabs and sidebar", "Cycle tabs by", "Choose the order for Control-Tab and Control-Shift-Tab.", "ctrl tab order recently used switcher"),
    TabEdge => (General, "Tabs and sidebar", "Open new tabs on", "Choose where a new tab appears in this Space.", "position start end top bottom left right"),
    ShowPins => (General, "Tabs and sidebar", "Show pinned tabs", "Keep pins and folders for the current Space in the sidebar.", "pin tabs folders"),
    TaskOrder => (General, "Tabs and sidebar", "Order tasks by", "Tasks that need you come first. Pinned tasks stay together.", "activity created recent sorting tasks"),
    TaskDensity => (General, "Tabs and sidebar", "Task rows", "Show a single title, a compact list, or two lines with the latest activity.", "task density two lines preview"),
    Surface => (General, "Appearance", "Surface style", "Liquid Glass or crisp solid for the bars, menus and panels that float over the page.", "glass solid translucent material look"),
    Theme => (General, "Appearance", "Theme", "Match the system appearance or choose Light or Dark.", "appearance dark light mode look"),
    PageTint => (General, "Appearance", "Match tab bar color to the page", "Use a hint of the active page’s background in the sidebar and horizontal tabs. Private windows keep their own colors.", "tint theme site colour"),
    DefaultBrowser => (General, "Default browser", "Default browser", "External links open in your active Space or via Link Routing rules.", "make default"),
    ManageSearchEngines => (General, "Default browser", "Manage search engines", "Edit custom engines and site shortcuts for this profile.", "engine site search custom keyword"),
    SearchEngine => (General, "Default browser", "Search engine", "What the One Field searches with when you type words.", "search with"),
    Startup => (General, "Browsing", "When Woven opens", "Bring back your windows and tabs, or start with one clean window.", "startup restore windows launch"),
    RestorePinnedUrls => (General, "Browsing", "Always restore pinned tabs", "Pinned tabs only: on a launch each one returns to the page it was pinned at. Favorites stay where you left them.", "pinned home launch startup reset url restore"),
    AskBeforeQuitting => (General, "Browsing", "Ask before quitting", "Confirm before the quit shortcut closes every window.", "quit"),
    PageZoom => (General, "Browsing", "Page zoom", "Default size for every page; sites you zoom keep their own.", "size scale"),
    ZoomedSites => (General, "Browsing", "Zoomed sites", "", "zoom size scale reset grants"),
    AutoPictureInPicture => (General, "Browsing", "Picture in Picture when you switch tabs", "A playing video or call can float over your work when you leave its tab. Off keeps it in its tab; Picture in Picture buttons still work.", "pip mini player video call float automatic auto picture-in-picture"),
    UnloadIdleTabs => (General, "Browsing", "Unload tabs you haven't looked at", "Frees memory and battery; a tab reloads when you come back to it.", "memory battery sleep"),
    Downloads => (General, "Downloads", "Save downloads to", "Where finished downloads land.", "folder"),
    AskWhereToSave => (General, "Downloads", "Ask where to save each file", "Pick a folder every time instead of saving straight away.", "download"),
    NewProfile => (SpacesProfiles, PROFILES, "New profile", "Create a separate profile and move this Space to it.", "create add logins cookies"),
    AskBeforeProfileMove => (SpacesProfiles, PROFILES, "Ask before moving a tab or Space to another profile", "Pages reload without the original cookies or sign-ins.", "logins cookies"),
    CloseAgentTabs => (General, "Tabs and sidebar", "Close idle agent tabs", "Only background tabs created by agents. Working, visible, handed and pinned tabs stay open.", "auto cleanup inactive task browser"),
    ArchiveAfter => (SpacesProfiles, "Spaces", "Archive inactive tabs", "Automatically archive open tabs after inactivity; pinned tabs stay forever.", "close history today"),
    NewSpace => (SpacesProfiles, "Spaces", "New Space", "Its own tabs, pinned tabs and theme colour, on any profile.", "create add"),
    Import => (SpacesProfiles, "Bring in, take out", "Import from another browser", "Bookmarks, history and passwords from Chrome, Safari or Firefox.", "chrome safari firefox bookmarks"),
    Export => (SpacesProfiles, "Bring in, take out", "Export Spaces as Markdown", "A plain-text copy of every Space and its pinned tabs.", "backup"),
    RestoreBackup => (SpacesProfiles, "Bring in, take out", "Restore earlier Spaces", "Bring back the sidebar from an automatic backup.", "backup undo"),
    Shield => (PrivacyPasswords, "Privacy", "Block ads and trackers", "Strict tracking protection on every site.", "adblock content blocker fingerprint"),
    HideCookieNotices => (PrivacyPasswords, "Privacy", "Hide cookie notices", "uBlock Origin's own cookie-notice lists. Sites that show ads show their notices too.", "cookie banners consent gdpr annoyances"),
    ShieldExceptions => (PrivacyPasswords, "Privacy", "Sites that show ads", "Sites where blocking is off.", "allow exceptions"),
    MyFilters => (PrivacyPasswords, "Privacy", "My filters", "Your own blocking rules.", "lists rules"),
    RelayCalls => (PrivacyPasswords, "Privacy", "Block direct UDP for WebRTC calls", "WebRTC uses only the public interface by default. Woven already blocks direct UDP behind a proxy. Some calls may fail with this on.", "webrtc relay ip leak local address"),
    CleanLinks => (PrivacyPasswords, "Privacy", "Copy links without tracking", "Strips tracking parameters when you copy a link.", "utm clean url"),
    CrashReports => (PrivacyPasswords, "Privacy", "Send anonymous crash reports", "Opt-in EU diagnostics. Off by default.", "sentry eu telemetry diagnostics"),
    DailyCounts => (PrivacyPasswords, "Privacy", "Send an anonymous daily ping", "One count a day and nothing you browse. Off by default.", "usage count telemetry analytics"),
    PrivacyPolicy => (PrivacyPasswords, "Privacy", "Privacy policy", "What Woven's services keep, and for how long.", "services"),
    SiteNotifications => (Notifications, "Tasks and websites", "Let sites ask to send notifications", "Off quiets every prompt; sites you already allowed keep working.", "push"),
    SitePermissions => (PrivacyPasswords, "Site data", "What sites may do", "Camera, microphone, location and more, site by site.", "camera microphone location permissions"),
    AppOpens => (PrivacyPasswords, "Site data", "Apps sites may open", "", "external protocol launch always allow grants"),
    SiteStorage => (PrivacyPasswords, "Site data", "Storage by site", "Review each site’s cookies and disk usage on this device before deleting data.", "clear delete usage storage domain"),
    ClearData => (PrivacyPasswords, "Site data", "Browsing data", "Review local history, cookies and cache by time range. Your Woven memories and vault are separate.", "clear history cookies cache"),
    ProfileScope => (Vault, "Passwords & Agents", "Settings below are for", "Passwords and autofill belong to a profile.", "profile scope"),
    ManagePasswords => (Vault, "Passwords & Agents", "Password manager", "Saved logins for this profile.", "logins vault"),
    AgentAutofill => (Vault, "Passwords & Agents", "Let agents sign in with saved passwords", "Off by default. Woven fills and submits the sign-in itself; an agent never sees the password, the account or a code.", "agent sign in fill autofill vault logins"),
    SignInOnePassword => (Vault, "Passwords & Agents", "Let agents sign in with 1Password", "Off by default. With no saved password, Woven asks the 1Password app's op tool for the site's one login; 1Password may ask for Touch ID.", "agent sign in 1password op vault password manager"),
    SignInBitwarden => (Vault, "Passwords & Agents", "Let agents sign in with Bitwarden", "Off by default. With no saved password, Woven asks Bitwarden's bw tool for the site's one login.", "agent sign in bitwarden bw vaultwarden vault password manager"),
    BitwardenUnlock => (Vault, "Passwords & Agents", "Bitwarden master password", "Kept in your Keychain so Woven can unlock Bitwarden for a sign-in. Agents never see it.", "agent sign in bitwarden unlock master password keychain"),
    SavePasswords => (Vault, "Passwords & Agents", "Offer to save passwords", "Ask after you sign in to a site.", "logins keychain"),
    ManagePasskeys => (Vault, "Passwords & Agents", "Passkeys", "Sign in with Touch ID instead of a password.", "webauthn"),
    SaveAddresses => (Vault, "Passwords & Agents", "Save and fill addresses", "Fill shipping and contact forms for you.", "autofill"),
    SavePayments => (Vault, "Passwords & Agents", "Save and fill payment methods", "Fill card forms for you. Off by default.", "autofill cards"),
    PinnedInNumberKeys => (Shortcuts, "Keys", "Include Favorites in tab shortcuts 1–8", "Number keys count your Favorites first.", "favorites number keys"),
    LastTabOnNine => (Shortcuts, "Keys", "Use 9 for the last tab", "Otherwise the shortcut selects the ninth tab.", "ninth"),
    ResetShortcuts => (Shortcuts, "Keys", "Reset all shortcuts", "Put every key back to Woven's defaults.", "keys hotkeys keyboard defaults"),
    Account => (SyncAccount, "Encrypted sync", "Sync identity", "Disconnect this device and keep your local data.", "sign out email"),
    Sync => (SyncAccount, "Encrypted sync", "Sync this device", "Spaces, tabs and passwords, end-to-end encrypted.", "end to end encrypted"),
    SyncServer => (SyncAccount, "Encrypted sync", "Server", "Use your own self-hosted sync server.", "self-host"),
    Devices => (SyncAccount, "Encrypted sync", "Devices", "Pair another device.", "pair"),
    RecoveryWords => (SyncAccount, "Encrypted sync", "Recovery words", "The only way back into your synced data on a new device.", "key"),
    DeleteAccount => (SyncAccount, "Encrypted sync", "Delete account", "Removes synced data and devices; this browser keeps everything.", "remove"),
    AddProvider => (Providers, "Connected accounts", "Add provider…", "", "connect claude codex model"),
    DefaultModel => (Providers, "Default model & external tools", "Default model", "Pick any model across connected providers.", "provider model"),
    Mcp => (Providers, "Default model & external tools", "Let apps connect over MCP", "Outside MCP clients can work in your Agent Spaces.", "server other apps"),
    McpAccess => (Providers, "Default model & external tools", "Default access for apps", "Where an app's new tasks start until you pick its own below.", "look work full tier permission"),
    CopyConfig => (Providers, "Default model & external tools", "Local MCP server & CLI", "Connect Claude Code, Codex, or custom MCP clients to Woven.", "copy json config cli command line install"),
    InstallCli => (Providers, "Default model & external tools", "Woven CLI", "Drive Woven from your terminal.", "command line install"),
    ClaudeCodeStarts => (Providers, STARTS, "Claude Code", "Over MCP. A task's chip changes only that task.", "mcp app level tier access start session"),
    CodexStarts => (Providers, STARTS, "Codex", "Over MCP. A task's chip changes only that task.", "mcp app level tier access start session"),
    OtherAppStarts => (Providers, STARTS, "Another MCP app", "Over MCP. A task's chip changes only that task.", "mcp app level tier access start session"),
    CommandStarts => (Providers, STARTS, "Woven command", "Shared by every program that runs it in a terminal.", "cli terminal command level tier access start session"),
    Threads => (Threads, "Defaults", "Enable tasks", "Use Ask with a model or command you connect in Models. Access for external apps stays separate.", "assistant threads tasks"),
    ThreadAccess => (Permissions, "Defaults", "Default access mode", "How much a new thread may do before it asks you.", "look work full tier level"),
    ReasoningEffort => (Threads, "Defaults", "Reasoning effort", "Used when a model supports this level. Otherwise it uses its own default.", "thinking"),
    PrivateThreads => (Threads, "Defaults", "Allow Private Ask", "Confirm each conversation before typing. No tabs, tools or memories are shared. Turning this off clears open private conversations.", "incognito private windows private threads"),
    SeeTabs => (Permissions, "Defaults", "Let threads see your open tabs", "Titles and addresses only, so a thread can pick the right tab.", "titles"),
    NotifyMe => (Notifications, "Tasks and websites", "Notify me", "Away keeps alerts quiet in the focused task or its Space.", "notifications alert"),
    PageTools => (Permissions, "Guardrails", "Use the tools a page offers", "Some sites describe their own actions to agents. Your access level still decides each one, and Look only uses none.", "webmcp model context site page tools"),
    Blocked => (Permissions, "Guardrails", "Blocked sites", "", "fence bank off limits"),
    AddBlocked => (Permissions, "Guardrails", "Block a site…", "", "fence bank off limits add"),
    Grants => (Permissions, "Guardrails", "Remembered site permissions", "", "grants revoke allowed"),
    Hooks => (BrowsingDev, HOOKS, "Run a command on agent events", "Gets WOVEN_EVENT, WOVEN_AGENT and WOVEN_TITLE, and the same as JSON on stdin; never a page's address. Agents can't see or change hooks.", "hooks command script shell notify event"),
    AddHook => (BrowsingDev, HOOKS, "Add hook…", "", "hooks command script shell add"),
    LinkPeek => (BrowsingDev, "Chrome & Navigation", "Link Peek (⇧Click)", "Preview links in an overlay card without losing your place.", "preview shift click"),
    DragToSplit => (BrowsingDev, "Chrome & Navigation", "Split View", "Drag a tab past the sidebar to open it side by side.", "side by side"),
    AddressPill => (BrowsingDev, "Chrome & Navigation", "Toolbar details", "Smart shows the page title next to the domain. Minimal shows the domain alone.", "url smart minimal top tuck notch"),
    ShowCaptureMenu => (General, "Browsing", "Show capture commands in File", "Hide these menu items and keep using shortcuts to capture a page or a selection.", "capture screenshot save image copy full page visible portion"),
    ShowFullUrl => (BrowsingDev, "Chrome & Navigation", "Show full URL", "Show the complete address in the toolbar.", "address path link host domain"),
    HoverVideoPreview => (BrowsingDev, "Chrome & Navigation", "Hover video preview", "Shows a live video preview when hovering the sidebar media player.", "media player mini video card playing"),
    HideWindowButtons => (BrowsingDev, "Chrome & Navigation", "Hide window buttons", "Removes close, minimize and maximize from the sidebar.", "window decorations close minimize maximize tiling"),
    Sidebar => (BrowsingDev, "Chrome & Navigation", "Sidebar", "Auto-hide slims the floating rail on busy pages; Pinned keeps it open.", "auto hide pinned rail slim"),
    EngineSites => (BrowsingDev, "Chrome & Navigation", "Safari's engine sites", "", "webkit system engine playback grants"),
    DeveloperMode => (BrowsingDev, "Developer Mode", "Show localhost toolbar actions", "Quick DevTools, clear cache, and copy URL on localhost.", "dev tools local"),
    DeveloperSites => (BrowsingDev, "Developer Mode", "Developer Mode sites", "", "dev tools localhost grants"),
    AddLinkRule => (LinkRouting, "Rules", "Add routing rule…", "", "route site space profile"),
    LinksFromApps => (LinkRouting, "Links", "Links from other apps open in", "The first matching rule above takes precedence.", "default space little window"),
    SignInPeek => (LinkRouting, "Links", "Open sign-in pop-ups in Peek", "They close themselves once you're signed in.", "oauth login"),
    ReleaseTrack => (About, "Updates", "Release channel", "Switch between stable Official releases and daily Nightly builds.", "nightly official release track"),
    AutoUpdate => (About, "Updates", "Automatic updates", "Download and install updates in the background.", "check background"),
    CheckNow => (About, "Updates", "Check for updates", "", "version"),
    Website => (About, "Links", "Website", "", "home page"),
    Source => (About, "Links", "Source & License", "", "code github gpl license"),
    Licences => (About, "Links", "Open-source licences", "Credits for Chromium and every library Woven uses.", "gpl license credits"),
}

impl Pref {
    pub fn room(self) -> SettingsRoom {
        self.info().0
    }

    pub fn group(self) -> &'static str {
        self.info().1
    }

    pub fn label(self) -> &'static str {
        self.info().2
    }

    pub fn cue(self) -> Option<&'static str> {
        Some(self.info().3).filter(|cue| !cue.is_empty())
    }

    pub fn profile_scoped(self) -> bool {
        matches!(
            self,
            Pref::SavePasswords
                | Pref::SaveAddresses
                | Pref::SavePayments
                | Pref::AgentAutofill
                | Pref::SignInOnePassword
                | Pref::SignInBitwarden
        )
    }

    pub fn segmented(self) -> bool {
        matches!(
            self,
            Pref::Theme
                | Pref::Surface
                | Pref::ReleaseTrack
                | Pref::Sidebar
                | Pref::AddressPill
                | Pref::TabLayout
                | Pref::StartMode
        )
    }

    fn in_panel(self) -> bool {
        self.room() == SettingsRoom::SyncAccount
            || matches!(
                self,
                Pref::AddProvider | Pref::DefaultModel | Pref::ResetShortcuts
            )
    }

    pub fn matches(self, query: &str) -> bool {
        let (room, group, label, cue, terms) = self.info();
        let haystack = format!("{} {group} {label} {cue} {terms}", room.name()).to_lowercase();
        let query = query.to_lowercase();
        let mut words = query.split_whitespace().peekable();
        words.peek().is_some() && words.all(|word| haystack.contains(word))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub theme: Appearance,
    pub surface: SurfaceStyle,
    pub search: SearchEngines,
    pub startup: Startup,
    pub ask_before_quitting: bool,
    pub downloads: Arc<str>,
    pub ask_where_to_save: bool,
    pub archive_after: ArchiveAfter,
    pub close_agent_tabs: CloseAgentTabs,
    pub unload_idle_tabs: bool,
    pub auto_picture_in_picture: bool,
    pub restore_pinned_urls: Option<bool>,
    pub page_zoom: PageZoom,
    pub ask_before_profile_move: bool,
    pub shield: bool,
    pub hide_cookie_notices: Option<bool>,
    pub clean_links: bool,
    pub site_notifications: bool,
    pub relay_calls: bool,
    pub crash_reports: bool,
    pub daily_counts: bool,
    pub pinned_in_number_keys: bool,
    pub last_tab_on_nine: bool,
    pub sync: bool,
    pub sync_server: Arc<str>,
    pub mcp: bool,
    pub mcp_access: Tier,
    pub starts: AppStarts,
    pub threads: bool,
    pub thread_access: Tier,
    pub default_model: usize,
    pub effort: Effort,
    pub see_tabs: bool,
    pub page_tools: bool,
    pub notify: Notify,
    pub private_threads: bool,
    pub sidebar: Sidebar,
    pub address_pill: AddressPill,
    pub link_peek: bool,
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
    pub developer_mode: bool,
    pub links_from_apps: u64,
    pub little_windows: bool,
    pub sign_in_peek: bool,
    pub auto_update: bool,
    pub release_track: ReleaseTrack,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Appearance::System,
            surface: SurfaceStyle::Glass,
            search: SearchEngines::default(),
            startup: Startup::Restore,
            ask_before_quitting: false,
            downloads: "Downloads".into(),
            ask_where_to_save: false,
            archive_after: ArchiveAfter::Hours12,
            close_agent_tabs: CloseAgentTabs::M15,
            unload_idle_tabs: true,
            auto_picture_in_picture: true,
            restore_pinned_urls: Some(false),
            page_zoom: PageZoom::P100,
            ask_before_profile_move: true,
            shield: true,
            hide_cookie_notices: Some(true),
            clean_links: true,
            site_notifications: true,
            relay_calls: false,
            crash_reports: false,
            daily_counts: false,
            pinned_in_number_keys: true,
            last_tab_on_nine: true,
            sync: false,
            sync_server: "Not set".into(),
            mcp: false,
            mcp_access: Tier::Look,
            starts: AppStarts::default(),
            threads: true,
            thread_access: Tier::default(),
            default_model: 0,
            effort: Effort::default(),
            see_tabs: true,
            page_tools: true,
            notify: Notify::NeedsMe,
            private_threads: false,
            sidebar: Sidebar::Pinned,
            address_pill: AddressPill::Smart,
            link_peek: true,
            drag_to_split: true,
            show_full_url: false,
            show_capture_menu: true,
            task_order: TaskOrder::Recent,
            task_density: TaskDensity::Standard,
            show_pins: true,
            shrink_tabs: true,
            tab_preview: true,
            toolbar_passwords: true,
            toolbar_extensions: true,
            toolbar_downloads: false,
            toolbar_ask: true,
            tab_cycle: TabCycle::Recent,
            tab_edge: TabEdge::First,
            shared_ask: false,
            tab_layout: TabLayout::Vertical,
            sections: SectionOrder::PinsFirst,
            show_favorites: true,
            show_tasks: true,
            start_mode: StartMode::Search,
            hide_window_buttons: false,
            page_tint: false,
            hover_video_preview: true,
            developer_mode: false,
            links_from_apps: FRONT,
            little_windows: false,
            sign_in_peek: true,
            auto_update: true,
            release_track: ReleaseTrack::Official,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteList {
    AppOpens,
    DeveloperMode,
    SystemEngine,
    Zoom,
    Filters,
}

impl SiteList {
    pub const ALL: [SiteList; 5] = [
        SiteList::AppOpens,
        SiteList::DeveloperMode,
        SiteList::SystemEngine,
        SiteList::Zoom,
        SiteList::Filters,
    ];

    pub fn of(pref: Pref) -> Option<SiteList> {
        SiteList::ALL.into_iter().find(|list| list.pref() == pref)
    }

    pub fn pref(self) -> Pref {
        match self {
            SiteList::AppOpens => Pref::AppOpens,
            SiteList::DeveloperMode => Pref::DeveloperSites,
            SiteList::SystemEngine => Pref::EngineSites,
            SiteList::Zoom => Pref::ZoomedSites,
            SiteList::Filters => Pref::MyFilters,
        }
    }

    pub fn action(self) -> &'static str {
        match self {
            SiteList::Zoom => "Reset",
            _ => "Remove",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListedSite {
    pub site: Arc<str>,
    pub cue: Arc<str>,
    pub key: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SiteLists {
    pub app_opens: Vec<ListedSite>,
    pub developer_mode: Vec<ListedSite>,
    pub system_engine: Vec<ListedSite>,
    pub zoom: Vec<ListedSite>,
    pub filters: Vec<ListedSite>,
}

impl SiteLists {
    pub fn of(&self, list: SiteList) -> &[ListedSite] {
        match list {
            SiteList::AppOpens => &self.app_opens,
            SiteList::DeveloperMode => &self.developer_mode,
            SiteList::SystemEngine => &self.system_engine,
            SiteList::Zoom => &self.zoom,
            SiteList::Filters => &self.filters,
        }
    }

    fn of_mut(&mut self, list: SiteList) -> &mut Vec<ListedSite> {
        match list {
            SiteList::AppOpens => &mut self.app_opens,
            SiteList::DeveloperMode => &mut self.developer_mode,
            SiteList::SystemEngine => &mut self.system_engine,
            SiteList::Zoom => &mut self.zoom,
            SiteList::Filters => &mut self.filters,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfilePrefs {
    pub save_passwords: bool,
    pub agent_autofill: bool,
    pub sign_in_one_password: bool,
    pub sign_in_bitwarden: bool,
    pub bitwarden_unlock: Option<bool>,
    pub save_addresses: bool,
    pub save_payments: bool,
    pub blocked: Vec<Arc<str>>,
    pub sensitive: Vec<Arc<str>>,
    pub lists: SiteLists,
}

impl Default for ProfilePrefs {
    fn default() -> Self {
        Self {
            save_passwords: true,
            agent_autofill: false,
            sign_in_one_password: false,
            sign_in_bitwarden: false,
            bitwarden_unlock: None,
            save_addresses: true,
            save_payments: false,
            blocked: Vec::new(),
            sensitive: Vec::new(),
            lists: SiteLists::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: Arc<str>,
    pub prefs: ProfilePrefs,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Provider {
    pub name: Arc<str>,
    pub connected: bool,
    pub busy: bool,
    pub status: Arc<str>,
    pub by: Option<&'static str>,
    pub glyph: Option<(&'static str, f32)>,
    pub signs_in: Option<&'static str>,
}

impl Provider {
    pub fn maker(&self) -> Option<(&'static str, u32)> {
        match self.by {
            Some("Anthropic") => return Some(("Anthropic", 0xD97757FF)),
            Some("OpenAI") => return Some(("OpenAI", 0x10A37FFF)),
            _ => {}
        }
        match &*self.name {
            "Claude" => Some(("Anthropic", 0xD97757FF)),
            "Codex" => Some(("OpenAI", 0x10A37FFF)),
            _ => None,
        }
    }

    pub fn mark(&self) -> Option<(&'static str, f32)> {
        if self.glyph.is_some() {
            return self.glyph;
        }
        match &*self.name {
            "Claude" => Some(("makers/claude-spark.svg", 15.)),
            "Codex" => Some(("makers/openai-blossom.svg", 26.)),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self.maker() {
            Some((maker, _)) => format!("{maker} · {}", self.name),
            None => self.name.to_string(),
        }
    }

    pub fn cue(&self) -> Arc<str> {
        match (self.busy, self.connected, self.status.is_empty()) {
            (true, _, _) | (false, false, false) => self.status.clone(),
            (false, true, _) => "Signed in".into(),
            (false, false, true) => "Not connected".into(),
        }
    }

    pub fn action(&self) -> &'static str {
        match (self.busy, self.connected) {
            (true, _) => "Cancel",
            (false, true) if self.signs_in.is_some() => "Sign Out",
            (false, true) => "Disconnect",
            (false, false) => self.signs_in.unwrap_or("Connect"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HookRow {
    pub id: u64,
    pub event: HookEvent,
    pub command: Arc<str>,
    pub status: Arc<str>,
}

impl HookRow {
    pub fn cue(&self) -> String {
        format!("{} · {}", self.event.label(), self.status)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AboutInfo {
    pub version: Arc<str>,
    pub engine: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    Check,
    Show,
    Restart,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateInfo {
    pub status: Option<SharedString>,
    pub action: Option<(UpdateAction, &'static str)>,
    pub can_choose_track: bool,
    pub can_set_automatic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Pref(Pref),
    Profile(Arc<str>, Pref),
    Revoke(SiteGrant),
    Block {
        profile: Arc<str>,
        site: Arc<str>,
    },
    Unblock {
        profile: Arc<str>,
        site: Arc<str>,
    },
    Unmark {
        profile: Arc<str>,
        site: Arc<str>,
    },
    Ungrant {
        profile: Arc<str>,
        list: SiteList,
        key: Arc<str>,
    },
    LinkRules,
    AddHook {
        event: HookEvent,
        command: Arc<str>,
    },
    RemoveHook(u64),
    BitwardenUnlock {
        profile: Arc<str>,
        password: Secret,
    },
}

#[derive(PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: String) -> Self {
        Secret(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Secret(self.0.clone())
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        // SAFETY: zero bytes are still UTF-8, so the String stays valid.
        unsafe { self.0.as_bytes_mut().fill(0) };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Pref(Pref),
    Update(UpdateAction),
    Provider(Arc<str>),
    DeleteProfile(Arc<str>),
    ExportActivity(ActivityExport),
    ClearActivity(ActivityClear),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typing {
    Search,
    Filter,
    Draft(Pref),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsState {
    pub room: SettingsRoom,
    query: String,
    pub prefs: Preferences,
    profiles: Vec<Profile>,
    scope: usize,
    spaces: Vec<Space>,
    front: u64,
    pub providers: Vec<Provider>,
    pub models: Vec<ModelChoice>,
    pub grants: Vec<SiteGrant>,
    pub activity: ActivityLog,
    activity_query: String,
    pub activity_filter: ActivityFilter,
    activity_task: Option<Arc<str>>,
    activity_page: usize,
    activity_open: Option<u64>,
    activity_confirm: Option<ActivityConfirm>,
    draft: Option<(Pref, String)>,
    managing: Option<Pref>,
    pub is_default: bool,
    pub account: Option<Arc<str>>,
    pub link_rules: Vec<LinkRule>,
    pub hooks: Vec<HookRow>,
    hook_event: HookEvent,
    pub about: AboutInfo,
    pub window_buttons_optional: bool,
    pub updates: UpdateInfo,
    pub archive_keeps_edits: bool,
    pub document_bound_sign_in: bool,
}

impl SettingsState {
    pub fn new(
        spaces: Vec<Space>,
        profiles: Vec<Profile>,
        current_space: u64,
        about: AboutInfo,
    ) -> Self {
        let profiles = match profiles.is_empty() {
            true => vec![Profile {
                name: "Default".into(),
                prefs: ProfilePrefs::default(),
            }],
            false => profiles,
        };
        let scope = (spaces.iter().find(|space| space.id == current_space))
            .and_then(|space| profiles.iter().position(|p| p.name == space.profile))
            .unwrap_or(0);
        let front = match spaces.iter().any(|space| space.id == current_space) {
            true => current_space,
            false => spaces.first().map_or(current_space, |space| space.id),
        };
        Self {
            room: SettingsRoom::General,
            query: String::new(),
            prefs: Preferences::default(),
            profiles,
            scope,
            spaces,
            front,
            providers: Vec::new(),
            models: Vec::new(),
            grants: Vec::new(),
            activity: ActivityLog::default(),
            activity_query: String::new(),
            activity_filter: ActivityFilter::All,
            activity_task: None,
            activity_page: 0,
            activity_open: None,
            activity_confirm: None,
            draft: None,
            managing: None,
            is_default: false,
            account: None,
            link_rules: Vec::new(),
            hooks: Vec::new(),
            hook_event: HookEvent::default(),
            about,
            window_buttons_optional: cfg!(target_os = "linux"),
            updates: UpdateInfo::default(),
            archive_keeps_edits: true,
            document_bound_sign_in: true,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn activity_query(&self) -> &str {
        &self.activity_query
    }

    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn scope(&self) -> &Profile {
        &self.profiles[self.scope]
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| &*profile.name == name)
    }

    pub fn draft(&self) -> Option<(Pref, &str)> {
        (self.draft.as_ref()).map(|(pref, text)| (*pref, text.as_str()))
    }

    pub fn managing(&self) -> Option<Pref> {
        self.managing
    }

    pub fn open(&mut self, room: SettingsRoom) {
        self.room = room;
        self.query.clear();
        self.draft = None;
        self.managing = None;
        self.activity_confirm = None;
    }

    pub fn search(&mut self, query: &str) {
        self.query = query.to_owned();
    }

    pub fn typing(&self) -> Typing {
        match (&self.draft, self.room) {
            (Some((pref, _)), _) => Typing::Draft(*pref),
            (None, SettingsRoom::ActivityLog) if self.query.is_empty() => Typing::Filter,
            _ => Typing::Search,
        }
    }

    pub fn typed(&self) -> &str {
        match (self.typing(), &self.draft) {
            (Typing::Draft(_), Some((_, text))) => text,
            (Typing::Filter, _) => &self.activity_query,
            _ => &self.query,
        }
    }

    fn typing_into(&mut self) -> &mut String {
        match (self.typing(), &mut self.draft) {
            (Typing::Draft(_), Some((_, text))) => text,
            (Typing::Filter, _) => &mut self.activity_query,
            _ => &mut self.query,
        }
    }

    pub fn retype(&mut self, text: &str) -> bool {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let into = self.typing_into();
        let changed = *into != text;
        *into = text;
        if changed {
            self.refiltered();
        }
        changed
    }

    pub fn type_text(&mut self, typed: &str) {
        let into = self.typing_into();
        into.extend(typed.chars().filter(|c| !c.is_control()));
        self.refiltered();
    }

    pub fn backspace(&mut self) {
        self.typing_into().pop();
        self.refiltered();
    }

    fn refiltered(&mut self) {
        if self.typing() == Typing::Filter {
            self.activity_page = 0;
            self.activity_confirm = None;
        }
    }

    pub fn results(&self) -> Option<Vec<Pref>> {
        let query = self.query.trim();
        match query.is_empty() {
            true => None,
            false => Some(
                (Pref::ALL.iter().copied())
                    .filter(|pref| self.shown(*pref) && pref.matches(query))
                    .collect(),
            ),
        }
    }

    pub fn escape(&mut self) -> Option<Request> {
        if self.draft.take().is_some() {
            return None;
        }
        let log = self.room == SettingsRoom::ActivityLog;
        if log && self.activity_confirm.take().is_some() {
            return None;
        }
        match (self.query.is_empty(), self.activity_query.is_empty()) {
            (false, _) => self.query.clear(),
            (true, false) if log => {
                self.activity_query.clear();
                self.activity_page = 0;
            }
            _ if log && self.activity_task.is_some() => self.show_every_task(),
            _ => return Some(Request::Close),
        }
        None
    }

    pub fn shown(&self, pref: Pref) -> bool {
        let signed_in = self.account.is_some();
        match pref {
            Pref::RecoveryWords | Pref::DeleteAccount | Pref::Account | Pref::Sync => signed_in,
            Pref::SyncServer => !signed_in,
            Pref::ShrinkTabs => self.prefs.tab_layout == TabLayout::Horizontal,
            Pref::Devices | Pref::ShieldExceptions | Pref::DeveloperMode | Pref::InstallCli => {
                false
            }
            Pref::SeeTabs | Pref::NotifyMe => self.prefs.threads,
            Pref::McpAccess => self.prefs.mcp,
            Pref::ClaudeCodeStarts
            | Pref::CodexStarts
            | Pref::OtherAppStarts
            | Pref::CommandStarts => self.prefs.mcp && self.prefs.starts.of(pref).is_some(),
            Pref::HideWindowButtons => self.window_buttons_optional,
            Pref::ReleaseTrack => self.updates.can_choose_track,
            Pref::AutoUpdate => self.updates.can_set_automatic,
            Pref::CheckNow => matches!(self.updates.action, Some((UpdateAction::Check, _))),
            Pref::BitwardenUnlock => {
                let prefs = &self.scope().prefs;
                prefs.sign_in_bitwarden && prefs.bitwarden_unlock.is_some()
            }
            Pref::HideCookieNotices => {
                self.prefs.shield && self.prefs.hide_cookie_notices.is_some()
            }
            Pref::RestorePinnedUrls => self.prefs.restore_pinned_urls.is_some(),
            _ => SiteList::of(pref).is_none_or(|list| !self.listed_sites(list).is_empty()),
        }
    }

    pub fn listed(&self, pref: Pref) -> bool {
        match pref {
            Pref::AddBlocked => self.managing == Some(Pref::Blocked),
            Pref::AddHook => matches!(self.draft, Some((Pref::AddHook, _))),
            Pref::CheckNow => false,
            _ => self.shown(pref),
        }
    }

    pub fn prefs_in(&self, room: SettingsRoom, group: &str) -> Vec<Pref> {
        (Pref::ALL.iter().copied())
            .filter(|pref| pref.room() == room && pref.group() == group && self.listed(*pref))
            .collect()
    }

    fn switch(&self, pref: Pref) -> Option<bool> {
        let p = &self.prefs;
        let scoped = &self.scope().prefs;
        Some(match pref {
            Pref::AskBeforeQuitting => p.ask_before_quitting,
            Pref::AskWhereToSave => p.ask_where_to_save,
            Pref::UnloadIdleTabs => p.unload_idle_tabs,
            Pref::AutoPictureInPicture => p.auto_picture_in_picture,
            Pref::RestorePinnedUrls => p.restore_pinned_urls?,
            Pref::AskBeforeProfileMove => p.ask_before_profile_move,
            Pref::Shield => p.shield,
            Pref::HideCookieNotices => p.hide_cookie_notices?,
            Pref::CleanLinks => p.clean_links,
            Pref::SiteNotifications => p.site_notifications,
            Pref::RelayCalls => p.relay_calls,
            Pref::CrashReports => p.crash_reports,
            Pref::DailyCounts => p.daily_counts,
            Pref::PinnedInNumberKeys => p.pinned_in_number_keys,
            Pref::LastTabOnNine => p.last_tab_on_nine,
            Pref::Sync => p.sync,
            Pref::Mcp => p.mcp,
            Pref::Threads => p.threads,
            Pref::SeeTabs => p.see_tabs,
            Pref::PageTools => p.page_tools,
            Pref::PrivateThreads => p.private_threads,
            Pref::LinkPeek => p.link_peek,
            Pref::DragToSplit => p.drag_to_split,
            Pref::ShowFullUrl => p.show_full_url,
            Pref::ShowCaptureMenu => p.show_capture_menu,
            Pref::ShowPins => p.show_pins,
            Pref::ShrinkTabs => p.shrink_tabs,
            Pref::TabPreview => p.tab_preview,
            Pref::ToolbarPasswords => p.toolbar_passwords,
            Pref::ToolbarExtensions => p.toolbar_extensions,
            Pref::ToolbarDownloads => p.toolbar_downloads,
            Pref::ToolbarAsk => p.toolbar_ask,
            Pref::SharedAsk => p.shared_ask,
            Pref::ShowFavorites => p.show_favorites,
            Pref::ShowTasks => p.show_tasks,
            Pref::PageTint => p.page_tint,
            Pref::HoverVideoPreview => p.hover_video_preview,
            Pref::HideWindowButtons => p.hide_window_buttons,
            Pref::DeveloperMode => p.developer_mode,
            Pref::SignInPeek => p.sign_in_peek,
            Pref::AutoUpdate => p.auto_update,
            Pref::SavePasswords => scoped.save_passwords,
            Pref::AgentAutofill => scoped.agent_autofill,
            Pref::SignInOnePassword => scoped.sign_in_one_password,
            Pref::SignInBitwarden => scoped.sign_in_bitwarden,
            Pref::SaveAddresses => scoped.save_addresses,
            Pref::SavePayments => scoped.save_payments,
            _ => return None,
        })
    }

    fn switch_mut(&mut self, pref: Pref) -> Option<&mut bool> {
        let scope = self.scope;
        let scoped = &mut self.profiles[scope].prefs;
        let p = &mut self.prefs;
        Some(match pref {
            Pref::AskBeforeQuitting => &mut p.ask_before_quitting,
            Pref::AskWhereToSave => &mut p.ask_where_to_save,
            Pref::UnloadIdleTabs => &mut p.unload_idle_tabs,
            Pref::AutoPictureInPicture => &mut p.auto_picture_in_picture,
            Pref::RestorePinnedUrls => p.restore_pinned_urls.as_mut()?,
            Pref::AskBeforeProfileMove => &mut p.ask_before_profile_move,
            Pref::Shield => &mut p.shield,
            Pref::HideCookieNotices => p.hide_cookie_notices.as_mut()?,
            Pref::CleanLinks => &mut p.clean_links,
            Pref::SiteNotifications => &mut p.site_notifications,
            Pref::RelayCalls => &mut p.relay_calls,
            Pref::CrashReports => &mut p.crash_reports,
            Pref::DailyCounts => &mut p.daily_counts,
            Pref::PinnedInNumberKeys => &mut p.pinned_in_number_keys,
            Pref::LastTabOnNine => &mut p.last_tab_on_nine,
            Pref::Sync => &mut p.sync,
            Pref::Mcp => &mut p.mcp,
            Pref::Threads => &mut p.threads,
            Pref::SeeTabs => &mut p.see_tabs,
            Pref::PageTools => &mut p.page_tools,
            Pref::PrivateThreads => &mut p.private_threads,
            Pref::LinkPeek => &mut p.link_peek,
            Pref::DragToSplit => &mut p.drag_to_split,
            Pref::ShowFullUrl => &mut p.show_full_url,
            Pref::ShowCaptureMenu => &mut p.show_capture_menu,
            Pref::ShowPins => &mut p.show_pins,
            Pref::ShrinkTabs => &mut p.shrink_tabs,
            Pref::TabPreview => &mut p.tab_preview,
            Pref::ToolbarPasswords => &mut p.toolbar_passwords,
            Pref::ToolbarExtensions => &mut p.toolbar_extensions,
            Pref::ToolbarDownloads => &mut p.toolbar_downloads,
            Pref::ToolbarAsk => &mut p.toolbar_ask,
            Pref::SharedAsk => &mut p.shared_ask,
            Pref::ShowFavorites => &mut p.show_favorites,
            Pref::ShowTasks => &mut p.show_tasks,
            Pref::PageTint => &mut p.page_tint,
            Pref::HoverVideoPreview => &mut p.hover_video_preview,
            Pref::HideWindowButtons => &mut p.hide_window_buttons,
            Pref::DeveloperMode => &mut p.developer_mode,
            Pref::SignInPeek => &mut p.sign_in_peek,
            Pref::AutoUpdate => &mut p.auto_update,
            Pref::SavePasswords => &mut scoped.save_passwords,
            Pref::AgentAutofill => &mut scoped.agent_autofill,
            Pref::SignInOnePassword => &mut scoped.sign_in_one_password,
            Pref::SignInBitwarden => &mut scoped.sign_in_bitwarden,
            Pref::SaveAddresses => &mut scoped.save_addresses,
            Pref::SavePayments => &mut scoped.save_payments,
            _ => return None,
        })
    }

    fn choice(&self, pref: Pref) -> Option<(Vec<Arc<str>>, usize)> {
        fn of<C: Choice>(it: C) -> Option<(Vec<Arc<str>>, usize)> {
            Some((C::labels(), it.index()))
        }
        let p = &self.prefs;
        match pref {
            Pref::Theme => of(p.theme),
            Pref::Surface => of(p.surface),
            Pref::SearchEngine => {
                p.search.keyword()?;
                Some((
                    p.search
                        .choices
                        .iter()
                        .map(|(_, label)| label.clone())
                        .collect(),
                    p.search.selected?,
                ))
            }
            Pref::Startup => of(p.startup),
            Pref::ArchiveAfter => of(p.archive_after),
            Pref::CloseAgentTabs => of(p.close_agent_tabs),
            Pref::PageZoom => of(p.page_zoom),
            Pref::McpAccess => of(p.mcp_access),
            Pref::ClaudeCodeStarts
            | Pref::CodexStarts
            | Pref::OtherAppStarts
            | Pref::CommandStarts => of(p.starts.of(pref)?),
            Pref::ThreadAccess => of(p.thread_access),
            Pref::ReasoningEffort => of(p.effort),
            Pref::NotifyMe => of(p.notify),
            Pref::Sidebar => of(p.sidebar),
            Pref::TaskOrder => of(p.task_order),
            Pref::TaskDensity => of(p.task_density),
            Pref::LinksFromApps => {
                let targets = self.link_destinations();
                let at = targets
                    .iter()
                    .position(|(id, _)| *id == p.links_from_apps)
                    .unwrap_or(0);
                Some((targets.into_iter().map(|(_, label)| label).collect(), at))
            }
            Pref::TabCycle => of(p.tab_cycle),
            Pref::TabEdge if p.tab_layout == TabLayout::Horizontal => {
                Some((vec!["Left".into(), "Right".into()], p.tab_edge.index()))
            }
            Pref::TabEdge => of(p.tab_edge),
            Pref::TabLayout => of(p.tab_layout),
            Pref::SectionOrder => of(p.sections),
            Pref::StartMode => of(p.start_mode),
            Pref::AddressPill => of(p.address_pill),
            Pref::ReleaseTrack => of(p.release_track),
            Pref::DefaultModel if !self.models.is_empty() => Some((
                self.models
                    .iter()
                    .map(|model| model.label.clone())
                    .collect(),
                p.default_model.min(self.models.len() - 1),
            )),
            Pref::ProfileScope => Some((
                self.profiles
                    .iter()
                    .map(|profile| profile.name.clone())
                    .collect(),
                self.scope.min(self.profiles.len().saturating_sub(1)),
            )),
            _ => None,
        }
    }

    fn sign_in_paused(&self, pref: Pref) -> bool {
        !self.document_bound_sign_in
            && matches!(
                pref,
                Pref::AgentAutofill | Pref::SignInOnePassword | Pref::SignInBitwarden
            )
    }

    pub fn get(&self, pref: Pref) -> Control {
        if let Some(on) = self.switch(pref) {
            if !on && self.sign_in_paused(pref) {
                return Control::Unavailable;
            }
            return Control::Switch(on);
        }
        if let Some((options, at)) = self.choice(pref) {
            return Control::Choice(options, at);
        }
        let p = &self.prefs;
        match pref {
            Pref::DefaultBrowser => match self.is_default {
                true => Control::Value("Default".into()),
                false => Control::Button("Make Default"),
            },
            Pref::Downloads | Pref::Import | Pref::RestoreBackup => Control::Button("Choose…"),
            Pref::SyncServer => Control::Value(p.sync_server.clone()),
            Pref::DefaultModel => Control::Button("Add provider…"),
            Pref::Account => match &self.account {
                Some(_) => Control::Button("Sign out"),
                None => Control::Button("Sign in…"),
            },
            Pref::SearchEngine | Pref::ManageSearchEngines => Control::Button("Manage ›"),
            Pref::ManagePasswords => Control::Button("Passwords ›"),
            Pref::ResetShortcuts => Control::Button("Reset"),
            Pref::ResetToolbar => Control::Button("Restore defaults"),
            Pref::CheckNow => match self.updates.action {
                Some((UpdateAction::Check, label)) => Control::Button(label),
                _ => Control::Unavailable,
            },
            Pref::ClearData => Control::Button("Clear…"),
            Pref::RecoveryWords => Control::Button("Copy…"),
            Pref::DeleteAccount => Control::Button("Delete…"),
            Pref::NewSpace | Pref::NewProfile => Control::Button("New…"),
            Pref::Export => Control::Button("Export…"),
            Pref::Grants if self.grants.is_empty() => Control::Value("None".into()),
            Pref::Blocked
            | Pref::Grants
            | Pref::ZoomedSites
            | Pref::AppOpens
            | Pref::EngineSites
            | Pref::MyFilters
            | Pref::DeveloperSites => match self.managing == Some(pref) {
                true => Control::Button("Done"),
                false => Control::Button("Manage ›"),
            },
            Pref::Hooks => Control::Button("Add hook…"),
            Pref::BitwardenUnlock => match self.scope().prefs.bitwarden_unlock {
                Some(true) => Control::Button("Change…"),
                _ => Control::Button("Set…"),
            },
            Pref::AddBlocked | Pref::AddLinkRule | Pref::AddProvider | Pref::AddHook => {
                Control::Add
            }
            Pref::CopyConfig => Control::Buttons(vec![
                ("Copy MCP config", Pref::CopyConfig),
                ("Manage CLI…", Pref::InstallCli),
            ]),
            Pref::InstallCli => Control::Button("Manage CLI…"),
            _ => Control::Button("Open ›"),
        }
    }

    pub fn title(&self, pref: Pref) -> String {
        match pref {
            Pref::DefaultBrowser if self.is_default => "Woven is your default browser".into(),
            Pref::DefaultBrowser => "Woven isn't your default browser".into(),
            Pref::Account => (self.account.as_deref()).map_or(pref.label().into(), str::to_owned),
            _ => pref.label().into(),
        }
    }

    pub fn cue(&self, pref: Pref) -> Option<String> {
        let few = |sites: Vec<&str>| {
            let more = sites.len().saturating_sub(3);
            let mut words = sites.into_iter().take(3).collect::<Vec<_>>().join(", ");
            if more > 0 {
                words.push_str(&format!(" and {more} more"));
            }
            words
        };
        if let Some(list) = SiteList::of(pref) {
            let shown: Vec<String> = (self.listed_sites(list).iter())
                .map(|listed| match list {
                    SiteList::Zoom => format!("{} {}", listed.site, listed.cue),
                    _ => listed.site.to_string(),
                })
                .collect();
            let sites = few(shown.iter().map(String::as_str).collect());
            return Some(match (self.profiles.len(), list) {
                (1, _) | (_, SiteList::Filters) => sites,
                _ => format!("{}: {sites}", self.scope().name),
            });
        }
        match pref {
            Pref::LinksFromApps if self.prefs.links_from_apps == LITTLE && !self.prefs.little_windows =>
                Some("Little Window is off. Unmatched links open in the front Space.".into()),
            Pref::LinksFromApps if self.prefs.links_from_apps != FRONT
                && self.prefs.links_from_apps != LITTLE && self.space_name(self.prefs.links_from_apps).is_none() =>
                Some("The saved Space is unavailable. Unmatched links open in the front Space.".into()),
            Pref::Threads if !self.prefs.threads => Some(
                "Choose your defaults below. They take effect when you enable tasks.".into(),
            ),
            Pref::ArchiveAfter if !self.archive_keeps_edits => Some(
                "This engine can close tabs with unsaved form edits. Choose Never to keep them open.".into(),
            ),
            _ if self.sign_in_paused(pref) => Some(if self.switch(pref) == Some(true) {
                "Paused on this engine. Turn off to remove the saved permission.".into()
            } else if pref == Pref::SignInOnePassword {
                "The 1Password app won’t be asked for a login on this engine.".into()
            } else if pref == Pref::SignInBitwarden {
                "Bitwarden won’t be asked for a login on this engine.".into()
            } else {
                "This engine can’t tie a login to the approved page. Sign in yourself when asked.".into()
            }),
            Pref::SignInOnePassword | Pref::SignInBitwarden
                if self.scope().prefs.sign_in_one_password && self.scope().prefs.sign_in_bitwarden =>
            {
                Some("Both managers are selected. Turn one off to use the other for agent sign-in.".into())
            }
            Pref::Downloads => Some(format!("Saving to {}", self.prefs.downloads)),
            Pref::Account if self.account.is_some() => Some("End-to-end encrypted".into()),
            Pref::Website => Some(WEBSITE.into()),
            Pref::Source => Some(format!("{SOURCE} · {LICENSE}")),
            Pref::Blocked => Some(match (self.blocked(), self.sensitive()) {
                ([], []) => "None yet. Agents can open any site you can.".into(),
                (sites, []) => format!(
                    "{}: agents cannot open or read these.",
                    few(sites.iter().map(|site| &**site).collect())
                ),
                ([], marked) => format!(
                    "{}: agents stop here before acting.",
                    few(marked.iter().map(|site| &**site).collect())
                ),
                (sites, marked) => {
                    format!("{} off limits, {} sensitive.", sites.len(), marked.len())
                }
            }),
            Pref::Grants => Some(match self.grants.as_slice() {
                [] => "None yet. Agents ask before acting on a site.".into(),
                grants => few((grants.iter())
                    .map(|grant| &*grant.site)
                    .collect::<Vec<_>>()),
            }),
            _ => pref.cue().map(str::to_owned),
        }
    }

    pub fn version_line(&self) -> String {
        let version = self.about.version.trim();
        let engine = self.about.engine.trim();
        let parts: Vec<String> = [
            (!version.is_empty()).then(|| format!("Version {version}")),
            (!engine.is_empty()).then(|| format!("Chromium {engine}")),
        ]
        .into_iter()
        .flatten()
        .collect();
        parts.join(" · ")
    }

    pub fn nightly(&self) -> bool {
        self.prefs.release_track == ReleaseTrack::Nightly
    }

    pub fn profile_names(&self) -> Vec<Arc<str>> {
        (self.profiles.iter())
            .map(|profile| profile.name.clone())
            .collect()
    }

    pub fn toggle(&mut self, pref: Pref) -> Option<Change> {
        if self.sign_in_paused(pref) && self.switch(pref) != Some(true) {
            return None;
        }
        let on = self.switch_mut(pref)?;
        *on = !*on;
        Some(self.changed(pref))
    }

    fn changed(&self, pref: Pref) -> Change {
        match pref.profile_scoped() {
            true => Change::Profile(self.scope().name.clone(), pref),
            false => Change::Pref(pref),
        }
    }

    pub fn choose(&mut self, pref: Pref, at: usize) -> Option<Change> {
        fn set<C: Choice>(slot: &mut C, at: usize) -> Option<()> {
            *slot = *C::ALL.get(at)?;
            Some(())
        }
        if pref == Pref::LinksFromApps {
            self.prefs.links_from_apps = self.link_destinations().get(at)?.0;
            return Some(Change::Pref(pref));
        }
        let models = self.models.len();
        let p = &mut self.prefs;
        match pref {
            Pref::Theme => set(&mut p.theme, at)?,
            Pref::Surface => set(&mut p.surface, at)?,
            Pref::SearchEngine => {
                p.search.choices.get(at)?;
                p.search.selected = Some(at);
            }
            Pref::Startup => set(&mut p.startup, at)?,
            Pref::ArchiveAfter => set(&mut p.archive_after, at)?,
            Pref::CloseAgentTabs => set(&mut p.close_agent_tabs, at)?,
            Pref::PageZoom => set(&mut p.page_zoom, at)?,
            Pref::McpAccess => set(&mut p.mcp_access, at)?,
            Pref::ClaudeCodeStarts
            | Pref::CodexStarts
            | Pref::OtherAppStarts
            | Pref::CommandStarts => {
                let slot = p.starts.slot(pref)?;
                *slot = Some(*<Tier as Choice>::ALL.get(at)?);
            }
            Pref::ThreadAccess => set(&mut p.thread_access, at)?,
            Pref::ReasoningEffort => set(&mut p.effort, at)?,
            Pref::NotifyMe => set(&mut p.notify, at)?,
            Pref::Sidebar => set(&mut p.sidebar, at)?,
            Pref::TaskOrder => set(&mut p.task_order, at)?,
            Pref::TaskDensity => set(&mut p.task_density, at)?,
            Pref::TabCycle => set(&mut p.tab_cycle, at)?,
            Pref::TabEdge => set(&mut p.tab_edge, at)?,
            Pref::TabLayout => set(&mut p.tab_layout, at)?,
            Pref::SectionOrder => set(&mut p.sections, at)?,
            Pref::StartMode => set(&mut p.start_mode, at)?,
            Pref::AddressPill => set(&mut p.address_pill, at)?,
            Pref::ReleaseTrack => set(&mut p.release_track, at)?,
            Pref::DefaultModel => {
                (at < models).then_some(())?;
                p.default_model = at;
            }
            Pref::ProfileScope => {
                (at < self.profiles.len()).then_some(())?;
                self.scope = at;
            }
            _ => return None,
        }
        Some(Change::Pref(pref))
    }

    pub fn cycle(&mut self, pref: Pref) -> Option<Change> {
        let (options, at) = self.choice(pref)?;
        let count = match pref {
            Pref::ProfileScope => self.profiles.len(),
            _ => options.len(),
        };
        self.choose(pref, (at + 1) % count.max(1))
    }

    pub fn spaces_of(&self, profile: &str) -> Vec<&Space> {
        (self.spaces.iter())
            .filter(|space| &*space.profile == profile)
            .collect()
    }

    pub fn manage(&mut self, pref: Pref) {
        self.managing = (self.managing != Some(pref)).then_some(pref);
        self.draft = None;
    }

    pub fn begin(&mut self, pref: Pref) {
        if self.room != pref.room() || !self.query.is_empty() {
            self.open(pref.room());
        }
        if pref == Pref::AddBlocked {
            self.managing = Some(Pref::Blocked);
        }
        self.draft = Some((pref, String::new()));
    }

    pub fn cancel(&mut self) {
        self.draft = None;
    }

    pub fn commit(&mut self) -> Option<Change> {
        let (pref, text) = self.draft.take()?;
        let change = match pref {
            Pref::AddBlocked => self.block(&text),
            Pref::AddLinkRule => self.add_rule(&text, self.front),
            Pref::AddHook => self.add_hook(&text),
            Pref::BitwardenUnlock => {
                let profile = self.scope().name.clone();
                if let Some(kept) = self.profiles[self.scope].prefs.bitwarden_unlock.as_mut() {
                    *kept = !text.is_empty();
                }
                return Some(Change::BitwardenUnlock {
                    profile,
                    password: Secret::new(text),
                });
            }
            _ => None,
        };
        if change.is_none() {
            self.draft = Some((pref, text));
        }
        change
    }

    pub fn hook_event(&self) -> HookEvent {
        self.hook_event
    }

    pub fn next_hook_event(&mut self) {
        self.hook_event = self.hook_event.next();
    }

    pub fn add_hook(&mut self, typed: &str) -> Option<Change> {
        let command: Arc<str> = woven_agents::hooks::command_of(typed)?.into();
        let event = self.hook_event;
        self.hooks.push(HookRow {
            id: 0,
            event,
            command: command.clone(),
            status: NOT_RUN.into(),
        });
        Some(Change::AddHook { event, command })
    }

    pub fn remove_hook(&mut self, at: usize) -> Option<Change> {
        (at < self.hooks.len()).then(|| Change::RemoveHook(self.hooks.remove(at).id))
    }

    pub fn revoke(&mut self, at: usize) -> Option<Change> {
        (at < self.grants.len()).then(|| Change::Revoke(self.grants.remove(at)))
    }

    pub fn listed_sites(&self, list: SiteList) -> &[ListedSite] {
        self.scope().prefs.lists.of(list)
    }

    pub fn ungrant(&mut self, list: SiteList, at: usize) -> Option<Change> {
        let profile = self.scope().name.clone();
        let sites = self.profiles[self.scope].prefs.lists.of_mut(list);
        (at < sites.len()).then_some(())?;
        let key = sites.remove(at).key;
        if sites.is_empty() && self.managing == Some(list.pref()) {
            self.managing = None;
        }
        Some(Change::Ungrant { profile, list, key })
    }

    pub fn blocked(&self) -> &[Arc<str>] {
        &self.scope().prefs.blocked
    }

    pub fn sensitive(&self) -> &[Arc<str>] {
        &self.scope().prefs.sensitive
    }

    fn new_block(&self, site: &str) -> Result<String, &'static str> {
        let host = woven_agents::fence::host_of(site).ok_or("Enter a site such as example.org.")?;
        if self.blocked().iter().any(|entry| entry.as_ref() == host) {
            return Err("This site is already off limits.");
        }
        Ok(host)
    }

    pub fn block(&mut self, site: &str) -> Option<Change> {
        let site: Arc<str> = self.new_block(site).ok()?.into();
        let profile = self.scope().name.clone();
        self.profiles[self.scope].prefs.blocked.push(site.clone());
        Some(Change::Block { profile, site })
    }

    pub fn unblock(&mut self, at: usize) -> Option<Change> {
        let profile = self.scope().name.clone();
        let prefs = &mut self.profiles[self.scope].prefs;
        let off = prefs.blocked.len();
        match at {
            at if at < off => Some(Change::Unblock {
                profile,
                site: prefs.blocked.remove(at),
            }),
            at if at - off < prefs.sensitive.len() => Some(Change::Unmark {
                profile,
                site: prefs.sensitive.remove(at - off),
            }),
            _ => None,
        }
    }

    pub fn space_name(&self, id: u64) -> Option<&str> {
        (self.spaces.iter())
            .find(|space| space.id == id)
            .map(|space| &*space.name)
    }

    fn link_destinations(&self) -> Vec<(u64, Arc<str>)> {
        let mut targets: Vec<(u64, Arc<str>)> = vec![(FRONT, "The Space in front".into())];
        if self.prefs.little_windows {
            targets.push((LITTLE, "Little Window".into()));
        }
        for space in &self.spaces {
            let name = if space.name.trim().is_empty() {
                "Untitled Space"
            } else {
                &space.name
            };
            let mut label = name.to_string();
            if targets.iter().any(|(_, existing)| **existing == *name)
                || self
                    .spaces
                    .iter()
                    .any(|s| s.id != space.id && s.name == space.name)
            {
                label = format!("{name} · {}", space.profile);
            }
            if targets.iter().any(|(_, existing)| **existing == label) {
                label.push_str(&format!(" · {}", space.id));
            }
            targets.push((space.id, label.into()));
        }
        targets
    }

    fn new_rule(&self, site: &str, space: u64) -> Result<LinkRule, &'static str> {
        self.space_name(space)
            .ok_or("Open a regular Space to add a rule.")?;
        let rule = LinkRule::site(site, space).ok_or(
            "Enter just the site, such as example.org. Leave out the scheme, port and path.",
        )?;
        if self
            .link_rules
            .iter()
            .any(|old| old.condition == rule.condition && old.text == rule.text)
        {
            return Err("This site already has a rule. Change its destination above.");
        }
        Ok(rule)
    }

    fn draft_issue(&self) -> Option<&'static str> {
        let (pref, text) = self.draft()?;
        match pref {
            Pref::AddLinkRule => self.new_rule(text, self.front).err(),
            Pref::AddBlocked => self.new_block(text).err(),
            _ => None,
        }
    }

    pub fn add_rule(&mut self, site: &str, space: u64) -> Option<Change> {
        let rule = self.new_rule(site, space).ok()?;
        self.link_rules.push(rule);
        Some(Change::LinkRules)
    }

    fn set_rule_space(&mut self, at: usize, rule: &LinkRule, space: u64) -> Option<Change> {
        if space == rule.space || !self.link_destinations().iter().any(|(id, _)| *id == space) {
            return None;
        }
        let current = self.link_rules.get_mut(at)?;
        if *current != *rule {
            return None;
        }
        current.space = space;
        Some(Change::LinkRules)
    }

    pub fn remove_rule(&mut self, at: usize) -> Option<Change> {
        (at < self.link_rules.len()).then(|| {
            self.link_rules.remove(at);
            Change::LinkRules
        })
    }

    #[cfg(test)]
    fn route(&self, host: &str) -> Option<&Space> {
        let rule = self
            .link_rules
            .iter()
            .find(|rule| rule.matches_site(host))?;
        self.spaces.iter().find(|space| space.id == rule.space)
    }

    pub fn activity_shown(&self) -> Vec<&ActivityRow> {
        let query = self.activity_query.trim();
        let task = self.activity_task.as_deref();
        (self.activity.rows.iter())
            .filter(|row| task.is_none() || row.task.as_deref() == task)
            .filter(|row| self.activity_filter.keeps(row))
            .filter(|row| query.is_empty() || row.matches(query))
            .collect()
    }

    pub fn cycle_filter(&mut self) {
        let at = self.activity_filter.index();
        self.filter_activity(ActivityFilter::ALL[(at + 1) % ActivityFilter::ALL.len()]);
    }

    pub fn filter_activity(&mut self, filter: ActivityFilter) {
        self.activity_filter = filter;
        self.activity_page = 0;
        self.activity_confirm = None;
    }

    pub fn activity_task(&self) -> Option<&str> {
        self.activity_task.as_deref()
    }

    pub fn inspect_task(&mut self, task: &str) {
        self.open(SettingsRoom::ActivityLog);
        self.activity_task = Some(task.into());
        self.activity_query.clear();
        self.activity_filter = ActivityFilter::All;
        self.activity_page = 0;
        self.activity_open = None;
    }

    pub fn show_every_task(&mut self) {
        self.activity_task = None;
        self.activity_page = 0;
        self.activity_confirm = None;
    }

    pub fn activity_pages(&self) -> usize {
        self.activity_shown().len().div_ceil(ACTIVITY_PAGE).max(1)
    }

    pub fn activity_page(&self) -> usize {
        self.activity_page.min(self.activity_pages() - 1)
    }

    pub fn activity_paged(&self) -> Vec<&ActivityRow> {
        let start = self.activity_page() * ACTIVITY_PAGE;
        (self.activity_shown().into_iter())
            .skip(start)
            .take(ACTIVITY_PAGE)
            .collect()
    }

    pub fn page_activity(&mut self, by: isize) {
        let to = self.activity_page().saturating_add_signed(by);
        self.activity_page = to.min(self.activity_pages() - 1);
        self.activity_open = None;
    }

    pub fn activity_open(&self) -> Option<u64> {
        self.activity_open
    }

    pub fn toggle_activity(&mut self, id: u64) {
        self.activity_open = match self.activity_open == Some(id) {
            true => None,
            false => Some(id),
        };
    }

    pub fn activity_scope(&self) -> String {
        self.activity_scope_label(true)
    }

    fn activity_scope_label(&self, include_query: bool) -> String {
        let mut scope = vec![match self.activity.profile.is_empty() {
            true => "No profile".to_string(),
            false => format!("{} profile", self.activity.profile),
        }];
        if self.activity_task.is_some() {
            scope.push("One task".into());
        }
        scope.push(self.activity_filter.label().into());
        let query = self.activity_query.trim();
        if !query.is_empty() {
            scope.push(if include_query {
                format!("Matching “{query}”")
            } else {
                "Filtered".into()
            });
        }
        scope.join(" · ")
    }

    pub fn activity_confirm(&self) -> Option<&ActivityConfirm> {
        self.activity_confirm.as_ref()
    }

    pub fn review_export(&mut self) {
        let rows: Vec<ActivityRow> = self.activity_shown().into_iter().cloned().collect();
        self.activity_confirm = (!rows.is_empty()).then(|| {
            ActivityConfirm::Export(ActivityExport {
                profile_id: self.activity.profile_id,
                profile: self.activity.profile.clone(),
                scope: self.activity_scope_label(false),
                rows,
            })
        });
    }

    pub fn review_clear(&mut self) {
        let shown = self.activity_shown();
        if shown.is_empty() {
            self.activity_confirm = None;
            return;
        }
        let kept = shown.iter().filter(|row| row.held).count();
        let ids = (shown.iter()).map(|row| row.id).collect();
        self.activity_confirm = Some(ActivityConfirm::Clear(ActivityClear {
            profile_id: self.activity.profile_id,
            profile: self.activity.profile.clone(),
            scope: self.activity_scope(),
            ids,
            kept,
        }));
    }

    pub fn cancel_activity(&mut self) {
        self.activity_confirm = None;
    }

    pub fn confirm_activity(&mut self) -> Option<Request> {
        let request = match self.activity_confirm.take()? {
            ActivityConfirm::Export(export) => Request::ExportActivity(export),
            ActivityConfirm::Clear(clear) if clear.ids.is_empty() => return None,
            ActivityConfirm::Clear(clear) => {
                self.activity_page = 0;
                self.activity_open = None;
                Request::ClearActivity(clear)
            }
        };
        Some(request)
    }

    pub fn revoke_shown(&mut self, id: u64) -> Option<Change> {
        let row = self.activity.rows.iter().find(|row| row.id == id)?;
        let (agent, _) = row.grant.as_ref()?;
        let at = (self.grants.iter())
            .position(|grant| grant.agent == *agent && grant.site == row.origin)?;
        self.revoke(at)
    }

    pub fn take_activity(&mut self, log: ActivityLog) {
        if log.profile_id != self.activity.profile_id {
            self.activity_query.clear();
            self.activity_filter = ActivityFilter::All;
            self.activity_task = None;
            self.activity_page = 0;
            self.activity_open = None;
            self.activity_confirm = None;
        }
        self.activity = log;
    }

    pub fn carry_activity(&mut self, from: &SettingsState) {
        if from.activity.profile_id != self.activity.profile_id {
            return;
        }
        self.activity_query = from.activity_query.clone();
        self.activity_filter = from.activity_filter;
        self.activity_task = from.activity_task.clone();
        self.activity_page = from.activity_page;
        self.activity_open = from.activity_open;
        self.activity_confirm = from.activity_confirm.clone();
    }

    pub fn key(&mut self, key: &str, command: bool, typed: Option<&str>) -> Option<Request> {
        match key {
            "escape" => return self.escape(),
            "backspace" => self.backspace(),
            "up" | "down" if self.query.is_empty() && self.draft.is_none() => {
                let nav = SettingsRoom::ALL
                    .into_iter()
                    .filter(|r| r.parent().is_none())
                    .collect::<Vec<_>>();
                let at = nav
                    .iter()
                    .position(|room| *room == self.room.parent().unwrap_or(self.room))
                    .unwrap_or(0);
                let to = match key {
                    "up" => at.saturating_sub(1),
                    _ => (at + 1).min(nav.len() - 1),
                };
                self.open(nav[to]);
            }
            "w" if command => return Some(Request::Close),
            _ if !command => {
                if let Some(typed) = typed {
                    self.type_text(typed);
                }
            }
            _ => {}
        }
        None
    }
}

pub trait SettingsHost {
    fn cover(&self, _cx: &App) -> Option<AnyElement> {
        None
    }
    fn panel(&self, _room: SettingsRoom, _cx: &App) -> Option<AnyElement> {
        None
    }
    fn editing(&self, _window: &Window, _cx: &App) -> bool {
        false
    }
    fn search_terms(&self, _room: SettingsRoom) -> &'static str {
        ""
    }
    fn changed(&self, change: &Change, state: &SettingsState, cx: &mut App);
    fn request(&self, request: Request, cx: &mut App);
}

pub struct SettingsView {
    host: Rc<dyn SettingsHost>,
    state: SettingsState,
    focus_handle: FocusHandle,
    input: Option<Entity<TextInput>>,
    draft_anchor: Option<gpui::ScrollAnchor>,
    watching: Vec<Subscription>,
    history: Vec<(SettingsRoom, gpui::ScrollHandle)>,
    position: usize,
    scroll: gpui::ScrollHandle,
}

type Listener = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

impl SettingsView {
    pub fn new(host: Rc<dyn SettingsHost>, state: SettingsState, cx: &mut Context<Self>) -> Self {
        Self {
            host,
            state,
            focus_handle: cx.focus_handle(),
            input: None,
            draft_anchor: None,
            watching: Vec::new(),
            history: Vec::new(),
            position: 0,
            scroll: gpui::ScrollHandle::new(),
        }
    }

    fn input(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(input) = &self.input {
            return input.clone();
        }
        let input = cx.new(|cx| TextInput::new(window, cx));
        self.watching = vec![
            cx.subscribe_in(&input, window, Self::typed),
            cx.on_focus(&self.focus_handle, window, Self::focus_input),
            cx.on_focus_lost(window, Self::focus_input),
        ];
        self.input = Some(input.clone());
        input
    }

    fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.input {
            window.focus(&input.focus_handle(cx), cx);
        }
    }

    fn typed(
        &mut self,
        input: &Entity<TextInput>,
        event: &TextEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextEvent::Changed => {
                let text = input.read(cx).text().to_owned();
                if self.state.retype(&text) {
                    cx.notify();
                }
            }
            TextEvent::Submitted => {
                let change = self.state.commit();
                self.apply(change, cx);
            }
            _ => {}
        }
    }

    fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input(window, cx);
        let typing = self.state.typing();
        let typed = self.state.typed().to_owned();
        let (placeholder, label) = match typing {
            Typing::Search => ("Search settings", "Search settings"),
            Typing::Filter => (ACTIVITY_HINT, "Filter activity"),
            Typing::Draft(pref) => (draft_words(pref).0, pref.label()),
        };
        input.update(cx, |input, cx| {
            if input.text() != typed {
                input.set_text(&typed, window, cx);
            }
            input.set_placeholder(placeholder, cx);
            input.set_label(Some(label.into()), cx);
            let secret = typing == Typing::Draft(Pref::BitwardenUnlock);
            input.set_mask(secret.then_some('•'), cx);
            let _ = input.focus_handle(cx).tab_stop(typing != Typing::Search);
        });
        let drafting = matches!(typing, Typing::Draft(_));
        let began = drafting && self.draft_anchor.is_none();
        if began {
            let anchor = gpui::ScrollAnchor::for_handle(self.scroll.clone());
            anchor.scroll_to(window, cx);
            self.draft_anchor = Some(anchor);
            window.request_animation_frame();
        } else if !drafting {
            self.draft_anchor = None;
        }
        if began || self.focus_handle.is_focused(window) {
            cx.defer_in(window, Self::focus_input);
        }
    }

    fn typing_at(&self, at: Typing) -> Option<Entity<TextInput>> {
        (self.state.typing() == at)
            .then(|| self.input.clone())
            .flatten()
    }

    pub fn edit_field(
        &self,
        command: woven_text_input::EditCommand,
        perform: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        use gpui::EntityInputHandler;
        use woven_text_input::EditCommand::*;
        use wp::text::keys;
        let Some(input) = &self.input else {
            return false;
        };
        let field = input.read(cx);
        if !field.is_focused(window) || field.disabled() || field.composing() {
            return false;
        }
        let range = field.selection();
        let readable = !range.is_empty() && field.mask().is_none();
        let enabled = match command {
            SelectAll => !field.text().is_empty(),
            Copy => readable,
            _ if !field.editable() => false,
            Undo => field.buffer().can_undo(),
            Redo => field.buffer().can_redo(),
            Paste | PasteAndMatchStyle => true,
            Delete => !range.is_empty(),
            Cut | Uppercase | Lowercase | Capitalize => readable,
        };
        if !enabled || !perform {
            return enabled;
        }
        let action: Box<dyn gpui::Action> = match command {
            SelectAll => Box::new(keys::SelectAll),
            Copy => Box::new(keys::Copy),
            Cut => Box::new(keys::Cut),
            Paste | PasteAndMatchStyle => Box::new(keys::Paste),
            Delete => Box::new(keys::Delete),
            Undo => Box::new(keys::Undo),
            Redo => Box::new(keys::Redo),
            Uppercase | Lowercase | Capitalize => {
                let text = &field.text()[range.clone()];
                if let Some(replacement) = command.transformed(text)
                    && text != replacement
                {
                    input.update(cx, |field, cx| {
                        field.replace_text_in_range(None, &replacement, window, cx);
                        let end = field.selection().end;
                        field.select(range.start..end, false, window, cx);
                    });
                }
                return true;
            }
        };
        window.dispatch_action(action, cx);
        true
    }

    pub fn state(&self) -> &SettingsState {
        &self.state
    }

    pub fn composing(&self, cx: &App) -> bool {
        (self.input.as_ref()).is_some_and(|input| input.read(cx).composing())
    }

    pub fn update_state(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut SettingsState),
    ) {
        update(&mut self.state);
        cx.notify();
    }

    fn apply(&mut self, change: Option<Change>, cx: &mut Context<Self>) {
        if let Some(change) = change {
            self.host.changed(&change, &self.state, cx);
        }
        cx.notify();
    }

    fn press(&mut self, pref: Pref, cx: &mut Context<Self>) {
        let control = self.state.get(pref);
        if matches!(control, Control::Unavailable | Control::Value(_)) {
            return;
        }
        match pref {
            Pref::AddBlocked | Pref::AddLinkRule => {
                return self.update_state(cx, |s| s.begin(pref));
            }
            Pref::Blocked | Pref::Grants => return self.update_state(cx, |s| s.manage(pref)),
            Pref::Hooks => return self.update_state(cx, |s| s.begin(Pref::AddHook)),
            Pref::BitwardenUnlock => return self.update_state(cx, |s| s.begin(pref)),
            _ if SiteList::of(pref).is_some() => {
                return self.update_state(cx, |s| s.manage(pref));
            }
            _ => {}
        }
        let change = match control {
            Control::Switch(_) => self.state.toggle(pref),
            Control::Choice(..) => self.state.cycle(pref),
            _ => {
                self.host.request(Request::Pref(pref), cx);
                None
            }
        };
        self.apply(change, cx);
    }

    fn travel(&mut self, direction: isize, cx: &mut Context<Self>) {
        let to = self.position.saturating_add_signed(direction);
        let Some((room, scroll)) = self.history.get(to).cloned() else {
            return;
        };
        self.position = to;
        self.state.open(room);
        self.scroll = scroll;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if crate::skin::overlay_open(window, cx) {
            return;
        }
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let command = keystroke.modifiers.platform
            || (!cfg!(target_os = "macos") && keystroke.modifiers.control);
        let plain_command = command
            && !keystroke.modifiers.alt
            && !keystroke.modifiers.shift
            && !(keystroke.modifiers.platform && keystroke.modifiers.control);
        let typing = (self.input.as_ref()).is_some_and(|input| input.read(cx).is_focused(window));
        if plain_command && matches!(key, "[" | "]") {
            self.travel(if key == "[" { -1 } else { 1 }, cx);
            return cx.stop_propagation();
        }
        if plain_command
            && matches!(key, "f" | "k")
            && matches!(self.state.typing(), Typing::Search | Typing::Filter)
        {
            self.focus_input(window, cx);
            return cx.stop_propagation();
        }
        if (command || keystroke.modifiers.control) && !(plain_command && key == "w") {
            return;
        }
        if self.host.editing(window, cx) && !(command && key == "w") {
            if key == "escape" {
                self.focus_input(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let settings_key = matches!(key, "escape" | "up" | "down") || (command && key == "w");
        if typing && !settings_key {
            return;
        }
        if key == "space" && !keystroke.modifiers.modified() {
            return;
        }
        if key == "enter" {
            let change = self.state.commit();
            self.apply(change, cx);
            return cx.stop_propagation();
        }
        let typed = keystroke.key_char.as_deref();
        if let Some(request) = self.state.key(key, command, typed) {
            self.host.request(request, cx);
        }
        let printable = typed.is_some_and(|typed| typed.chars().any(|c| !c.is_control()));
        if !typing && !command && (printable || key == "backspace") {
            self.focus_input(window, cx);
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn listener(
        &self,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Listener {
        Box::new(cx.listener(move |view, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            act(view, cx)
        }))
    }

    fn rail(&self, theme: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let parent = self.state.room.parent();
        let on = self
            .state
            .query()
            .is_empty()
            .then(|| room_key(parent.unwrap_or(self.state.room)));
        let back = Rc::new(cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
            if let Some(parent) = view.state.room.parent() {
                view.update_state(cx, |state| state.open(parent));
            }
        }));
        let mut rail = crate::skin::rail(
            "woven-settings-rail",
            on,
            theme.ink,
            move |el, key, on| match room_of(key) {
                Some(room) => {
                    nav_item(theme, room, on, el).when(on && parent == Some(room), |el| {
                        let back = back.clone();
                        el.on_click(move |event, window, cx| back(event, window, cx))
                    })
                }
                None => el,
            },
        )
        .looping(false)
        .style_root(|el, _, _, _| el.flex_1().min_h_0().overflow_y_scroll())
        .style_part(wp::navigation::TabsPart::List, |el, _, _, _| {
            el.gap(px(RAIL_GAP))
        })
        .on_change(cx.listener(|view, key: &Key, _, cx| {
            if let Some(room) = room_of(key) {
                view.update_state(cx, |state| state.open(room))
            }
        }));
        for category in Category::ALL {
            rail = rail.slot(
                div()
                    .flex_none()
                    .px(px(10.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .text_size(px(CATEGORY_TEXT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink3))
                    .child(category.name().to_uppercase()),
            );
            for room in SettingsRoom::ALL {
                if room.category() == Some(category) {
                    built(room.name());
                    rail = rail.tab(room_key(room), room.name());
                }
            }
        }
        let about = SettingsRoom::About;
        built(about.name());
        let rail = rail
            .slot(div().flex_1())
            .slot(
                div()
                    .flex_none()
                    .h(px(8. - RAIL_GAP))
                    .border_t(px(HAIR))
                    .border_color(rgba(theme.hair)),
            )
            .tab(room_key(about), about.name());
        div()
            .flex_none()
            .w(px(RAIL_WIDTH))
            .h_full()
            .pt(px(RAIL_PAD_Y + TRAFFIC_ROOM))
            .px(px(RAIL_PAD_X))
            .pb(px(RAIL_PAD_Y))
            .flex()
            .flex_col()
            .bg(rgba(rail_tint(theme)))
            .border_r(px(HAIR))
            .border_color(rgba(theme.hair))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .pb(px(7.))
                    .child(
                        crate::button::icon_button(
                            "settings-back",
                            theme,
                            Icon::ChevronLeft,
                            "Back",
                        )
                        .disabled(self.position == 0)
                        .on_press(cx.listener(|me, _, _, cx| me.travel(-1, cx))),
                    )
                    .child(
                        crate::button::icon_button(
                            "settings-forward",
                            theme,
                            Icon::ChevronRight,
                            "Forward",
                        )
                        .disabled(self.position + 1 >= self.history.len())
                        .on_press(cx.listener(|me, _, _, cx| me.travel(1, cx))),
                    )
                    .children(self.typing_at(Typing::Search).map(|input| {
                        div()
                            .id("woven-settings-search")
                            .relative()
                            .children(crate::probe::track("settings-search", "Search settings"))
                            .flex()
                            .min_w_0()
                            .flex_1()
                            .items_center()
                            .gap(px(5.))
                            .h(px(31.))
                            .px(px(7.))
                            .rounded(px(9.))
                            .bg(rgba(theme.fill))
                            .child(icon(Icon::Search, 13., theme.ink2))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .line_height(px(17.))
                                    .text_color(rgba(theme.ink))
                                    .child(input),
                            )
                            .when(
                                !self.state.query().is_empty() && !self.composing(cx),
                                |row| {
                                    row.child(
                                        crate::button::icon_button(
                                            "settings-clear-search",
                                            theme,
                                            Icon::Close,
                                            "Clear search",
                                        )
                                        .on_press(
                                            cx.listener(|me, _, window, cx| {
                                                if !me.composing(cx) {
                                                    me.update_state(cx, |state| state.search(""));
                                                    me.focus_input(window, cx);
                                                }
                                            }),
                                        ),
                                    )
                                },
                            )
                    })),
            )
            .child(rail)
            .into_any_element()
    }

    fn end_of(
        &self,
        theme: &'static Theme,
        pref: Pref,
        control: &Control,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let pressed =
            |cx: &mut Context<Self>| self.listener(cx, move |view, cx| view.press(pref, cx));
        match control {
            Control::Unavailable => (cue_text(theme, "Unavailable").into_any_element(), false),
            Control::Switch(on) => (
                crate::skin::switch(
                    ("woven-switch", pref as usize),
                    *on,
                    theme.ink,
                    move |on, progress| toggle(theme, on, progress),
                )
                .on_change(cx.listener(move |view, _: &bool, _, cx| {
                    cx.stop_propagation();
                    view.press(pref, cx)
                }))
                .into_any_element(),
                true,
            ),
            Control::Choice(options, _) if options.len() == 1 => (
                cue_text(theme, options[0].to_string()).into_any_element(),
                false,
            ),
            Control::Choice(options, at) if pref.segmented() => {
                for option in options {
                    built(option);
                }
                let picks: Rc<[Arc<str>]> = options.clone().into();
                let segmented = crate::skin::segmented(
                    ("woven-segment", pref as usize),
                    (options.iter()).map(|option| {
                        (
                            SharedString::from(option.clone()),
                            SharedString::from(option.clone()),
                        )
                    }),
                    options.get(*at).map(|option| Key::from(option.clone())),
                    theme.ink,
                    px(7.),
                    move |pill| pill.bg(rgba(theme.lift)).shadow(lifted(theme)),
                    move |label, item| {
                        segment(theme, label, item)
                            .relative()
                            .children(crate::probe::track_with(|| {
                                (
                                    format!("settings-segment-{pref:?}-{}", item.key.as_ref())
                                        .to_lowercase()
                                        .replace(' ', "-"),
                                    item.label.clone(),
                                )
                            }))
                    },
                )
                .style_root(move |el, _, _, _| {
                    el.h(px(CONTROL))
                        .p(px(3.))
                        .gap(px(2.))
                        .rounded(px(10.))
                        .bg(rgba(theme.fill))
                })
                .on_change(cx.listener(move |view, value: &Key, _, cx| {
                    let at = picks.iter().position(|pick| **pick == **value);
                    if let Some(at) = at {
                        let change = view.state.choose(pref, at);
                        view.apply(change, cx);
                    }
                }));
                (segmented.into_any_element(), false)
            }
            Control::Choice(options, at) => {
                let slug = format!("{pref:?}").to_lowercase();
                let id = SharedString::from(format!("settings-choice-{slug}"));
                let choices: Rc<[_]> = options
                    .iter()
                    .enumerate()
                    .map(|(i, option)| {
                        woven_primitives::prelude::ItemMeta::new(
                            format!("settings-option-{slug}-{i}"),
                            option.clone(),
                        )
                    })
                    .collect();
                let value = choices.get(*at).map(|item| item.key.clone());
                if let Some(word) = options.get(*at) {
                    built(word);
                }
                let select = crate::skin::select(id.clone(), theme, choices.clone(), value);
                let select = if pref == Pref::PageZoom {
                    select.max_height(px(360.))
                } else {
                    select
                };
                let targets = (pref == Pref::LinksFromApps).then(|| self.state.link_destinations());
                let select = select.aria_label(pref.label()).on_change(cx.listener(
                    move |me, pick: &Option<Key>, _, cx| {
                        if targets
                            .as_ref()
                            .is_some_and(|targets| *targets != me.state.link_destinations())
                        {
                            cx.notify();
                            return;
                        }
                        if let Some(at) = choices
                            .iter()
                            .position(|choice| Some(&choice.key) == pick.as_ref())
                        {
                            let change = me.state.choose(pref, at);
                            me.apply(change, cx);
                        }
                    },
                ));
                let mark = crate::probe::track(id, options.get(*at).cloned().unwrap_or_default());
                (
                    div()
                        .relative()
                        .flex_none()
                        .children(mark)
                        .child(select)
                        .into_any_element(),
                    false,
                )
            }
            Control::Value(value) => (cue_text(theme, value.clone()).into_any_element(), false),
            Control::Button(words) => (
                button(theme, ("woven-button", pref as usize), words, false)
                    .on_press(pressed(cx))
                    .into_any_element(),
                true,
            ),
            Control::Buttons(buttons) => {
                let mut row = div().flex_none().flex().gap(px(6.));
                for (at, (words, target)) in buttons.iter().enumerate() {
                    let target = *target;
                    row = row.child(
                        button(
                            theme,
                            ("woven-buttons", pref as usize * 8 + at),
                            words,
                            false,
                        )
                        .on_press(self.listener(cx, move |view, cx| {
                            view.host.request(Request::Pref(target), cx)
                        })),
                    );
                }
                (row.into_any_element(), false)
            }
            Control::Add => (cue_text(theme, "›").into_any_element(), true),
        }
    }

    fn pref_row(&self, theme: &'static Theme, pref: Pref, cx: &mut Context<Self>) -> AnyElement {
        if let Some((drafted, _)) = self.state.draft()
            && drafted == pref
        {
            return self.draft_row(theme, pref, cx);
        }
        let control = self.state.get(pref);
        if control == Control::Add {
            let title: SharedString = format!("+ {}", pref.label()).into();
            return crate::skin::button(
                ("woven-pref", pref as usize),
                theme.ink,
                px(9.),
                move |_| {
                    let end = cue_text(theme, "›").into_any_element();
                    setting_row(
                        theme,
                        ("woven-add", pref as usize),
                        title.clone(),
                        None,
                        None,
                        Some(end),
                    )
                    .text_color(rgba(theme.ink2))
                },
            )
            .style_root(move |el, _, _, _| {
                el.relative()
                    .w_full()
                    .children(crate::probe::track_with(|| {
                        (
                            format!("settings-row-{pref:?}").to_lowercase(),
                            pref.label(),
                        )
                    }))
            })
            .on_press(self.listener(cx, move |view, cx| view.press(pref, cx)))
            .into_any_element();
        }
        let (end, clicks) = self.end_of(theme, pref, &control, cx);
        let row = setting_row(
            theme,
            ("woven-pref", pref as usize),
            self.state.title(pref),
            self.state.cue(pref),
            None,
            Some(end),
        )
        .relative()
        .children(crate::probe::track_with(|| {
            let slug = format!("{pref:?}").to_lowercase();
            (format!("settings-row-{slug}"), pref.label())
        }));
        match clicks {
            true => row
                .cursor_pointer()
                .on_click(self.listener(cx, move |view, cx| view.press(pref, cx)))
                .into_any_element(),
            false => row.into_any_element(),
        }
    }

    fn draft_row(&self, theme: &'static Theme, pref: Pref, cx: &mut Context<Self>) -> AnyElement {
        let act = draft_words(pref).1;
        let issue = self.state.draft_issue();
        let field = div()
            .flex_1()
            .min_w_0()
            .h(px(CONTROL))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .bg(rgba(theme.fill))
            .border(px(HAIR))
            .border_color(rgba(theme.hair))
            .text_size(px(12.5))
            .text_color(rgba(theme.ink))
            .children(self.typing_at(Typing::Draft(pref)));
        let event = (pref == Pref::AddHook).then(|| {
            dropdown(
                theme,
                "woven-hook-event",
                self.state.hook_event().label(),
                Icon::ChevronDown,
                CONTROL,
            )
            .on_press(self.listener(cx, |view, cx| {
                view.update_state(cx, SettingsState::next_hook_event)
            }))
        });
        let row =
            div()
                .id(("woven-draft", pref as usize))
                .anchor_scroll(self.draft_anchor.clone())
                .w_full()
                .min_h(px(ROW))
                .py(px(ROW_PAD))
                .flex()
                .items_center()
                .gap(px(ROW_GAP))
                .children(event)
                .child(field)
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(6.))
                        .child(
                            button(
                                theme,
                                ("woven-draft-cancel", pref as usize),
                                "Cancel",
                                false,
                            )
                            .on_press(self.listener(cx, |view, cx| {
                                view.update_state(cx, SettingsState::cancel)
                            })),
                        )
                        .child(
                            button(theme, ("woven-draft-add", pref as usize), act, true)
                                .disabled(issue.is_some())
                                .on_press(self.listener(cx, |view, cx| {
                                    let change = view.state.commit();
                                    view.apply(change, cx);
                                })),
                        ),
                );
        let Some(issue) = issue else {
            return row.into_any_element();
        };
        let hint = div()
            .relative()
            .pb(px(ROW_PAD))
            .text_size(px(12.))
            .text_color(rgba(theme.ink2))
            .children(crate::probe::track("settings-draft-hint", issue))
            .child(issue);
        div().w_full().child(row).child(hint).into_any_element()
    }

    fn profile_rows(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (at, profile) in self.state.profiles().iter().enumerate() {
            let count = self.state.spaces_of(&profile.name).len();
            let cue = match count {
                0 => "No Spaces yet".to_owned(),
                1 => "1 Space".to_owned(),
                n => format!("{n} Spaces"),
            };
            let name = profile.name.clone();
            let delete = button(theme, ("woven-profile-delete", at), "Delete…", false).on_press(
                self.listener(cx, move |view, cx| {
                    view.host.request(Request::DeleteProfile(name.clone()), cx)
                }),
            );
            rows.push(
                setting_row(
                    theme,
                    ("woven-profile", at),
                    profile.name.to_string(),
                    Some(cue),
                    None,
                    Some(delete.into_any_element()),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn provider_rows(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (at, provider) in self.state.providers.iter().enumerate() {
            let name = provider.name.clone();
            let color = provider.maker().map_or(theme.fill2, |(_, color)| color);
            let emblem = match provider.mark() {
                Some((path, side)) => svg()
                    .path(path)
                    .size(px(side))
                    .text_color(rgba(0xFFFFFFFF))
                    .into_any_element(),
                None => {
                    let initial: String = provider.name.chars().take(1).collect();
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xFFFFFFFF))
                        .child(initial)
                        .into_any_element()
                }
            };
            let tile = div()
                .flex_none()
                .size(px(TILE))
                .rounded(px(8.))
                .bg(rgba(color))
                .flex()
                .items_center()
                .justify_center()
                .child(emblem);
            let probed = crate::probe::track_with(|| {
                let id = provider.name.to_lowercase().replace(' ', "-");
                (format!("provider-{id}"), provider.action())
            });
            let action = div().flex_none().relative().children(probed).child(
                button(theme, ("woven-provider", at), provider.action(), false).on_press(
                    self.listener(cx, move |view, cx| {
                        view.host.request(Request::Provider(name.clone()), cx)
                    }),
                ),
            );
            rows.push(
                setting_row(
                    theme,
                    ("woven-provider-row", at),
                    provider.title(),
                    Some(provider.cue().to_string()),
                    Some(tile.into_any_element()),
                    Some(action.into_any_element()),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn rule_rows(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (at, rule) in self.state.link_rules.iter().enumerate() {
            let targets = self.state.link_destinations();
            let id = SharedString::from(format!("settings-rule-destination-{at}"));
            let choices: Rc<[_]> = targets
                .iter()
                .enumerate()
                .map(|(i, (_, label))| {
                    wp::prelude::ItemMeta::new(
                        format!("settings-rule-option-{at}-{i}"),
                        label.clone(),
                    )
                })
                .collect();
            let selected = targets.iter().position(|(id, _)| *id == rule.space);
            let value = selected.map(|i| choices[i].key.clone());
            let label: Arc<str> = selected.map(|i| targets[i].1.clone()).unwrap_or_else(|| {
                if rule.space == LITTLE {
                    "The Space in front".into()
                } else {
                    "Missing Space".into()
                }
            });
            let cue = match rule.space {
                LITTLE if !self.state.prefs.little_windows => " · Little Window is off".to_owned(),
                _ if selected.is_none() => " · Skipped until you choose a Space".to_owned(),
                _ => self
                    .state
                    .spaces()
                    .iter()
                    .find(|s| s.id == rule.space)
                    .map_or_else(String::new, |s| format!(" · {}", s.profile)),
            };
            let old = rule.clone();
            let select = crate::skin::select(id.clone(), theme, choices.clone(), value)
                .aria_label(format!("Destination for rule {}", at + 1))
                .placeholder(label.clone())
                .on_change(cx.listener(move |view, key: &Option<Key>, _, cx| {
                    if let Some(i) = choices
                        .iter()
                        .position(|choice| Some(&choice.key) == key.as_ref())
                    {
                        let change = view.state.set_rule_space(at, &old, targets[i].0);
                        view.apply(change, cx);
                    }
                }));
            let old = rule.clone();
            let remove = button(theme, ("woven-rule-remove", at), "Remove", false).on_press(
                self.listener(cx, move |view, cx| {
                    if view.state.link_rules.get(at) == Some(&old) {
                        let change = view.state.remove_rule(at);
                        view.apply(change, cx);
                    }
                }),
            );
            let end = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .children(crate::probe::track(id, label))
                        .child(select),
                )
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .children(crate::probe::track(
                            format!("settings-rule-remove-{at}"),
                            "Remove",
                        ))
                        .child(remove),
                );
            rows.push(
                setting_row(
                    theme,
                    ("woven-rule", at),
                    rule.text.clone(),
                    Some(format!("{}{cue}", rule.condition.title())),
                    None,
                    Some(end.into_any_element()),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn hook_rows(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        for (at, hook) in self.state.hooks.iter().enumerate() {
            let remove = button(theme, ("woven-hook-remove", at), "Remove", false).on_press(
                self.listener(cx, move |view, cx| {
                    let change = view.state.remove_hook(at);
                    view.apply(change, cx);
                }),
            );
            rows.push(
                setting_row(
                    theme,
                    ("woven-hook", at),
                    hook.command.to_string(),
                    Some(hook.cue()),
                    None,
                    Some(remove.into_any_element()),
                )
                .into_any_element(),
            );
        }
        rows
    }

    fn managed_rows(
        &self,
        theme: &'static Theme,
        pref: Pref,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if pref == Pref::Hooks {
            return self.hook_rows(theme, cx);
        }
        if self.state.managing() != Some(pref) {
            return Vec::new();
        }
        let mut rows = Vec::new();
        match pref {
            Pref::Blocked => {
                let (blocked, marked) = (self.state.blocked(), self.state.sensitive());
                let listed = (blocked.iter().map(|site| (site, "Off limits")))
                    .chain(marked.iter().map(|site| (site, "Sensitive")));
                for (at, (site, list)) in listed.enumerate() {
                    let remove = button(theme, ("woven-blocked-remove", at), "Remove", false)
                        .on_press(self.listener(cx, move |view, cx| {
                            let change = view.state.unblock(at);
                            view.apply(change, cx);
                        }));
                    rows.push(
                        setting_row(
                            theme,
                            ("woven-blocked", at),
                            site.to_string(),
                            Some(list.to_string()),
                            None,
                            Some(remove.into_any_element()),
                        )
                        .into_any_element(),
                    );
                }
            }
            Pref::Grants => {
                for (at, grant) in self.state.grants.iter().enumerate() {
                    let action = grant.action();
                    let revoke = button(theme, ("woven-grant-revoke", at), action, false).on_press(
                        self.listener(cx, move |view, cx| {
                            let change = view.state.revoke(at);
                            view.apply(change, cx);
                        }),
                    );
                    rows.push(
                        setting_row(
                            theme,
                            ("woven-grant", at),
                            grant.site.to_string(),
                            Some(grant.cue()),
                            None,
                            Some(revoke.into_any_element()),
                        )
                        .into_any_element(),
                    );
                }
            }
            _ => {
                let Some(list) = SiteList::of(pref) else {
                    return rows;
                };
                for (at, listed) in self.state.listed_sites(list).iter().enumerate() {
                    let take_back =
                        button(theme, ("woven-listed-remove", at), list.action(), false).on_press(
                            self.listener(cx, move |view, cx| {
                                let change = view.state.ungrant(list, at);
                                view.apply(change, cx);
                            }),
                        );
                    rows.push(
                        setting_row(
                            theme,
                            ("woven-listed", at),
                            listed.site.to_string(),
                            Some(listed.cue.to_string()).filter(|cue| !cue.is_empty()),
                            None,
                            Some(take_back.into_any_element()),
                        )
                        .into_any_element(),
                    );
                }
            }
        }
        rows
    }

    fn leading_rows(
        &self,
        theme: &'static Theme,
        room: SettingsRoom,
        group: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match (room, group) {
            (SettingsRoom::SpacesProfiles, PROFILES) if self.host.panel(room, cx).is_none() => {
                self.profile_rows(theme, cx)
            }
            (SettingsRoom::Providers, "Connected accounts") => self.provider_rows(theme, cx),
            (SettingsRoom::LinkRouting, "Rules") => self.rule_rows(theme, cx),
            (SettingsRoom::Shortcuts, group) => (SHORTCUTS.iter().enumerate())
                .filter(|(_, (of, _, _))| *of == group)
                .map(|(at, (_, action, keys))| {
                    setting_row(
                        theme,
                        ("woven-shortcut", at),
                        *action,
                        None,
                        None,
                        Some(kbd(theme, keys).into_any_element()),
                    )
                    .into_any_element()
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn room_sections(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let room = self.state.room;
        if room == SettingsRoom::About {
            return vec![self.about_card(theme, cx)];
        }
        let mut sections = Vec::new();
        if room == SettingsRoom::General {
            let links = SettingsRoom::ALL
                .into_iter()
                .filter(|target| target.parent() == Some(room))
                .map(|target| self.room_link(theme, target, cx));
            sections.push(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(links)
                    .into_any_element(),
            );
        }
        let panel = self.host.panel(room, cx);
        let devices = room == SettingsRoom::SyncAccount && panel.is_some();
        let has_panel = panel.is_some();
        let bindings = room == SettingsRoom::Shortcuts && panel.is_some();
        sections.extend(panel);
        if room == SettingsRoom::ActivityLog {
            sections.extend(self.activity(theme, cx));
            return sections;
        }
        if room == SettingsRoom::LinkRouting {
            sections.push(note(theme, LINK_ROUTING_INTRO, 13.).into_any_element());
        }
        for group in room.groups() {
            if bindings && group != &"Keys" {
                continue;
            }
            if devices {
                continue;
            }
            let mut rows = self.leading_rows(theme, room, group, cx);
            for pref in self.state.prefs_in(room, group) {
                if has_panel && pref.in_panel() {
                    continue;
                }
                rows.push(self.pref_row(theme, pref, cx));
                if pref == Pref::Threads {
                    rows.push(self.pref_row(theme, Pref::ThreadAccess, cx));
                }
                rows.extend(self.managed_rows(theme, pref, cx));
            }
            if rows.is_empty() {
                continue;
            }
            let label = room.labels(group).then_some(*group);
            sections.push(section(theme, label, rows));
            if room == SettingsRoom::SyncAccount && self.state.account.is_some() {
                sections.push(note(theme, SELF_HOST_NOTE, 12.).into_any_element());
            }
        }
        sections
    }

    fn about_card(&self, theme: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let version = self.state.version_line();
        built(&version);
        let updates = &self.state.updates;
        let action =
            updates.action.map(|(offered, label)| {
                div()
                    .flex_none()
                    .relative()
                    .children(crate::probe::track("settings-row-checknow", label))
                    .child(button(theme, "woven-check-updates", label, true).on_press(
                        self.listener(cx, move |view, cx| {
                            if view.state.updates.action == Some((offered, label)) {
                                view.host.request(Request::Update(offered), cx);
                            }
                        }),
                    ))
            });
        let header = div()
            .flex()
            .items_center()
            .gap(px(18.))
            .child(
                div()
                    .flex_none()
                    .size(px(MARK_TILE))
                    .rounded(px(CARD_RADIUS))
                    .bg(rgba(MARK_PAPER))
                    .border(px(HAIR))
                    .border_color(rgba(0x1616181A))
                    .shadow(vec![BoxShadow {
                        color: rgba(0x00000047).into(),
                        offset: point(px(0.), px(10.)),
                        blur_radius: px(28.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(trefoil(MARK, MARK_INK)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(theme.ink))
                            .child("Woven"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgba(theme.ink3))
                            .child(SharedString::from(version)),
                    )
                    .children(updates.status.clone().map(|message| {
                        built(&message);
                        div()
                            .text_size(px(13.))
                            .text_color(rgba(theme.ink2))
                            .child(message)
                    })),
            )
            .children(action);
        let mut rows = Vec::new();
        for group in SettingsRoom::About.groups() {
            for pref in self.state.prefs_in(SettingsRoom::About, group) {
                rows.push(self.pref_row(theme, pref, cx));
            }
        }
        div()
            .flex_none()
            .pt(px(SECTION_TOP))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(header)
            .child(
                div()
                    .pt(px(14.))
                    .flex()
                    .flex_col()
                    .border_t(px(HAIR))
                    .border_color(rgba(theme.hair))
                    .children(divided(theme, rows)),
            )
            .into_any_element()
    }

    fn activity(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let state = &self.state;
        let search = div()
            .flex_1()
            .min_w_0()
            .h(px(FILTER))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(10.))
            .bg(rgba(theme.fill))
            .border(px(HAIR))
            .border_color(rgba(theme.hair))
            .text_size(px(12.5))
            .text_color(rgba(theme.ink))
            .child(icon(Icon::Search, 13., theme.ink3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .children(self.typing_at(Typing::Filter)),
            );
        let shown = state.activity_shown();
        let total = shown.len();
        let bar = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(search)
            .child(self.activity_filter(theme, cx))
            .child(
                crate::button::button(
                    "settings-activity-export",
                    theme,
                    "Export…",
                    crate::button::Weight::Plain,
                )
                .disabled(total == 0)
                .on_press(self.listener(cx, |view, cx| {
                    view.update_state(cx, SettingsState::review_export)
                })),
            )
            .child(
                crate::button::button(
                    "settings-activity-clear",
                    theme,
                    "Clear…",
                    crate::button::Weight::Plain,
                )
                .disabled(total == 0)
                .on_press(self.listener(cx, |view, cx| {
                    view.update_state(cx, SettingsState::review_clear)
                })),
            )
            .into_any_element();
        let scope = format!("{} · {}", state.activity_scope(), entries(total));
        let about = div()
            .flex_none()
            .mt(px(-8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(px(12.))
            .text_color(rgba(theme.ink3))
            .child(
                div()
                    .relative()
                    .children(crate::probe::track(
                        "settings-activity-scope",
                        scope.clone(),
                    ))
                    .child(scope),
            )
            .child(ACTIVITY_NOTE)
            .into_any_element();
        let mut sections = vec![bar, about];
        if state.activity_task().is_some() {
            sections.push(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(cue_text(theme, "Showing one task"))
                    .child(
                        crate::button::button(
                            "settings-activity-every-task",
                            theme,
                            "Show all tasks",
                            crate::button::Weight::Quiet,
                        )
                        .on_press(self.listener(cx, |view, cx| {
                            view.update_state(cx, SettingsState::show_every_task)
                        })),
                    )
                    .into_any_element(),
            );
        }
        sections.extend(self.activity_confirm(theme, cx));
        let rows: Vec<AnyElement> = match shown.is_empty() {
            true => {
                let words = match (
                    state.activity.profile.is_empty(),
                    state.activity.rows.is_empty(),
                    state.activity_task().is_some(),
                ) {
                    (true, _, _) => "Open a window in a profile to see its activity",
                    (false, true, _) => "No agent activity in this profile yet",
                    (false, false, true) => "No activity for this task in this profile",
                    (false, false, false) => "No matching activity",
                };
                vec![
                    setting_row(theme, "woven-activity-empty", words, None, None, None)
                        .text_color(rgba(theme.ink3))
                        .into_any_element(),
                ]
            }
            false => (state.activity_paged().into_iter())
                .map(|row| self.activity_row(theme, row, cx))
                .collect(),
        };
        sections.push(section(theme, None, rows));
        let pages = state.activity_pages();
        if pages > 1 {
            let page = state.activity_page();
            let from = page * ACTIVITY_PAGE + 1;
            let to = ((page + 1) * ACTIVITY_PAGE).min(total);
            let range = format!("{from}–{to} of {total}");
            sections.push(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        cue_text(theme, range.clone())
                            .relative()
                            .children(crate::probe::track("settings-activity-page", range)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                crate::button::button(
                                    "settings-activity-newer",
                                    theme,
                                    "Newer",
                                    crate::button::Weight::Plain,
                                )
                                .disabled(page == 0)
                                .on_press(self.listener(
                                    cx,
                                    |view, cx| {
                                        view.update_state(cx, |state| state.page_activity(-1))
                                    },
                                )),
                            )
                            .child(
                                crate::button::button(
                                    "settings-activity-older",
                                    theme,
                                    "Older",
                                    crate::button::Weight::Plain,
                                )
                                .disabled(page + 1 >= pages)
                                .on_press(self.listener(
                                    cx,
                                    |view, cx| {
                                        view.update_state(cx, |state| state.page_activity(1))
                                    },
                                )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        sections
    }

    fn activity_filter(&self, theme: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let picks: Rc<[wp::prelude::ItemMeta]> = (ActivityFilter::ALL.iter().enumerate())
            .map(|(at, filter)| {
                wp::prelude::ItemMeta::new(format!("settings-activity-filter-{at}"), filter.label())
            })
            .collect();
        let chosen = self.state.activity_filter;
        built(chosen.label());
        let value = picks.get(chosen.index()).map(|item| item.key.clone());
        let select = crate::skin::select("settings-activity-filter", theme, picks.clone(), value)
            .aria_label("Show")
            .on_change(cx.listener(move |view, pick: &Option<Key>, _, cx| {
                let at = picks
                    .iter()
                    .position(|item| Some(&item.key) == pick.as_ref());
                if let Some(at) = at {
                    view.update_state(cx, |state| state.filter_activity(ActivityFilter::ALL[at]));
                }
            }));
        div()
            .relative()
            .flex_none()
            .children(crate::probe::track(
                "settings-activity-filter",
                chosen.label(),
            ))
            .child(select)
            .into_any_element()
    }

    fn activity_confirm(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, cue, act, ready) = match self.state.activity_confirm()? {
            ActivityConfirm::Clear(clear) => {
                let count = clear.ids.len();
                let title = match count {
                    0 => "Nothing here can be cleared".to_string(),
                    _ => format!("Clear {}?", entries(count)),
                };
                let kept = match clear.kept {
                    0 => String::new(),
                    kept => format!(" {} will remain in task history.", entries(kept)),
                };
                let cue = format!("{}.{kept} {CLEAR_KEEPS}", clear.scope);
                (title, cue, "Clear", count > 0)
            }
            ActivityConfirm::Export(export) => {
                let title = format!("Export {}?", entries(export.rows.len()));
                (
                    title,
                    format!("{}. {EXPORT_HOLDS}", export.scope),
                    "Export…",
                    true,
                )
            }
        };
        let probe = title.clone();
        let actions = div()
            .flex_none()
            .flex()
            .gap(px(6.))
            .child(
                crate::button::button(
                    "settings-activity-cancel",
                    theme,
                    "Cancel",
                    crate::button::Weight::Plain,
                )
                .on_press(self.listener(cx, |view, cx| {
                    view.update_state(cx, SettingsState::cancel_activity)
                })),
            )
            .child(
                crate::button::button(
                    "settings-activity-confirm",
                    theme,
                    act,
                    crate::button::Weight::Quiet,
                )
                .disabled(!ready)
                .on_press(self.listener(cx, |view, cx| {
                    let request = view.state.confirm_activity();
                    if let Some(request) = request {
                        view.host.request(request, cx);
                    }
                    cx.notify();
                })),
            );
        let row = setting_row(
            theme,
            "woven-activity-confirm",
            title,
            Some(cue),
            None,
            Some(actions.into_any_element()),
        )
        .relative()
        .children(crate::probe::track("settings-activity-review", probe));
        Some(section(theme, None, vec![row.into_any_element()]))
    }

    fn activity_row(
        &self,
        theme: &'static Theme,
        row: &ActivityRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let open = self.state.activity_open() == Some(id);
        let end = div()
            .flex_none()
            .text_size(px(11.5))
            .text_color(rgba(theme.ink3))
            .child(format!("{} {}", row.when, if open { "⌄" } else { "›" }))
            .into_any_element();
        let line = setting_row(
            theme,
            ("woven-activity", id as usize),
            row.title(),
            Some(row.cue()),
            None,
            Some(end),
        )
        .relative()
        .children(crate::probe::track_with(|| {
            (format!("settings-activity-row-{id}"), row.title())
        }))
        .cursor_pointer()
        .on_click(self.listener(cx, move |view, cx| {
            view.update_state(cx, |state| state.toggle_activity(id))
        }));
        let detail = open.then(|| {
            let facts = row.details().map(|(label, value)| {
                div()
                    .flex()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(120.))
                            .text_color(rgba(theme.ink3))
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(rgba(theme.ink2))
                            .child(value),
                    )
            });
            let granted = (row.grant.as_ref()).filter(|(agent, _)| {
                (self.state.grants.iter())
                    .any(|grant| grant.agent == *agent && grant.site == row.origin)
            });
            let revoke = granted.map(|(_, may)| {
                let words = if *may {
                    "Revoke site permission"
                } else {
                    "Remove site rule"
                };
                div().pt(px(4.)).child(
                    crate::button::button(
                        SharedString::from(format!("settings-activity-revoke-{id}")),
                        theme,
                        words,
                        crate::button::Weight::Plain,
                    )
                    .on_press(self.listener(cx, move |view, cx| {
                        let change = view.state.revoke_shown(id);
                        view.apply(change, cx);
                    })),
                )
            });
            div()
                .relative()
                .children(crate::probe::track_with(|| {
                    (format!("settings-activity-detail-{id}"), row.title())
                }))
                .pb(px(ROW_PAD))
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(ROW_CUE))
                .children(facts)
                .children(revoke)
        });
        div()
            .flex()
            .flex_col()
            .child(line)
            .children(detail)
            .into_any_element()
    }

    fn room_link(
        &self,
        theme: &'static Theme,
        target: SettingsRoom,
        cx: &Context<Self>,
    ) -> AnyElement {
        let back = self.state.room.parent() == Some(target);
        let label = if back {
            format!("‹ {}", target.name())
        } else {
            format!("{} ›", target.name())
        };
        let kind = if back { "back" } else { "room" };
        let id = SharedString::from(format!("settings-{kind}-{}", room_key(target)));
        let weight = if back {
            crate::button::Weight::Plain
        } else {
            crate::button::Weight::Quiet
        };
        action(id, theme, label, weight)
            .on_press(
                cx.listener(move |view, _, _, cx| {
                    view.update_state(cx, |state| state.open(target))
                }),
            )
            .into_any_element()
    }

    fn room_control(&self, theme: &'static Theme, cx: &Context<Self>) -> Option<AnyElement> {
        let room = self.state.room;
        if !self.state.query().trim().is_empty() || room == SettingsRoom::General {
            return None;
        }
        if room.parent().unwrap_or(room) == SettingsRoom::Capabilities {
            let tabs = [
                ("capabilities-integration", "Integration"),
                ("capabilities-capabilities", "Skills"),
                ("capabilities-mcps", "MCPs"),
            ];
            let selected = match room {
                SettingsRoom::Integration => tabs[0].0,
                SettingsRoom::Mcps => tabs[2].0,
                _ => tabs[1].0,
            };
            return Some(
                choice_bar(theme, "capabilities-tabs", "Capabilities", tabs, selected)
                    .on_change(cx.listener(|view, key: &Key, _, cx| {
                        if let Some(target) = key
                            .strip_prefix("capabilities-")
                            .and_then(SettingsRoom::from_slug)
                        {
                            view.update_state(cx, |state| state.open(target));
                        }
                    }))
                    .into_any_element(),
            );
        }
        room.parent()
            .or_else(|| {
                SettingsRoom::ALL
                    .into_iter()
                    .find(|target| target.parent() == Some(room))
            })
            .map(|target| self.room_link(theme, target, cx))
    }

    fn pane(&self, theme: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let (title, sections): (SharedString, Vec<AnyElement>) = match self.state.results() {
            Some(found) => {
                let mut sections = Vec::new();
                let query = self.state.query().trim().to_lowercase();
                for room in SettingsRoom::ALL {
                    let mut rows = Vec::new();
                    let in_panel = found
                        .iter()
                        .any(|pref| pref.room() == room && pref.in_panel())
                        && self.host.panel(room, cx).is_some();
                    let keywords =
                        format!("{} {}", room.name(), self.host.search_terms(room)).to_lowercase();
                    if in_panel
                        || (!query.is_empty()
                            && query.split_whitespace().all(|word| keywords.contains(word)))
                    {
                        rows.push(
                            disclosure(
                                theme,
                                ("settings-result", room as usize),
                                format!("Open {}", room.name()),
                                None,
                                None,
                            )
                            .on_press(cx.listener(move |me, _, _, cx| {
                                me.update_state(cx, |state| state.open(room))
                            }))
                            .into_any_element(),
                        );
                    }
                    for &pref in found
                        .iter()
                        .filter(|pref| pref.room() == room && !(in_panel && pref.in_panel()))
                    {
                        rows.push(self.pref_row(theme, pref, cx));
                        if self.state.managing() == Some(pref) {
                            rows.extend(self.managed_rows(theme, pref, cx));
                            if pref == Pref::Blocked && !found.contains(&Pref::AddBlocked) {
                                rows.push(self.pref_row(theme, Pref::AddBlocked, cx));
                            }
                        }
                    }
                    if !rows.is_empty() {
                        sections.push(section(theme, Some(room.name()), rows));
                    }
                }
                let query = self.state.query().trim();
                let title = match sections.is_empty() {
                    true => format!("No settings match “{query}”"),
                    false => format!("Results for “{query}”"),
                };
                (title.into(), sections)
            }
            None => (
                if self.state.room.parent() == Some(SettingsRoom::Capabilities) {
                    SettingsRoom::Capabilities
                } else {
                    self.state.room
                }
                .name()
                .into(),
                self.room_sections(theme, cx),
            ),
        };
        div()
            .id("woven-settings-pane")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px(px(PANE_PAD_X))
            .py(px(PANE_PAD_Y))
            .flex()
            .flex_col()
            .gap(px(PANE_GAP))
            .child(
                div()
                    .flex_none()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .min_h(px(CONTROL))
                    .text_size(px(TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink))
                    .child(div().min_w_0().flex_1().child(title))
                    .children(self.room_control(theme, cx)),
            )
            .children(sections)
            .into_any_element()
    }
}

const ACTIVITY_HINT: &str = "Filter by site, agent, or action…";
const ACTIVITY_NOTE: &str = "Only this profile’s activity. Private tasks never appear. Sites show as host names; prompts, page addresses, form contents and sign-in details are never kept here.";
const CLEAR_KEEPS: &str = "This clears the local Activity log for these entries. Tasks, saved history, permissions and other profiles don’t change.";
const EXPORT_HOLDS: &str =
    "Saves a new text file with time, agent, site, action, decision, result and access level only.";

fn entries(count: usize) -> String {
    match count {
        1 => "1 entry".into(),
        count => format!("{count} entries"),
    }
}

fn draft_words(pref: Pref) -> (&'static str, &'static str) {
    match pref {
        Pref::AddLinkRule => ("github.com", "Add"),
        Pref::AddHook => ("~/bin/on-agent-event.sh", "Add"),
        Pref::BitwardenUnlock => ("Master password, or empty to forget it", "Save"),
        _ => ("bank.example", "Block"),
    }
}

fn built(label: &str) {
    #[cfg(test)]
    crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_owned()));
    #[cfg(not(test))]
    let _ = label;
}

fn inset_top(color: u32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(1.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }
}

fn lifted(theme: &Theme) -> Vec<BoxShadow> {
    vec![inset_top(theme.lift_line), line(theme.lift_line)]
}

fn rail_tint(theme: &Theme) -> u32 {
    match glass::dark(theme) {
        true => 0xFFFFFF05,
        false => 0x0F172A05,
    }
}

fn divided(theme: &Theme, rows: Vec<AnyElement>) -> Vec<AnyElement> {
    let last = rows.len().saturating_sub(1);
    (rows.into_iter().enumerate())
        .map(|(at, row)| {
            div()
                .when(at < last, |it| {
                    it.border_b(px(HAIR)).border_color(rgba(theme.hair))
                })
                .child(row)
                .into_any_element()
        })
        .collect()
}

pub fn section(theme: &Theme, label: Option<&str>, rows: Vec<AnyElement>) -> AnyElement {
    group_surface(theme)
        .children(label.map(|label| heading(label.to_owned()).flex_none().mb(px(GROUP_GAP))))
        .children(divided(theme, rows))
        .into_any_element()
}

fn note(theme: &Theme, words: &'static str, size: f32) -> gpui::Div {
    div()
        .flex_none()
        .mt(px(-8.))
        .text_size(px(size))
        .text_color(rgba(theme.ink3))
        .child(words)
}

pub fn setting_row(
    theme: &Theme,
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    cue: Option<String>,
    lead: Option<AnyElement>,
    end: Option<AnyElement>,
) -> gpui::Stateful<gpui::Div> {
    let title = title.into();
    built(&title);
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(ROW_TITLE))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .children(cue.map(|cue| {
            div()
                .text_size(px(ROW_CUE))
                .line_height(relative(1.4))
                .text_color(rgba(theme.ink2))
                .child(SharedString::from(cue))
        }));
    div()
        .id(id)
        .w_full()
        .min_h(px(ROW))
        .py(px(ROW_PAD))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(ROW_GAP))
        .text_color(rgba(theme.ink))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(11.))
                .children(lead)
                .child(words),
        )
        .children(end)
}

fn cue_text(theme: &Theme, words: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(CONTROL_TEXT))
        .text_color(rgba(theme.ink3))
        .child(words.into())
}

fn button(
    theme: &'static Theme,
    id: impl Into<ElementId>,
    words: &'static str,
    primary: bool,
) -> wp::controls::Button {
    built(words);
    let (bg, ink, weight) = match primary {
        true => (theme.button, theme.button_ink, FontWeight::SEMIBOLD),
        false => (theme.fill2, theme.ink, FontWeight::MEDIUM),
    };
    crate::skin::button(id, theme.ink, px(9.), move |_| {
        div()
            .h(px(CONTROL))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .bg(rgba(bg))
            .text_size(px(CONTROL_TEXT))
            .font_weight(weight)
            .text_color(rgba(ink))
            .whitespace_nowrap()
            .child(words)
    })
}

fn dropdown(
    theme: &'static Theme,
    id: impl Into<ElementId>,
    words: &str,
    chevron: Icon,
    height: f32,
) -> wp::controls::Button {
    let words = SharedString::from(words.to_owned());
    crate::skin::button(id, theme.ink, px(9.), move |_| {
        div()
            .h(px(height))
            .min_w(px(DROPDOWN))
            .px(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .rounded(px(9.))
            .bg(rgba(theme.fill2))
            .text_size(px(CONTROL_TEXT))
            .text_color(rgba(theme.ink))
            .child(words.clone())
            .child(icon(chevron, 11., theme.ink3))
    })
}

fn segment(
    theme: &'static Theme,
    label: gpui::Stateful<gpui::Div>,
    item: &wp::controls::SegmentedItem,
) -> gpui::Stateful<gpui::Div> {
    label
        .h(px(SEGMENT))
        .px(px(11.))
        .flex()
        .items_center()
        .rounded(px(7.))
        .text_size(px(CONTROL_TEXT))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(match item.selected {
            true => theme.ink,
            false => theme.ink2,
        }))
}

fn room_key(room: SettingsRoom) -> Key {
    format!("{room:?}").to_lowercase().into()
}

fn room_of(key: &Key) -> Option<SettingsRoom> {
    (SettingsRoom::ALL.into_iter()).find(|room| room_key(*room) == *key)
}

fn nav_item(
    theme: &'static Theme,
    room: SettingsRoom,
    on: bool,
    el: Stateful<gpui::Div>,
) -> Stateful<gpui::Div> {
    el.relative()
        .children(crate::probe::track_with(|| {
            (format!("settings-room-{}", room_key(room)), room.name())
        }))
        .flex_none()
        .h(px(NAV_ITEM))
        .child(div().absolute().left(px(10.)).child(icon(
            room.icon(),
            15.,
            if on { theme.ink } else { theme.ink2 },
        )))
        .pl(px(34.))
        .pr(px(10.))
        .flex()
        .items_center()
        .rounded(px(9.))
        .text_size(px(NAV_TEXT))
        .text_color(rgba(match on {
            true => theme.ink,
            false => theme.ink2,
        }))
        .map(|item| match on {
            true => item
                .bg(rgba(theme.lift))
                .shadow(lifted(theme))
                .font_weight(FontWeight::MEDIUM),
            false => item.hover(|item| item.bg(rgba(theme.fill))),
        })
}

fn kbd(theme: &Theme, keys: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(rgba(theme.fill2))
        .text_size(px(11.))
        .font_family("Menlo")
        .text_color(rgba(theme.ink2))
        .child(keys)
}

fn knob_off(theme: &Theme) -> u32 {
    match glass::dark(theme) {
        true => theme.ink2,
        false => 0xFFFFFFFF,
    }
}

pub fn toggle(theme: &Theme, on: bool, progress: f32) -> gpui::Div {
    switch_of(
        theme,
        on,
        progress,
        (SWITCH_WIDTH, SWITCH_HEIGHT, KNOB),
        knob_off(theme),
    )
}

pub fn switch(theme: &'static Theme, on: bool) -> gpui::Div {
    let progress = match on {
        true => 1.,
        false => 0.,
    };
    switch_of(theme, on, progress, (30., 18., 14.), theme.lift)
}

fn switch_of(
    theme: &Theme,
    on: bool,
    progress: f32,
    (width, height, knob): (f32, f32, f32),
    off: u32,
) -> gpui::Div {
    let inset = (height - knob) / 2.;
    let travel = width - knob - inset * 2.;
    div()
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(height / 2.))
        .bg(rgba(match on {
            true => theme.ink,
            false => theme.fill2,
        }))
        .child(
            div()
                .absolute()
                .top(px(inset))
                .left(px(inset + travel * progress))
                .size(px(knob))
                .rounded_full()
                .bg(rgba(match on {
                    true => theme.glass_solid,
                    false => off,
                }))
                .shadow(vec![line(theme.lift_line)]),
        )
}

fn trefoil_at(t: f32) -> [f32; 3] {
    [
        t.sin() + 2. * (2. * t).sin(),
        t.cos() - 2. * (2. * t).cos(),
        -(3. * t).sin(),
    ]
}

pub fn trefoil_strands(samples: usize) -> Vec<Vec<[f32; 2]>> {
    let tau = std::f32::consts::TAU;
    let points: Vec<[f32; 3]> = (0..samples)
        .map(|i| trefoil_at(tau * i as f32 / samples as f32))
        .collect();
    let crosses = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
        let side = |p: [f32; 3], q: [f32; 3], r: [f32; 3]| {
            (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
        };
        side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0.
    };
    let gap = ((MARK_GAP * samples as f32) as usize).max(1);
    let mut hidden = vec![false; samples];
    for i in 0..samples {
        for j in i + 2..samples {
            if (i + samples - j) % samples < 2 {
                continue;
            }
            let (a, b) = (points[i], points[(i + 1) % samples]);
            let (c, d) = (points[j], points[(j + 1) % samples]);
            if crosses(a, b, c, d) {
                let under = match a[2] + b[2] < c[2] + d[2] {
                    true => i,
                    false => j,
                };
                for k in 0..=2 * gap {
                    hidden[(under + samples + k - gap) % samples] = true;
                }
            }
        }
    }
    let start = hidden.iter().position(|h| *h).unwrap_or(0);
    let mut strands = Vec::new();
    let mut strand: Vec<[f32; 2]> = Vec::new();
    for k in 0..=samples {
        let i = (start + k) % samples;
        match hidden[i] {
            true if !strand.is_empty() => strands.push(std::mem::take(&mut strand)),
            true => {}
            false => strand.push([points[i][0], points[i][1]]),
        }
    }
    if !strand.is_empty() {
        strands.push(strand);
    }
    strands
}

pub(crate) fn trefoil(side: f32, color: u32) -> impl IntoElement {
    static STRANDS: std::sync::OnceLock<Vec<Vec<[f32; 2]>>> = std::sync::OnceLock::new();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let side = f32::from(bounds.size.width);
            let k = side / 7.;
            let at = |[x, y]: [f32; 2]| {
                point(
                    bounds.origin.x + px(side / 2. + x * k),
                    bounds.origin.y + px(side / 2. - (y + 0.5) * k),
                )
            };
            for strand in STRANDS.get_or_init(|| trefoil_strands(240)) {
                let mut builder = PathBuilder::stroke(px(MARK_STROKE * side));
                let points: Vec<_> = strand.iter().map(|p| at(*p)).collect();
                builder.add_polygon(&points, false);
                if let Ok(path) = builder.build() {
                    window.paint_path(path, rgba(color));
                }
            }
        },
    )
    .flex_none()
    .size(px(side))
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme_of(window, cx);
        crate::skin::wear(glass::dark(theme), window, cx);
        if self.history.get(self.position).map(|p| p.0) != Some(self.state.room) {
            self.history.truncate(self.position + 1);
            self.scroll = gpui::ScrollHandle::new();
            self.history.push((self.state.room, self.scroll.clone()));
            if self.history.len() > 60 {
                self.history.remove(0);
            }
            self.position = self.history.len() - 1;
        }
        self.sync_input(window, cx);
        let surface = self.state.prefs.surface;
        let rail = self.rail(theme, cx);
        let pane = self.pane(theme, cx);
        let cover = self.host.cover(cx);
        let corner = match cfg!(target_os = "linux") {
            true => CORNER,
            false => 0.,
        };
        let root = div()
            .id("woven-settings")
            .children(crate::probe::frame())
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .rounded(px(corner))
            .border_1()
            .border_color(rgba(theme.glass_line))
            .overflow_hidden()
            .bg(glass::fill(theme, surface))
            .when(glass::translucent(surface), |shell| {
                shell.child(glass::plate(corner, glass::dark(theme)))
            })
            .when(cover.is_none(), |root| {
                root.on_key_down(cx.listener(Self::key_down))
            })
            .child(rail)
            .child(pane)
            .children(cover);
        wp::foundation::focus::tab_keys(root)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, size};
    use woven_primitives::test_support::{keys, press, tap};

    use super::*;
    fn space(id: u64, name: &str, profile: &str) -> Space {
        Space {
            id,
            name: name.into(),
            profile: profile.into(),
            tab_count: 2,
        }
    }

    fn profile(name: &str) -> Profile {
        Profile {
            name: name.into(),
            prefs: ProfilePrefs::default(),
        }
    }

    fn state() -> SettingsState {
        let mut state = SettingsState::new(
            vec![
                space(1, "Home", "Personal"),
                space(2, "Work", "Work"),
                space(3, "Research", "Work"),
            ],
            vec![profile("Personal"), profile("Work")],
            2,
            AboutInfo {
                version: "7.3.1".into(),
                engine: "136.0.7103.1".into(),
            },
        );
        state.updates = UpdateInfo {
            status: None,
            action: Some((UpdateAction::Check, "Check for updates")),
            can_choose_track: true,
            can_set_automatic: true,
        };
        state
    }

    fn entry(agent: &str, action: &str, refused: &str) -> ActivityRow {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        ActivityRow {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            agent: agent.into(),
            action: action.into(),
            origin: "rail.example".into(),
            refused: !refused.is_empty(),
            when: "now".into(),
            time: "2026-12-14 10:00:00".into(),
            ..ActivityRow::default()
        }
    }

    fn logged(rows: Vec<ActivityRow>) -> ActivityLog {
        ActivityLog {
            profile_id: 7,
            profile: "Work".into(),
            rows,
        }
    }

    #[test]
    fn main_destinations_and_secondary_routes_are_distinct() {
        let names = |category: Category| -> Vec<&str> {
            (SettingsRoom::ALL.into_iter())
                .filter(|room| room.category() == Some(category))
                .map(SettingsRoom::name)
                .collect()
        };
        assert_eq!(
            names(Category::General),
            ["General", "Usage", "Devices", "Notifications", "Privacy"]
        );
        assert_eq!(
            names(Category::Agents),
            [
                "Models",
                "Capabilities",
                "Memories",
                "Permissions",
                "Developers"
            ]
        );
        assert_eq!(
            names(Category::Features),
            [
                "Woven Vault",
                "Context Awareness",
                "Routines",
                "Channels",
                "Projects",
                "Mini popup",
                "Lasso"
            ]
        );
        for room in SettingsRoom::ALL {
            assert_eq!(SettingsRoom::from_slug(room.slug()), Some(room));
            if let Some(parent) = room.parent() {
                assert!(parent.category().is_some());
            }
        }
        assert_eq!(SettingsRoom::About.category(), None);
        assert_eq!(SettingsRoom::About.name(), "About Woven");
        for pref in Pref::ALL {
            assert!(
                pref.room().groups().contains(&pref.group()),
                "{pref:?} sits in {} which {} lacks",
                pref.group(),
                pref.room().name()
            );
        }
        let mut seen = std::collections::HashSet::new();
        assert!(
            Pref::ALL.iter().all(|pref| seen.insert(*pref)),
            "no pref listed twice"
        );
    }

    #[test]
    fn every_grouped_room_but_the_log_shows_at_least_one_pref() {
        let state = state();
        for room in SettingsRoom::ALL {
            let count: usize = (room.groups().iter())
                .map(|group| state.prefs_in(room, group).len())
                .sum();
            assert_eq!(
                count > 0,
                room != SettingsRoom::ActivityLog && !room.groups().is_empty(),
                "{}",
                room.name()
            );
        }
    }

    #[test]
    fn every_shown_setting_reads_as_a_title_over_a_cue() {
        let mut state = state();
        state.prefs.mcp = true;
        let quiet = [
            Pref::AddProvider,
            Pref::AddBlocked,
            Pref::AddLinkRule,
            Pref::AddHook,
            Pref::CheckNow,
        ];
        for pref in Pref::ALL.iter().copied().filter(|pref| state.shown(*pref)) {
            assert!(
                state.cue(pref).is_some() || quiet.contains(&pref),
                "{pref:?} has no second line"
            );
        }
    }

    #[test]
    fn general_holds_appearance_then_default_browser() {
        let mut state = state();
        assert_eq!(
            state.prefs_in(SettingsRoom::General, "Appearance"),
            [Pref::Surface, Pref::Theme, Pref::PageTint]
        );
        assert_eq!(
            state.prefs_in(SettingsRoom::General, "Default browser"),
            [
                Pref::DefaultBrowser,
                Pref::ManageSearchEngines,
                Pref::SearchEngine
            ]
        );
        let choices = |state: &SettingsState, pref| match state.get(pref) {
            Control::Choice(options, _) => options,
            other => panic!("{pref:?} is {other:?}"),
        };
        let words = |list: &[&str]| list.iter().map(|it| Arc::from(*it)).collect::<Vec<_>>();
        assert_eq!(
            choices(&state, Pref::Theme),
            words(&["System", "Light", "Dark"])
        );
        assert_eq!(choices(&state, Pref::Surface), words(&["Glass", "Solid"]));
        assert!(Pref::Theme.segmented() && !Pref::ReasoningEffort.segmented());
        assert_eq!(
            state.choose(Pref::Surface, 1),
            Some(Change::Pref(Pref::Surface))
        );
        assert_eq!(state.prefs.surface, SurfaceStyle::Solid);
        state.choose(Pref::Sidebar, 1);
        assert_eq!(state.prefs.sidebar.slimming(), Slimming::AlwaysRail);
        assert_eq!(
            state.title(Pref::DefaultBrowser),
            "Woven isn't your default browser"
        );
        state.is_default = true;
        assert_eq!(
            state.get(Pref::DefaultBrowser),
            Control::Value("Default".into())
        );
        assert_eq!(
            state.prefs_in(SettingsRoom::SpacesProfiles, "Spaces"),
            [Pref::ArchiveAfter, Pref::NewSpace]
        );
        assert_eq!(
            state.get(Pref::ArchiveAfter),
            Control::Choice(
                words(&[
                    "After 12 hours",
                    "After 24 hours",
                    "After 7 days",
                    "After 30 days",
                    "Never"
                ]),
                0
            )
        );
    }

    #[test]
    fn labels_speak_plainly_without_spec_numbers() {
        for pref in Pref::ALL {
            let label = pref.label();
            for word in ["px", "token", "2.0"] {
                assert!(!label.contains(word), "{label}");
            }
        }
        for room in SettingsRoom::ALL {
            assert!(!room.name().contains("2.0"));
        }
    }

    #[test]
    fn cookie_notices_are_hidden_by_default_under_ad_blocking() {
        let mut state = state();
        assert_eq!(state.get(Pref::HideCookieNotices), Control::Switch(true));
        let privacy = state.prefs_in(SettingsRoom::PrivacyPasswords, "Privacy");
        let shield = privacy
            .iter()
            .position(|pref| *pref == Pref::Shield)
            .unwrap();
        assert_eq!(privacy.get(shield + 1), Some(&Pref::HideCookieNotices));
        assert_eq!(
            state.toggle(Pref::HideCookieNotices),
            Some(Change::Pref(Pref::HideCookieNotices))
        );
        assert_eq!(state.prefs.hide_cookie_notices, Some(false));
        state.search("cookie banners");
        assert_eq!(state.results(), Some(vec![Pref::HideCookieNotices]));
    }

    #[test]
    fn cookie_notices_row_leaves_with_ad_blocking_or_an_engine_without_it() {
        let mut state = state();
        state.toggle(Pref::Shield);
        assert!(!state.shown(Pref::HideCookieNotices));
        state.toggle(Pref::Shield);
        state.prefs.hide_cookie_notices = None;
        assert!(!state.shown(Pref::HideCookieNotices));
        assert_eq!(state.toggle(Pref::HideCookieNotices), None);
        state.search("cookie notices");
        assert_eq!(state.results(), Some(vec![]));
    }

    #[test]
    fn always_restore_pinned_tabs_is_off_by_default_and_toggles_in_browsing() {
        let mut state = state();
        assert_eq!(state.prefs.restore_pinned_urls, Some(false));
        assert_eq!(state.get(Pref::RestorePinnedUrls), Control::Switch(false));
        assert_eq!(Pref::RestorePinnedUrls.room(), SettingsRoom::General);
        let browsing = state.prefs_in(SettingsRoom::General, "Browsing");
        let startup = browsing
            .iter()
            .position(|pref| *pref == Pref::Startup)
            .unwrap();
        assert_eq!(browsing.get(startup + 1), Some(&Pref::RestorePinnedUrls));
        assert_eq!(
            state.toggle(Pref::RestorePinnedUrls),
            Some(Change::Pref(Pref::RestorePinnedUrls))
        );
        assert_eq!(state.prefs.restore_pinned_urls, Some(true));
        assert_eq!(state.get(Pref::RestorePinnedUrls), Control::Switch(true));
    }

    #[test]
    fn always_restore_pinned_tabs_says_favorites_are_left_alone() {
        let cue = Pref::RestorePinnedUrls.cue().unwrap();
        assert!(cue.starts_with("Pinned tabs only"), "{cue}");
        assert!(cue.contains("Favorites stay"), "{cue}");
    }

    #[test]
    fn search_finds_always_restore_pinned_tabs_by_its_words() {
        for words in ["pinned", "restore", "launch", "home", "always restore"] {
            let mut state = state();
            state.search(words);
            let found = state.results().unwrap_or_default();
            assert!(
                found.contains(&Pref::RestorePinnedUrls),
                "{words}: {found:?}"
            );
        }
    }

    #[test]
    fn always_restore_pinned_tabs_row_leaves_on_an_engine_without_it() {
        let mut state = state();
        state.prefs.restore_pinned_urls = None;
        assert!(!state.shown(Pref::RestorePinnedUrls));
        assert_eq!(state.toggle(Pref::RestorePinnedUrls), None);
        assert!(
            !state
                .prefs_in(SettingsRoom::General, "Browsing")
                .contains(&Pref::RestorePinnedUrls)
        );
        state.search("pinned home launch");
        assert!(
            !state
                .results()
                .unwrap_or_default()
                .contains(&Pref::RestorePinnedUrls)
        );
    }

    #[test]
    fn privacy_is_strict_by_default_and_agent_autofill_is_a_real_opt_in() {
        let prefs = Preferences::default();
        assert!(!prefs.crash_reports && !prefs.daily_counts);
        assert!(prefs.shield && prefs.clean_links);
        assert!(!prefs.relay_calls);
        assert!(!prefs.mcp, "no outside app connects until you let it");
        assert!(!prefs.sync && !prefs.private_threads);
        let mut state = state();
        assert_eq!(state.get(Pref::AgentAutofill), Control::Switch(false));
        assert_eq!(
            state.toggle(Pref::AgentAutofill),
            Some(Change::Profile("Work".into(), Pref::AgentAutofill))
        );
    }

    #[test]
    fn ambiguous_external_sign_in_settings_explain_how_to_choose_one_manager() {
        let mut state = state();
        let one = Pref::SignInOnePassword;
        let other = Pref::SignInBitwarden;
        let original = state.cue(one);
        assert!(state.toggle(one).is_some());
        assert!(state.toggle(other).is_some());
        for pref in [one, other] {
            assert!(state.cue(pref).unwrap().contains("Turn one off"));
        }
        assert!(state.toggle(other).is_some());
        assert_eq!(state.cue(one), original);
    }

    #[test]
    fn every_switch_and_choice_round_trips() {
        let mut state = state();
        state.models = vec![ModelChoice {
            efforts: Vec::new(),
            provider: "Claude".into(),
            id: "claude-opus-5-5".into(),
            label: "Opus 5.5".into(),
        }];
        state.prefs.mcp = true;
        for &pref in Pref::ALL {
            match state.get(pref) {
                Control::Switch(before) => {
                    assert!(state.toggle(pref).is_some(), "{pref:?}");
                    assert_eq!(state.get(pref), Control::Switch(!before), "{pref:?}");
                    state.toggle(pref);
                    assert_eq!(state.get(pref), Control::Switch(before), "{pref:?}");
                }
                Control::Choice(options, before) if pref != Pref::ProfileScope => {
                    for at in 0..options.len() {
                        assert_eq!(state.choose(pref, at), Some(Change::Pref(pref)));
                        assert_eq!(state.get(pref), Control::Choice(options.clone(), at));
                    }
                    assert_eq!(state.choose(pref, options.len()), None, "{pref:?}");
                    state.choose(pref, before);
                }
                _ => assert_eq!(state.toggle(pref), None, "{pref:?} is no switch"),
            }
        }
        state.prefs.mcp = false;
        assert_eq!(state.prefs, Preferences::default());
    }

    #[test]
    fn providers_read_as_maker_and_tool_with_one_action() {
        let mut provider = Provider {
            name: "Claude".into(),
            connected: true,
            ..Provider::default()
        };
        assert_eq!(provider.title(), "Anthropic · Claude");
        assert_eq!(provider.maker().map(|(_, color)| color), Some(0xD97757FF));
        assert_eq!(
            (&*provider.cue(), provider.action()),
            ("Signed in", "Disconnect")
        );
        provider.connected = false;
        assert_eq!(
            (&*provider.cue(), provider.action()),
            ("Not connected", "Connect")
        );
        let account = Provider {
            name: "Elsewhere".into(),
            signs_in: Some("Continue with Elsewhere"),
            ..Provider::default()
        };
        assert_eq!(account.action(), "Continue with Elsewhere");
        let account = Provider {
            connected: true,
            ..account
        };
        assert_eq!(account.action(), "Sign Out");
        provider.busy = true;
        provider.status = "Signing in…".into();
        assert_eq!(
            (&*provider.cue(), provider.action()),
            ("Signing in…", "Cancel")
        );
        let codex = Provider {
            name: "Codex".into(),
            ..Provider::default()
        };
        assert_eq!(codex.maker(), Some(("OpenAI", 0x10A37FFF)));
        let state = state();
        assert_eq!(
            state.get(Pref::CopyConfig),
            Control::Buttons(vec![
                ("Copy MCP config", Pref::CopyConfig),
                ("Manage CLI…", Pref::InstallCli)
            ])
        );
        assert!(state.shown(Pref::CopyConfig) && !state.shown(Pref::InstallCli));
        assert_eq!(
            state.get(Pref::DefaultModel),
            Control::Button("Add provider…")
        );
    }

    #[test]
    fn sync_shows_the_server_only_while_signed_out() {
        let mut state = state();
        assert!(state.shown(Pref::SyncServer));
        assert!(!state.shown(Pref::RecoveryWords));
        assert_eq!(state.get(Pref::Account), Control::Button("Sign in…"));
        state.account = Some("me@example.com".into());
        assert!(!state.shown(Pref::SyncServer));
        assert!(state.shown(Pref::RecoveryWords));
        assert_eq!(state.title(Pref::Account), "me@example.com");
        assert_eq!(state.get(Pref::Account), Control::Button("Sign out"));
        assert_eq!(state.toggle(Pref::Sync), Some(Change::Pref(Pref::Sync)));
        let terms = format!(
            "{:?}",
            Pref::ALL.iter().map(|pref| pref.info()).collect::<Vec<_>>()
        );
        for word in ["upgrade", "premium", "subscribe", "pro plan", "license key"] {
            assert!(!terms.to_lowercase().contains(word), "{word}");
        }
    }

    #[test]
    fn about_shows_the_injected_version_and_engine_and_one_card_of_rows() {
        let mut state = state();
        assert_eq!(
            state.prefs_in(SettingsRoom::About, "Updates"),
            [Pref::ReleaseTrack, Pref::AutoUpdate]
        );
        state.updates.can_set_automatic = false;
        assert_eq!(
            state.prefs_in(SettingsRoom::About, "Updates"),
            [Pref::ReleaseTrack],
        );
        state.updates = UpdateInfo::default();
        assert!(state.prefs_in(SettingsRoom::About, "Updates").is_empty());
        assert_eq!(state.get(Pref::CheckNow), Control::Unavailable);
        assert!(!state.shown(Pref::CheckNow));
        assert_eq!(
            state.prefs_in(SettingsRoom::About, "Links"),
            [Pref::Website, Pref::Source, Pref::Licences]
        );
        assert_eq!(
            state.version_line(),
            "Version 7.3.1 · Chromium 136.0.7103.1"
        );
        state.about.engine = "".into();
        assert_eq!(state.version_line(), "Version 7.3.1");
        state.about.version = "".into();
        assert_eq!(state.version_line(), "", "no made-up version");
        assert_eq!(
            state.cue(Pref::Website).as_deref(),
            Some("wovenbrowser.com")
        );
        assert_eq!(
            state.cue(Pref::Source).as_deref(),
            Some("github.com/tielemans-dev/woven · GPL-3.0-or-later")
        );
        assert_eq!(state.get(Pref::Website), Control::Button("Open ›"));
        assert!(!state.nightly());
        state.choose(Pref::ReleaseTrack, 1);
        assert!(state.nightly());
    }

    #[test]
    fn the_mark_is_a_trefoil_with_three_crossings() {
        assert_eq!(trefoil_strands(240).len(), 3);
    }

    #[test]
    fn shortcuts_list_only_keys_woven_binds() {
        let groups = SettingsRoom::Shortcuts.groups();
        for (group, _, keys) in SHORTCUTS {
            assert!(groups.contains(group), "{group}");
            assert!(!keys.is_empty());
        }
        let keys: Vec<&str> = SHORTCUTS.iter().map(|(_, _, keys)| *keys).collect();
        for missing in ["⌘ E", "⌥ Click", "⇧ ⌘ O"] {
            assert!(!keys.contains(&missing), "{missing} isn't bound");
        }
        assert_eq!(
            state().prefs_in(SettingsRoom::Shortcuts, "Keys"),
            [
                Pref::PinnedInNumberKeys,
                Pref::LastTabOnNine,
                Pref::ResetShortcuts
            ]
        );
    }

    #[test]
    fn link_rules_route_sites_to_a_space_and_its_profile() {
        let mut state = state();
        assert!(state.shown(Pref::AddLinkRule));
        assert_eq!(state.add_rule(" GitHub.com ", 2), Some(Change::LinkRules));
        assert_eq!(state.add_rule("github.com", 1), None, "one rule per site");
        assert_eq!(
            state.add_rule("figma.com", 99),
            None,
            "rules need a real Space"
        );
        assert_eq!(state.route("gist.github.com").map(|it| it.id), Some(2));
        assert_eq!(state.route("notgithub.com"), None);
        assert_eq!(&*state.route("github.com").expect("routed").profile, "Work");
        let before = state.link_rules[0].clone();
        assert_eq!(state.set_rule_space(0, &before, 99), None);
        assert_eq!(state.set_rule_space(0, &before, 3), Some(Change::LinkRules));
        assert_eq!(state.set_rule_space(0, &before, 1), None, "stale picker");
        assert_eq!(state.route("github.com").map(|it| it.id), Some(3));
        assert_eq!(state.remove_rule(0), Some(Change::LinkRules));
        assert_eq!(state.remove_rule(0), None);
    }

    #[test]
    fn adding_a_rule_types_a_site_and_routes_it_to_the_front_space() {
        let mut state = state();
        state.search("routing");
        state.begin(Pref::AddLinkRule);
        assert_eq!(state.room, SettingsRoom::LinkRouting);
        assert_eq!(state.query(), "");
        state.key("f", false, Some("figma.com"));
        assert_eq!(state.draft(), Some((Pref::AddLinkRule, "figma.com")));
        assert_eq!(state.commit(), Some(Change::LinkRules));
        assert_eq!(state.route("figma.com").map(|it| it.id), Some(2));
        assert_eq!(state.draft(), None);
        state.begin(Pref::AddLinkRule);
        state.type_text("figma.com");
        assert_eq!(state.commit(), None, "a taken site keeps the draft open");
        assert!(state.draft().is_some());
        assert_eq!(state.escape(), None);
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn invalid_sites_explain_why_the_draft_is_still_open_and_recover_after_editing() {
        let mut state = state();
        state.begin(Pref::AddLinkRule);
        state.retype("https://garden.example/plants");
        assert!(state.draft_issue().unwrap().contains("just the site"));
        assert_eq!(state.commit(), None);
        state.retype("garden.example");
        assert!(state.draft_issue().is_none());
        assert_eq!(state.commit(), Some(Change::LinkRules));
        state.begin(Pref::AddLinkRule);
        state.retype("Garden.Example.");
        assert!(state.draft_issue().unwrap().contains("already"));
        assert_eq!(state.commit(), None);
        state.cancel();

        state.begin(Pref::AddBlocked);
        state.retype("two words");
        assert!(state.draft_issue().is_some());
        assert_eq!(state.commit(), None);
        state.retype("https://www.Garden.example/notes?q=spring");
        assert!(state.draft_issue().is_none());
        assert!(matches!(state.commit(), Some(Change::Block { site, .. })
            if site.as_ref() == "garden.example"));
        state.begin(Pref::AddBlocked);
        state.retype("garden.example");
        assert!(state.draft_issue().unwrap().contains("already"));
        assert_eq!(state.commit(), None);
        assert_eq!(state.blocked().len(), 1);
    }

    #[test]
    fn blocking_a_site_belongs_to_the_profile_and_opens_the_list() {
        let mut state = state();
        assert!(
            !state.listed(Pref::AddBlocked),
            "the add row waits for Manage"
        );
        assert_eq!(
            state.cue(Pref::Blocked).as_deref(),
            Some("None yet. Agents can open any site you can.")
        );
        state.begin(Pref::AddBlocked);
        assert_eq!(state.managing(), Some(Pref::Blocked));
        assert!(state.listed(Pref::AddBlocked));
        state.type_text(" Bank.Example ");
        assert_eq!(
            state.commit(),
            Some(Change::Block {
                profile: "Work".into(),
                site: "bank.example".into()
            })
        );
        assert_eq!(state.block("bank.example"), None, "no duplicates");
        assert_eq!(
            state.cue(Pref::Blocked).as_deref(),
            Some("bank.example: agents cannot open or read these.")
        );
        let personal = state.profile("Personal").expect("personal").prefs.clone();
        assert!(personal.blocked.is_empty());
        state.manage(Pref::Blocked);
        assert_eq!(state.managing(), None);
        assert!(matches!(state.unblock(0), Some(Change::Unblock { .. })));
        assert_eq!(state.unblock(0), None);
    }

    #[test]
    fn off_limits_and_sensitive_sites_share_one_list_per_profile() {
        let mut state = state();
        let work = state.scope;
        state.profiles[work].prefs.blocked = vec!["bank.example".into()];
        state.profiles[work].prefs.sensitive = vec!["clinic.example".into(), "gov.example".into()];
        assert_eq!(
            state.cue(Pref::Blocked).as_deref(),
            Some("1 off limits, 2 sensitive.")
        );
        let profile: Arc<str> = state.scope().name.clone();
        assert_eq!(
            state.unblock(1),
            Some(Change::Unmark {
                profile: profile.clone(),
                site: "clinic.example".into(),
            })
        );
        assert_eq!(
            state.unblock(0),
            Some(Change::Unblock {
                profile: profile.clone(),
                site: "bank.example".into(),
            })
        );
        assert_eq!(
            state.cue(Pref::Blocked).as_deref(),
            Some("gov.example: agents stop here before acting.")
        );
        assert_eq!(state.unblock(1), None);
        assert!(matches!(state.unblock(0), Some(Change::Unmark { .. })));
        assert!(state.sensitive().is_empty() && state.blocked().is_empty());
    }

    #[test]
    fn profile_prefs_belong_to_the_profile() {
        let mut state = state();
        assert_eq!(
            state.toggle(Pref::SavePasswords),
            Some(Change::Profile("Work".into(), Pref::SavePasswords))
        );
        assert_eq!(state.spaces_of("Work").len(), 2);
        let work = state.profile("Work").expect("work").prefs.clone();
        let personal = state.profile("Personal").expect("personal").prefs.clone();
        assert!(!work.save_passwords && personal.save_passwords);
        state.choose(Pref::ProfileScope, 0);
        assert_eq!(&*state.scope().name, "Personal");
    }

    #[test]
    fn search_finds_prefs_across_rooms_and_escape_clears_before_closing() {
        let mut state = state();
        assert_eq!(state.results(), None);
        state.search("webrtc");
        assert_eq!(state.results(), Some(vec![Pref::RelayCalls]));
        state.search("nightly");
        assert_eq!(state.results(), Some(vec![Pref::ReleaseTrack]));
        state.search("zzzz");
        assert_eq!(state.results(), Some(Vec::new()));
        assert_eq!(state.escape(), None);
        assert_eq!(state.escape(), Some(Request::Close));
    }

    #[test]
    fn the_activity_log_filters_by_words_and_kind() {
        let mut state = state();
        state.activity = logged(vec![
            entry("Claude", "click", ""),
            entry("Codex", "type", "Look only"),
            entry("Claude", "navigate", ""),
        ]);
        let rows = &state.activity.rows;
        assert_eq!(rows[0].title(), "rail.example · click");
        assert_eq!(rows[0].cue(), "Claude · Allowed");
        assert_eq!(rows[1].cue(), "Codex · Refused");
        state.open(SettingsRoom::ActivityLog);
        state.key("c", false, Some("claude"));
        assert_eq!(state.activity_query(), "claude");
        assert_eq!(state.query(), "", "typing in the log searches the log");
        assert_eq!(state.activity_shown().len(), 2);
        state.cycle_filter();
        assert_eq!(state.activity_filter.label(), "Allowed");
        state.cycle_filter();
        assert!(state.activity_shown().is_empty(), "no refused Claude rows");
        state.cycle_filter();
        assert_eq!(state.escape(), None);
        assert_eq!(state.activity_query(), "");
        assert_eq!(state.escape(), Some(Request::Close));
    }

    #[test]
    fn activity_pages_fifty_at_a_time_and_a_new_filter_starts_at_the_first_page() {
        let mut state = state();
        state.activity = logged(
            (0..120)
                .map(|at| entry("Claude", &format!("step{at}"), ""))
                .collect(),
        );
        state.open(SettingsRoom::ActivityLog);
        assert_eq!(state.activity_pages(), 3);
        assert_eq!(state.activity_paged().len(), ACTIVITY_PAGE);
        assert_eq!(
            &*state.activity_paged()[0].action,
            "step0",
            "newest first, as given"
        );
        state.page_activity(1);
        assert_eq!(&*state.activity_paged()[0].action, "step50");
        state.page_activity(5);
        assert_eq!(state.activity_page(), 2, "the last page bounds paging");
        assert_eq!(state.activity_paged().len(), 20);
        state.page_activity(-9);
        assert_eq!(state.activity_page(), 0);
        state.page_activity(2);
        state.key("1", false, Some("step11"));
        assert_eq!(state.activity_page(), 0, "typing a filter starts over");
        assert_eq!(
            state.activity_shown().len(),
            11,
            "step11 and step110 to step119"
        );
        state.page_activity(2);
        state.filter_activity(ActivityFilter::Refused);
        assert_eq!(state.activity_page(), 0);
        assert_eq!(
            state.activity_pages(),
            1,
            "an empty view still has one page"
        );
        assert!(state.activity_paged().is_empty());
    }

    #[test]
    fn activity_opened_for_a_task_shows_that_task_until_escape() {
        let mut state = state();
        let mut mine = entry("Claude Code", "click", "");
        mine.task = Some("task-5".into());
        let mut other = entry("Codex task", "type", "");
        other.task = Some("task-6".into());
        state.activity = logged(vec![mine, other, entry("Another app", "navigate", "")]);
        state.key("x", false, Some("zz"));
        state.inspect_task("task-5");
        assert_eq!(state.room, SettingsRoom::ActivityLog);
        assert_eq!(
            state.activity_query(),
            "",
            "opening for a task starts unfiltered"
        );
        assert_eq!(state.activity_task(), Some("task-5"));
        let shown: Vec<&str> = state
            .activity_shown()
            .iter()
            .map(|row| &*row.agent)
            .collect();
        assert_eq!(shown, ["Claude Code"]);
        assert_eq!(
            state.activity_scope(),
            "Work profile · One task · All events"
        );
        assert_eq!(state.escape(), None, "escape first shows every task");
        assert_eq!(state.activity_task(), None);
        assert_eq!(state.activity_shown().len(), 3);
        assert_eq!(state.escape(), Some(Request::Close));
        state.inspect_task("task-404");
        assert!(
            state.activity_shown().is_empty(),
            "an unknown task shows nothing"
        );
    }

    #[test]
    fn clearing_activity_waits_for_confirmation_and_names_what_stays() {
        let mut state = state();
        let mut held = entry("Claude task", "click", "");
        held.held = true;
        held.task = Some("task-2".into());
        let refused = entry("Claude Code", "type", "fenced");
        let allowed = entry("Codex", "navigate", "");
        let (held_id, refused_id) = (held.id, refused.id);
        state.activity = logged(vec![held, refused, allowed]);
        state.open(SettingsRoom::ActivityLog);
        state.review_clear();
        let Some(ActivityConfirm::Clear(clear)) = state.activity_confirm().cloned() else {
            panic!("clear asks first");
        };
        assert_eq!(clear.ids.len(), 3, "the current view");
        assert!(clear.ids.contains(&held_id));
        assert_eq!(clear.kept, 1);
        assert_eq!(clear.profile_id, 7);
        assert_eq!(clear.scope, "Work profile · All events");
        assert_eq!(state.escape(), None, "escape cancels the review");
        assert!(state.activity_confirm().is_none());
        assert_eq!(state.activity.rows.len(), 3, "nothing cleared by reviewing");
        state.filter_activity(ActivityFilter::Refused);
        state.review_clear();
        match state.confirm_activity() {
            Some(Request::ClearActivity(clear)) => {
                assert_eq!(clear.ids, [refused_id]);
                assert_eq!(clear.scope, "Work profile · Refused");
            }
            other => panic!("{other:?}"),
        }
        assert!(
            state.confirm_activity().is_none(),
            "one confirmation, one request"
        );
        state.inspect_task("task-2");
        state.review_clear();
        assert!(
            matches!(state.activity_confirm(), Some(ActivityConfirm::Clear(clear)) if clear.ids == [held_id] && clear.kept == 1)
        );
        assert!(
            matches!(state.confirm_activity(),Some(Request::ClearActivity(clear)) if clear.ids == [held_id])
        );
    }

    #[test]
    fn activity_export_carries_only_the_rows_that_were_reviewed() {
        let mut state = state();
        state.activity = logged(vec![
            entry("Claude Code", "click", ""),
            entry("Codex", "type", "fenced"),
        ]);
        state.open(SettingsRoom::ActivityLog);
        state.filter_activity(ActivityFilter::Refused);
        state.review_export();
        let mut fresh = state.activity.clone();
        fresh.rows.insert(0, entry("Claude Code", "drag", "fenced"));
        state.take_activity(fresh);
        assert_eq!(state.activity_shown().len(), 2, "new activity arrives");
        let Some(Request::ExportActivity(export)) = state.confirm_activity() else {
            panic!("export after review");
        };
        assert_eq!(
            export.rows.len(),
            1,
            "the reviewed scope, not the newer one"
        );
        assert_eq!(format!("{export:?}"), "ActivityExport(1 rows)");
        let text = export.text("2026-12-14 11:00:00");
        assert!(text.starts_with(
            "Woven activity\nProfile: Work\nScope: Work profile · Refused\nEntries: 1\n"
        ));
        assert!(text.contains(
            "2026-12-14 10:00:00 | Codex | rail.example | type | Refused | Not done | Not recorded | Asks as usual\n"
        ));
        assert!(!text.contains("click") && !text.contains("drag"));
        state.activity_query = "codex".into();
        state.review_export();
        let Some(Request::ExportActivity(filtered)) = state.confirm_activity() else {
            panic!()
        };
        assert!(!filtered.scope.contains("codex"));
        assert!(filtered.scope.contains("Filtered"));
        state.review_export();
        state.inspect_task("task-1");
        state.take_activity(ActivityLog {
            profile_id: 8,
            profile: "Home".into(),
            rows: Vec::new(),
        });
        assert!(
            state.activity_confirm().is_none(),
            "another profile drops the review"
        );
        assert_eq!(state.activity_task(), None);
        assert_eq!(state.activity_filter, ActivityFilter::All);
    }

    #[test]
    fn an_activity_row_opens_to_every_fact_and_revokes_through_the_grant() {
        let mut state = state();
        let mut row = entry("Claude Code", "Clicked", "");
        row.tier = Some(Tier::Work);
        row.grant = Some(("claude-code".into(), true));
        row.failed = true;
        let id = row.id;
        state.activity = logged(vec![row]);
        state.grants = vec![SiteGrant {
            site: "rail.example".into(),
            agent: "claude-code".into(),
            name: "Claude Code".into(),
            never: false,
        }];
        state.toggle_activity(id);
        assert_eq!(state.activity_open(), Some(id));
        let facts = state.activity.rows[0].details();
        let labels: Vec<&str> = facts.iter().map(|(label, _)| *label).collect();
        assert_eq!(
            labels,
            [
                "Time",
                "Agent",
                "Site",
                "Action",
                "Decision",
                "Result",
                "Access level",
                "Site permission"
            ]
        );
        let values: Vec<&str> = facts.iter().map(|(_, value)| value.as_str()).collect();
        assert_eq!(
            values,
            [
                "2026-12-14 10:00:00",
                "Claude Code",
                "rail.example",
                "Clicked",
                "Allowed",
                "Failed",
                "Work on pages",
                "Always allowed on this site"
            ]
        );
        assert_eq!(
            state.activity.rows[0].cue(),
            "Claude Code · Allowed · Failed"
        );
        match state.revoke_shown(id) {
            Some(Change::Revoke(grant)) => assert_eq!(&*grant.agent, "claude-code"),
            other => panic!("{other:?}"),
        }
        assert!(state.grants.is_empty());
        assert_eq!(state.revoke_shown(id), None, "revoked once");
        state.toggle_activity(id);
        assert_eq!(state.activity_open(), None);
    }

    #[test]
    fn task_defaults_can_be_set_without_activating_tasks_or_external_apps() {
        let mut state = state();
        state.toggle(Pref::Threads);
        assert_eq!(
            state.prefs_in(SettingsRoom::Threads, "Defaults"),
            [Pref::Threads, Pref::ReasoningEffort, Pref::PrivateThreads]
        );
        assert!(state.shown(Pref::ThreadAccess));
        assert!(state.choose(Pref::ThreadAccess, 0).is_some());
        assert!(state.cycle(Pref::ReasoningEffort).is_some());
        assert!(!state.prefs.private_threads);
        assert!(!state.prefs.threads && !state.prefs.mcp);
        assert!(
            !state.shown(Pref::McpAccess),
            "MCP rows wait for MCP to be on"
        );
    }

    #[derive(Default)]
    struct Recorder {
        changes: RefCell<Vec<Change>>,
        requests: RefCell<Vec<Request>>,
    }

    impl SettingsHost for Recorder {
        fn changed(&self, change: &Change, _: &SettingsState, _: &mut App) {
            self.changes.borrow_mut().push(change.clone());
        }

        fn request(&self, request: Request, _: &mut App) {
            self.requests.borrow_mut().push(request);
        }
    }

    fn open(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<SettingsView>,
        Rc<Recorder>,
        &mut VisualTestContext,
    ) {
        let host = Rc::new(Recorder::default());
        let settings_host: Rc<dyn SettingsHost> = host.clone();
        cx.update(crate::skin::init);
        let (view, cx) = cx.add_window_view(|_, cx| SettingsView::new(settings_host, state(), cx));
        cx.update(|window, cx| view.read(cx).focus_handle.clone().focus(window, cx));
        cx.run_until_parked();
        (view, host, cx)
    }

    fn drawn(label: &str, view: &gpui::Entity<SettingsView>, cx: &mut VisualTestContext) -> bool {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT
            .take()
            .iter()
            .any(|built| built == label)
    }

    fn open_room(
        room: SettingsRoom,
        view: &gpui::Entity<SettingsView>,
        cx: &mut VisualTestContext,
    ) {
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| state.open(room))
        });
    }

    #[gpui::test]
    fn typing_filters_and_escape_clears_then_closes(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        cx.simulate_keystrokes("c r a s h");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().results()),
            Some(vec![Pref::CrashReports])
        );
        cx.simulate_keystrokes("escape");
        assert!(host.requests.borrow().is_empty());
        cx.simulate_keystrokes("escape");
        assert_eq!(*host.requests.borrow(), [Request::Close]);
    }

    #[gpui::test]
    fn connected_apps_show_where_their_new_tasks_start(cx: &mut TestAppContext) {
        let (view, _, cx) = open(cx);
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.prefs.mcp = true;
                state.prefs.starts = AppStarts {
                    codex: Some(Tier::Full),
                    command: Some(Tier::Look),
                    ..AppStarts::default()
                };
                state.open(SettingsRoom::Providers);
            })
        });
        assert!(drawn("Codex", &view, cx) && drawn("Woven command", &view, cx));
        assert!(
            !drawn("Claude Code", &view, cx),
            "Claude Code isn't connected"
        );
        let change = view.update(cx, |view, _| view.state.choose(Pref::CodexStarts, 0));
        assert_eq!(change, Some(Change::Pref(Pref::CodexStarts)));
        let starts = view.read_with(cx, |view, _| view.state().prefs.starts);
        assert_eq!(starts.codex, Some(Tier::Look));
        assert_eq!(starts.claude_code, None, "no row, no level");
    }

    #[gpui::test]
    fn old_never_answers_are_drawn_with_remove_only_while_any_remain(cx: &mut TestAppContext) {
        let (view, _, cx) = open(cx);
        let never = SiteGrant {
            site: "bank.example".into(),
            agent: "codex".into(),
            name: "Codex".into(),
            never: true,
        };
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.grants = vec![never];
                state.open(SettingsRoom::Permissions);
            })
        });
        assert!(drawn("Remembered site permissions", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::Grants, cx));
        assert!(drawn("Remove", &view, cx) && !drawn("Revoke", &view, cx));
        let change = view.update(cx, |view, _| view.state.revoke(0));
        assert!(matches!(change, Some(Change::Revoke(grant)) if grant.never));
        assert!(!drawn("Remove", &view, cx), "none left, none drawn");
    }

    #[gpui::test]
    fn the_rail_pins_about_and_providers_have_one_action_each(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        assert!(drawn("About Woven", &view, cx));
        assert!(drawn("Permissions", &view, cx));
        assert!(drawn("Surface style", &view, cx) && drawn("Glass", &view, cx));
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.providers = vec![Provider {
                    name: "Claude".into(),
                    connected: true,
                    ..Provider::default()
                }];
                state.open(SettingsRoom::Providers);
            })
        });
        assert!(drawn("Anthropic · Claude", &view, cx) && drawn("Disconnect", &view, cx));
        assert!(drawn("+ Add provider…", &view, cx));
        assert!(drawn("Copy MCP config", &view, cx) && drawn("Manage CLI…", &view, cx));
        view.update(cx, |view, cx| {
            view.press(Pref::Theme, cx);
            view.press(Pref::AddProvider, cx);
        });
        assert_eq!(*host.changes.borrow(), [Change::Pref(Pref::Theme)]);
        assert_eq!(*host.requests.borrow(), [Request::Pref(Pref::AddProvider)]);
        for room in SettingsRoom::ALL {
            open_room(room, &view, cx);
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn about_profiles_shortcuts_and_rules_draw_their_rows(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        open_room(SettingsRoom::About, &view, cx);
        assert!(drawn("Version 7.3.1 · Chromium 136.0.7103.1", &view, cx));
        assert!(drawn("Check for updates", &view, cx) && drawn("Release channel", &view, cx));
        open_room(SettingsRoom::SpacesProfiles, &view, cx);
        assert!(drawn("Work", &view, cx) && drawn("Delete…", &view, cx));
        open_room(SettingsRoom::Shortcuts, &view, cx);
        assert!(drawn("Find on Page", &view, cx));
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.add_rule("github.com", 2);
                state.open(SettingsRoom::LinkRouting);
            })
        });
        assert!(drawn("github.com", &view, cx) && drawn("+ Add routing rule…", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::AddLinkRule, cx));
        cx.simulate_keystrokes("f i g m a . c o m enter");
        assert_eq!(*host.changes.borrow(), [Change::LinkRules]);
        assert!(drawn("figma.com", &view, cx));
    }

    #[gpui::test]
    fn blocked_site_search_results_expand_the_same_list_and_offer_add(cx: &mut TestAppContext) {
        let (view, _, cx) = open(cx);
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.block("garden.example");
                state.search("blocked sites");
            });
        });
        assert!(drawn("Blocked sites", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::Blocked, cx));
        assert!(drawn("garden.example", &view, cx));
        assert!(drawn("+ Block a site…", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::Blocked, cx));
        assert!(!drawn("garden.example", &view, cx));
    }

    #[gpui::test]
    fn guardrails_manage_opens_the_blocked_list(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        open_room(SettingsRoom::Permissions, &view, cx);
        assert!(drawn("Blocked sites", &view, cx) && !drawn("+ Block a site…", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::Blocked, cx));
        assert!(drawn("+ Block a site…", &view, cx) && drawn("Done", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::AddBlocked, cx));
        cx.simulate_keystrokes("b a n k . e x a m p l e enter");
        assert_eq!(
            *host.changes.borrow(),
            [Change::Block {
                profile: "Work".into(),
                site: "bank.example".into()
            }]
        );
        assert!(drawn("bank.example", &view, cx) && drawn("Remove", &view, cx));
    }

    fn hook(id: u64, event: HookEvent, command: &str, status: &str) -> HookRow {
        HookRow {
            id,
            event,
            command: command.into(),
            status: status.into(),
        }
    }

    #[test]
    fn hooks_sit_in_developers_and_their_cue_names_what_a_hook_gets() {
        use woven_agents::hooks::{ENV_AGENT, ENV_EVENT, ENV_TITLE};
        let state = state();
        assert_eq!(Pref::Hooks.room(), SettingsRoom::BrowsingDev);
        assert_eq!(SettingsRoom::BrowsingDev.category(), Some(Category::Agents));
        assert_eq!(
            state.prefs_in(SettingsRoom::BrowsingDev, HOOKS),
            [Pref::Hooks],
            "Add hook rests until it's pressed"
        );
        let cue = state.cue(Pref::Hooks).unwrap();
        for named in [
            ENV_EVENT,
            ENV_AGENT,
            ENV_TITLE,
            "JSON on stdin",
            "never a page's address",
        ] {
            assert!(cue.contains(named), "{cue}");
        }
        assert!(cue.contains("Agents can't see or change hooks"), "{cue}");
        assert_eq!(state.get(Pref::Hooks), Control::Button("Add hook…"));
        assert_eq!(state.results(), None);
        let mut state = state;
        state.search("hook");
        assert_eq!(state.results(), Some(vec![Pref::Hooks, Pref::AddHook]));
    }

    #[test]
    fn adding_a_hook_picks_its_event_and_types_its_command() {
        let mut state = state();
        state.begin(Pref::AddHook);
        assert_eq!(state.room, SettingsRoom::BrowsingDev);
        assert!(state.listed(Pref::AddHook));
        assert_eq!(state.hook_event(), HookEvent::TaskEnded);
        state.next_hook_event();
        assert_eq!(state.hook_event(), HookEvent::AgentAsked);
        state.type_text("   ");
        assert_eq!(
            state.commit(),
            None,
            "an empty command keeps the draft open"
        );
        assert!(state.draft().is_some());
        state.retype("  ~/bin/ping.sh ");
        assert_eq!(
            state.commit(),
            Some(Change::AddHook {
                event: HookEvent::AgentAsked,
                command: "~/bin/ping.sh".into(),
            })
        );
        assert_eq!(state.draft(), None);
        assert!(!state.listed(Pref::AddHook));
        assert_eq!(
            state.hooks,
            [hook(0, HookEvent::AgentAsked, "~/bin/ping.sh", NOT_RUN)]
        );
        assert_eq!(state.hooks[0].cue(), "An agent asks you · Hasn't run yet");
        state.begin(Pref::AddHook);
        assert_eq!(state.hook_event(), HookEvent::AgentAsked, "the event stays");
        assert_eq!(state.escape(), None);
        assert_eq!(state.draft(), None);
    }

    #[test]
    fn removing_a_hook_names_it_by_id() {
        let mut state = state();
        state.hooks = vec![
            hook(4, HookEvent::TaskEnded, "say done", "Last ran 2 min ago"),
            hook(
                7,
                HookEvent::TabHanded,
                "false",
                "Failed just now: it exited with 1",
            ),
        ];
        assert_eq!(state.remove_hook(1), Some(Change::RemoveHook(7)));
        assert_eq!(state.remove_hook(1), None);
        assert_eq!(state.remove_hook(0), Some(Change::RemoveHook(4)));
        assert!(state.hooks.is_empty());
    }

    #[gpui::test]
    fn each_hook_shows_its_command_and_status_with_remove(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.hooks = vec![hook(
                    3,
                    HookEvent::TabHanded,
                    "say handed",
                    "Failed 2 min ago: it ran over 10 s",
                )]
            })
        });
        open_room(SettingsRoom::BrowsingDev, &view, cx);
        assert!(drawn("Run a command on agent events", &view, cx));
        assert!(drawn("Add hook…", &view, cx));
        assert!(drawn("say handed", &view, cx) && drawn("Remove", &view, cx));
        assert!(!drawn("+ Add hook…", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::Hooks, cx));
        assert!(drawn("Add", &view, cx) && drawn("Cancel", &view, cx));
        cx.simulate_keystrokes("n o t i f y enter");
        assert_eq!(
            *host.changes.borrow(),
            [Change::AddHook {
                event: HookEvent::TaskEnded,
                command: "notify".into(),
            }]
        );
        assert!(drawn("notify", &view, cx));
        view.update(cx, |view, cx| {
            let change = view.state.remove_hook(0);
            view.apply(change, cx)
        });
        assert_eq!(host.changes.borrow().last(), Some(&Change::RemoveHook(3)));
        assert!(!drawn("say handed", &view, cx) && drawn("notify", &view, cx));
    }

    fn listed(site: &str, cue: &str) -> ListedSite {
        ListedSite {
            site: site.into(),
            cue: cue.into(),
            key: site.into(),
        }
    }

    #[gpui::test]
    fn each_grant_list_shows_its_sites_and_remove_or_reset_takes_one_off(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                let scope = state.scope;
                state.profiles[scope].prefs.lists = SiteLists {
                    app_opens: vec![listed("zoom.us", "Opens zoommtg: links without asking")],
                    developer_mode: vec![listed("localhost", "")],
                    system_engine: vec![listed("tv.example", "")],
                    zoom: vec![listed("news.example", "125%")],
                    filters: vec![listed("news.example##.promo", "")],
                };
            })
        });
        for list in SiteList::ALL {
            let pref = list.pref();
            let site = view.read_with(cx, |view, _| {
                view.state().listed_sites(list)[0].site.to_string()
            });
            open_room(pref.room(), &view, cx);
            assert!(drawn(pref.label(), &view, cx), "{list:?} has its row");
            assert!(!drawn(list.action(), &view, cx), "{list:?} rests closed");
            view.update(cx, |view, cx| view.press(pref, cx));
            assert!(drawn(&site, &view, cx) && drawn(list.action(), &view, cx));
            view.update(cx, |view, cx| {
                let change = view.state.ungrant(list, 0);
                view.apply(change, cx)
            });
            assert!(!drawn(&site, &view, cx), "{list:?} took {site} off");
            assert!(
                !drawn(pref.label(), &view, cx),
                "an empty list leaves no row"
            );
            assert_eq!(
                host.changes.borrow().last(),
                Some(&Change::Ungrant {
                    profile: "Work".into(),
                    list,
                    key: site.as_str().into(),
                })
            );
        }
        assert_eq!(SiteList::Zoom.action(), "Reset");
        assert_eq!(SiteList::AppOpens.action(), "Remove");
    }

    fn sized(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<SettingsView>,
        Rc<Recorder>,
        &mut VisualTestContext,
    ) {
        crate::probe::enable();
        wp::foundation::probe::enable();
        let (view, host, cx) = open(cx);
        cx.update(|window, _| window.resize(size(px(WIDTH), px(HEIGHT))));
        cx.run_until_parked();
        (view, host, cx)
    }

    fn click(cx: &mut VisualTestContext, id: &str) {
        let (x, y) = crate::probe::find(id).expect(id).center();
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    }

    fn room(view: &gpui::Entity<SettingsView>, cx: &mut VisualTestContext) -> SettingsRoom {
        view.read_with(cx, |view, _| view.state().room)
    }

    #[gpui::test]
    fn every_room_keeps_its_probe_mark_and_label(cx: &mut TestAppContext) {
        let (_, _, _) = sized(cx);
        let mark = crate::probe::find("settings-room-syncaccount").expect("sync room drawn");
        assert_eq!(mark.label.as_ref(), "Devices");
        for room in SettingsRoom::ALL
            .into_iter()
            .filter(|r| r.parent().is_none())
        {
            let id = format!("settings-room-{room:?}").to_lowercase();
            let mark = crate::probe::find(&id).unwrap_or_else(|| panic!("{id} not drawn"));
            assert_eq!(mark.label.as_ref(), room.name());
        }
    }

    #[gpui::test]
    fn selecting_the_highlighted_parent_returns_from_each_nested_room(cx: &mut TestAppContext) {
        let (view, _, cx) = sized(cx);
        for child in SettingsRoom::ALL {
            let Some(parent) = child.parent() else {
                continue;
            };
            open_room(child, &view, cx);
            cx.run_until_parked();
            let key = room_key(parent);
            let id = format!("settings-room-{key}");
            assert_eq!(
                crate::probe::find(&id).unwrap().label.as_ref(),
                parent.name()
            );
            click(cx, &id);
            assert_eq!(room(&view, cx), parent, "from {child:?}");
            if parent != SettingsRoom::Capabilities {
                open_room(child, &view, cx);
                cx.run_until_parked();
                click(cx, &format!("settings-back-{key}"));
                assert_eq!(room(&view, cx), parent, "back from {child:?}");
            }
        }
    }

    #[gpui::test]
    fn arrows_in_the_rail_step_over_headings_and_open_rooms(cx: &mut TestAppContext) {
        let (view, _, cx) = sized(cx);
        click(cx, "settings-room-privacypasswords");
        assert_eq!(room(&view, cx), SettingsRoom::PrivacyPasswords);
        keys(cx, "down");
        assert_eq!(room(&view, cx), SettingsRoom::Providers);
        keys(cx, "up up");
        assert_eq!(room(&view, cx), SettingsRoom::Notifications);
        click(cx, "settings-room-lasso");
        keys(cx, "down");
        assert_eq!(room(&view, cx), SettingsRoom::About);
        keys(cx, "down");
        assert_eq!(
            room(&view, cx),
            SettingsRoom::About,
            "the rail stops at About"
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.state().query().to_owned()),
            ""
        );
    }

    #[gpui::test]
    fn a_switch_in_a_row_flips_once_per_click_and_space_never_reaches_search(
        cx: &mut TestAppContext,
    ) {
        let (view, host, cx) = sized(cx);
        let id = ElementId::from(("woven-switch", Pref::AskBeforeQuitting as usize)).to_string();
        let asks = |view: &gpui::Entity<SettingsView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.state().prefs.ask_before_quitting)
        };
        assert!(!asks(&view, cx));
        press(cx, &id);
        assert!(asks(&view, cx), "one click flips the switch on");
        assert_eq!(
            *host.changes.borrow(),
            [Change::Pref(Pref::AskBeforeQuitting)]
        );
        tap(cx, "space");
        assert!(
            !asks(&view, cx),
            "space on the focused switch flips it back"
        );
        assert_eq!(host.changes.borrow().len(), 2);
        assert_eq!(
            view.read_with(cx, |view, _| view.state().query().to_owned()),
            ""
        );
    }

    #[gpui::test]
    fn search_hiding_the_focused_switch_hands_typing_back_to_settings(cx: &mut TestAppContext) {
        let (view, _, cx) = sized(cx);
        let id = ElementId::from(("woven-switch", Pref::AskBeforeQuitting as usize)).to_string();
        press(cx, &id);
        keys(cx, "w e b r t c");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().results()),
            Some(vec![Pref::RelayCalls])
        );
        let input = typing_input(&view, cx);
        assert!(cx.update(|window, cx| input.read(cx).is_focused(window)));
        keys(cx, "space r e l a y");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().query().to_owned()),
            "webrtc relay"
        );
    }

    const COMMAND: &str = match cfg!(target_os = "macos") {
        true => "cmd",
        false => "ctrl",
    };

    fn typing_input(
        view: &gpui::Entity<SettingsView>,
        cx: &mut VisualTestContext,
    ) -> gpui::Entity<TextInput> {
        view.read_with(cx, |view, _| view.input.clone().expect("settings types"))
    }

    fn compose(input: &gpui::Entity<TextInput>, text: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, text, None, window, cx)
            })
        });
        cx.run_until_parked();
    }

    fn query(view: &gpui::Entity<SettingsView>, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |view, _| view.state().query().to_owned())
    }

    #[gpui::test]
    fn search_composes_through_an_input_method_and_escape_waits_for_the_commit(
        cx: &mut TestAppContext,
    ) {
        let (view, host, cx) = sized(cx);
        let input = typing_input(&view, cx);
        assert!(
            cx.update(|window, cx| input.read(cx).is_focused(window)),
            "settings opens typing into search"
        );
        compose(&input, "くら", cx);
        assert_eq!(query(&view, cx), "くら");
        assert!(input.read_with(cx, |input, _| input.composing()));
        assert!(view.read_with(cx, |view, cx| view.composing(cx)));
        keys(cx, "escape");
        assert_eq!(
            query(&view, cx),
            "くら",
            "escape leaves composing to the IME"
        );
        assert!(host.requests.borrow().is_empty());
        cx.simulate_input("クラッシュ");
        cx.run_until_parked();
        assert_eq!(query(&view, cx), "クラッシュ");
        assert!(!input.read_with(cx, |input, _| input.composing()));
        assert!(!view.read_with(cx, |view, cx| view.composing(cx)));
        keys(cx, "escape");
        assert_eq!(query(&view, cx), "");
        assert_eq!(input.read_with(cx, |input, _| input.text().to_owned()), "");
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("webrtc".into()));
        keys(cx, &format!("{COMMAND}-v"));
        assert_eq!(
            view.read_with(cx, |view, _| view.state().results()),
            Some(vec![Pref::RelayCalls])
        );
        keys(cx, &format!("{COMMAND}-a backspace"));
        assert_eq!(query(&view, cx), "");
        keys(cx, "escape");
        assert_eq!(*host.requests.borrow(), [Request::Close]);
    }

    #[gpui::test]
    fn a_draft_types_in_its_own_field_submits_on_enter_and_cancels_on_escape(
        cx: &mut TestAppContext,
    ) {
        let (view, host, cx) = sized(cx);
        view.update(cx, |view, cx| view.press(Pref::AddLinkRule, cx));
        cx.run_until_parked();
        let input = typing_input(&view, cx);
        assert!(cx.update(|window, cx| input.read(cx).is_focused(window)));
        assert_eq!(
            input.read_with(cx, |input, _| input.placeholder().to_string()),
            "github.com"
        );
        keys(cx, "f i g m a .");
        compose(&input, "c", cx);
        keys(cx, "enter");
        assert!(host.changes.borrow().is_empty(), "enter waits for the IME");
        cx.simulate_input("com");
        cx.run_until_parked();
        assert_eq!(
            view.read_with(cx, |view, _| view
                .state()
                .draft()
                .map(|(_, t)| t.to_owned())),
            Some("figma.com".to_owned())
        );
        keys(cx, "enter");
        assert_eq!(*host.changes.borrow(), [Change::LinkRules]);
        assert!(view.read_with(cx, |view, _| view.state().draft().is_none()));
        assert!(drawn("figma.com", &view, cx));
        view.update(cx, |view, cx| view.press(Pref::AddLinkRule, cx));
        cx.run_until_parked();
        keys(cx, "x y z escape");
        assert!(view.read_with(cx, |view, _| view.state().draft().is_none()));
        assert!(
            host.requests.borrow().is_empty(),
            "escape ends the draft only"
        );
        assert!(cx.update(|window, cx| input.read(cx).is_focused(window)));
        assert_eq!(input.read_with(cx, |input, _| input.text().to_owned()), "");
        keys(cx, "v p n");
        assert_eq!(query(&view, cx), "vpn", "typing searches again");
    }

    #[gpui::test]
    fn the_activity_filter_is_a_real_field(cx: &mut TestAppContext) {
        let (view, host, cx) = sized(cx);
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.activity = logged(vec![
                    entry("Claude", "click", ""),
                    entry("Codex", "type", "Look only"),
                ]);
                state.open(SettingsRoom::ActivityLog);
            })
        });
        cx.run_until_parked();
        let input = typing_input(&view, cx);
        assert_eq!(
            input.read_with(cx, |input, _| input.placeholder().to_string()),
            ACTIVITY_HINT
        );
        compose(&input, "こ", cx);
        cx.simulate_input("codex");
        cx.run_until_parked();
        let shown = |view: &gpui::Entity<SettingsView>, cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.state().activity_shown().len())
        };
        assert_eq!(
            view.read_with(cx, |view, _| view.state().activity_query().to_owned()),
            "codex"
        );
        assert_eq!(query(&view, cx), "");
        assert_eq!(shown(&view, cx), 1);
        keys(cx, "backspace backspace backspace backspace backspace");
        assert_eq!(shown(&view, cx), 2);
        keys(cx, "escape");
        assert_eq!(*host.requests.borrow(), [Request::Close]);
    }

    #[gpui::test]
    fn the_activity_log_leads_back_pages_and_clears_only_after_confirming(cx: &mut TestAppContext) {
        let (view, host, cx) = sized(cx);
        let rows: Vec<ActivityRow> = (0..60)
            .map(|at| entry("Codex", &format!("step{at}"), ""))
            .collect();
        let first = rows[0].id;
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.activity = logged(rows);
                state.open(SettingsRoom::ActivityLog);
            })
        });
        cx.run_until_parked();
        assert!(
            crate::probe::find("settings-back-permissions").is_some(),
            "the log keeps its way back"
        );
        assert!(crate::probe::find("settings-activity-scope").is_some());
        assert!(crate::probe::find(&format!("settings-activity-row-{first}")).is_some());
        click(cx, &format!("settings-activity-row-{first}"));
        assert!(crate::probe::find(&format!("settings-activity-detail-{first}")).is_some());
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| state.page_activity(1))
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.state().activity_page()),
            1
        );
        assert!(drawn("rail.example · step59", &view, cx));
        assert!(
            !drawn("rail.example · step0", &view, cx),
            "one page at a time"
        );
        click(cx, "settings-activity-clear");
        assert!(crate::probe::find("settings-activity-review").is_some());
        assert!(host.requests.borrow().is_empty(), "reviewing sends nothing");
        click(cx, "settings-activity-confirm");
        match host.requests.borrow().as_slice() {
            [Request::ClearActivity(clear)] => assert_eq!(clear.ids.len(), 60),
            other => panic!("{other:?}"),
        }
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| state.open(SettingsRoom::ActivityLog))
        });
        cx.run_until_parked();
        click(cx, "settings-back-permissions");
        assert_eq!(room(&view, cx), SettingsRoom::Permissions);
    }
}

#[cfg(test)]
mod room_slug_tests {
    use super::SettingsRoom;

    #[test]
    fn every_room_comes_back_from_its_kept_name() {
        for room in SettingsRoom::ALL {
            assert_eq!(SettingsRoom::from_slug(room.slug()), Some(room));
        }
        assert_eq!(SettingsRoom::from_slug("overview"), None);
    }
}
