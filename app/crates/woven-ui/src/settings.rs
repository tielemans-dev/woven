use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, PathBuilder, Render, SharedString, Stateful, Subscription, Window,
    canvas, div, point, prelude::*, px, relative, rgba, svg,
};
use woven_agents::tier::Tier;
use woven_primitives as wp;
use woven_primitives::prelude::{Key, Primitive};
use woven_primitives::text::{TextEvent, TextInput};

use crate::cell::line;
use crate::edge_sense::Slimming;
use crate::field::{Effort, ModelChoice};
use crate::glass;
use crate::icon::{Icon, icon};
use crate::model::{ActivityEntry, SiteGrant, SpaceSummary as Space, SurfaceStyle};
use crate::tokens::Theme;
use crate::view::theme_of;

pub const WIDTH: f32 = 1040.;
pub const HEIGHT: f32 = 740.;
pub const CORNER: f32 = 24.;
pub const RAIL_WIDTH: f32 = 244.;
pub const RAIL_PAD_X: f32 = 12.;
pub const RAIL_PAD_Y: f32 = 16.;
pub const RAIL_GAP: f32 = 3.;
pub const TRAFFIC_ROOM: f32 = 34.;
pub const NAV_ITEM: f32 = 32.;
pub const NAV_TEXT: f32 = 12.8;
pub const CATEGORY_TEXT: f32 = 10.5;
pub const PANE_PAD_X: f32 = 40.;
pub const PANE_PAD_Y: f32 = 30.;
pub const PANE_GAP: f32 = 18.;
pub const TITLE: f32 = 21.;
pub const GROUP_TEXT: f32 = 11.;
pub const GROUP_GAP: f32 = 7.;
pub const CARD_RADIUS: f32 = 15.;
pub const CARD_PAD_X: f32 = 14.;
pub const CARD_PAD_Y: f32 = 4.;
pub const ROW: f32 = 46.;
pub const ROW_PAD: f32 = 10.;
pub const ROW_GAP: f32 = 16.;
pub const ROW_TITLE: f32 = 13.2;
pub const ROW_CUE: f32 = 11.8;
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
            Category::Agents => "Agents",
            Category::Features => "Features",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsRoom {
    General,
    SpacesProfiles,
    PrivacyPasswords,
    Shortcuts,
    SyncAccount,
    Providers,
    Threads,
    ActivityLog,
    BrowsingDev,
    LinkRouting,
    About,
}

impl SettingsRoom {
    pub const ALL: [SettingsRoom; 11] = [
        SettingsRoom::General,
        SettingsRoom::SpacesProfiles,
        SettingsRoom::PrivacyPasswords,
        SettingsRoom::Shortcuts,
        SettingsRoom::SyncAccount,
        SettingsRoom::Providers,
        SettingsRoom::Threads,
        SettingsRoom::ActivityLog,
        SettingsRoom::BrowsingDev,
        SettingsRoom::LinkRouting,
        SettingsRoom::About,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            SettingsRoom::General => "general",
            SettingsRoom::SpacesProfiles => "spaces-profiles",
            SettingsRoom::PrivacyPasswords => "privacy-passwords",
            SettingsRoom::Shortcuts => "shortcuts",
            SettingsRoom::SyncAccount => "sync-account",
            SettingsRoom::Providers => "providers",
            SettingsRoom::Threads => "threads",
            SettingsRoom::ActivityLog => "activity-log",
            SettingsRoom::BrowsingDev => "browsing-dev",
            SettingsRoom::LinkRouting => "link-routing",
            SettingsRoom::About => "about",
        }
    }

    pub fn from_slug(slug: &str) -> Option<SettingsRoom> {
        SettingsRoom::ALL
            .into_iter()
            .find(|room| room.slug() == slug)
    }

    pub fn name(self) -> &'static str {
        match self {
            SettingsRoom::General => "General",
            SettingsRoom::SpacesProfiles => "Spaces & Profiles",
            SettingsRoom::PrivacyPasswords => "Privacy & Passwords",
            SettingsRoom::Shortcuts => "Shortcuts",
            SettingsRoom::SyncAccount => "Sync & Account",
            SettingsRoom::Providers => "Providers",
            SettingsRoom::Threads => "Threads",
            SettingsRoom::ActivityLog => "Activity Log",
            SettingsRoom::BrowsingDev => "Browsing & Dev Mode",
            SettingsRoom::LinkRouting => "Link Routing",
            SettingsRoom::About => "About Woven",
        }
    }

    pub fn category(self) -> Option<Category> {
        match self {
            SettingsRoom::General
            | SettingsRoom::SpacesProfiles
            | SettingsRoom::PrivacyPasswords
            | SettingsRoom::Shortcuts
            | SettingsRoom::SyncAccount => Some(Category::General),
            SettingsRoom::Providers | SettingsRoom::Threads | SettingsRoom::ActivityLog => {
                Some(Category::Agents)
            }
            SettingsRoom::BrowsingDev | SettingsRoom::LinkRouting => Some(Category::Features),
            SettingsRoom::About => None,
        }
    }

    pub fn groups(self) -> &'static [&'static str] {
        match self {
            SettingsRoom::General => &["Appearance", "Default browser", "Browsing", "Downloads"],
            SettingsRoom::SpacesProfiles => &[PROFILES, "Spaces", "Bring in, take out"],
            SettingsRoom::PrivacyPasswords => &["Privacy", "Site data", "Passwords & Agents"],
            SettingsRoom::Shortcuts => &[
                "Navigation & One Field",
                "Spaces & Tabs",
                "Peek & Splits",
                "Keys",
            ],
            SettingsRoom::SyncAccount => &["Woven Account"],
            SettingsRoom::Providers => &[
                "Connected accounts",
                "Default model & external tools",
                STARTS,
            ],
            SettingsRoom::Threads => &["Defaults", "Guardrails"],
            SettingsRoom::ActivityLog => &["Activity"],
            SettingsRoom::BrowsingDev => &["Chrome & Navigation", "Developer Mode"],
            SettingsRoom::LinkRouting => &["Rules", "Links"],
            SettingsRoom::About => &["Updates", "Links"],
        }
    }

    pub fn labels(self, group: &str) -> bool {
        !matches!(
            (self, group),
            (SettingsRoom::LinkRouting, "Rules") | (SettingsRoom::ActivityLog, _)
        )
    }
}

const PROFILES: &str = "Profiles (cookies, logins & extensions)";
const STARTS: &str = "New tasks start at";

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

pub const SELF_HOST_NOTE: &str = "Sign out to switch to a self-hosted sync server.";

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
choice!(SearchEngine {
    DuckDuckGo => "DuckDuckGo",
    Startpage => "Startpage",
    Brave => "Brave Search",
    Ecosia => "Ecosia",
    Kagi => "Kagi",
    Bing => "Bing",
    Google => "Google",
});
choice!(ArchiveAfter {
    Hours12 => "After 12 hours",
    Hours24 => "After 24 hours",
    Days7 => "After 7 days",
    Days30 => "After 30 days",
    Never => "Never",
});
choice!(PageZoom {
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
});
choice!(ReleaseTrack { Official => "Official", Nightly => "Nightly" });
choice!(Sidebar { AutoHide => "Auto-hide", Pinned => "Pinned" });
choice!(AddressPill { Smart => "Smart", Minimal => "Minimal" });
choice!(Notify { Always => "Always", NeedsMe => "When it needs me", Never => "Never" });
choice!(ActivityFilter { All => "All events", Actions => "Actions", Refused => "Refused" });

labels!(SurfaceStyle { SurfaceStyle::Glass => "Glass", SurfaceStyle::Solid => "Solid" });
labels!(Tier { Tier::Look => "Look", Tier::Work => "Work", Tier::Full => "Full" });
labels!(Effort { Effort::Low => "Low", Effort::Medium => "Medium", Effort::High => "High" });

impl Sidebar {
    pub fn slimming(self) -> Slimming {
        match self {
            Sidebar::AutoHide => Slimming::Automatic,
            Sidebar::Pinned => Slimming::AlwaysRail,
        }
    }
}

impl ActivityFilter {
    pub fn keeps(self, entry: &ActivityEntry) -> bool {
        match self {
            ActivityFilter::All => true,
            ActivityFilter::Actions => !entry.refused(),
            ActivityFilter::Refused => entry.refused(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Switch(bool),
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
    Surface => (General, "Appearance", "Surface style", "Neutral Liquid Glass or crisp solid surfaces across all chrome.", "glass solid translucent material look"),
    Theme => (General, "Appearance", "Theme", "Match macOS appearance or pin Light or Dark.", "appearance dark light mode look"),
    DefaultBrowser => (General, "Default browser", "Default browser", "External links open in your active Space or via Link Routing rules.", "make default"),
    SearchEngine => (General, "Default browser", "Search engine", "What the One Field searches with when you type words.", "search with"),
    Startup => (General, "Browsing", "When Woven opens", "Bring back your windows and tabs, or start with one clean window.", "startup restore windows launch"),
    AskBeforeQuitting => (General, "Browsing", "Ask before quitting", "Confirm ⌘Q so a stray press doesn't close every window.", "quit"),
    PageZoom => (General, "Browsing", "Page zoom", "Default size for every page; sites you zoom keep their own.", "size scale"),
    ZoomedSites => (General, "Browsing", "Zoomed sites", "", "zoom size scale reset grants"),
    UnloadIdleTabs => (General, "Browsing", "Unload tabs you haven't looked at", "Frees memory and battery; a tab reloads when you come back to it.", "memory battery sleep"),
    Downloads => (General, "Downloads", "Save downloads to", "Where finished downloads land.", "folder"),
    AskWhereToSave => (General, "Downloads", "Ask where to save each file", "Pick a folder every time instead of saving straight away.", "download"),
    NewProfile => (SpacesProfiles, PROFILES, "New profile", "Separate cookies, logins and extensions for another part of your life.", "create add logins cookies"),
    AskBeforeProfileMove => (SpacesProfiles, PROFILES, "Ask before moving a tab to another profile", "A moved tab leaves the old profile's sign-ins behind.", "logins cookies"),
    ArchiveAfter => (SpacesProfiles, "Spaces", "Archive inactive tabs", "Automatically archive open tabs after inactivity; pinned tabs stay forever.", "close history today"),
    NewSpace => (SpacesProfiles, "Spaces", "New Space", "Its own tabs, pinned tabs and theme colour, on any profile.", "create add"),
    Import => (SpacesProfiles, "Bring in, take out", "Import from another browser", "Bookmarks, history and passwords from Chrome, Safari or Firefox.", "chrome safari firefox bookmarks"),
    Export => (SpacesProfiles, "Bring in, take out", "Export Spaces as Markdown", "A plain-text copy of every Space and its pinned tabs.", "backup"),
    RestoreBackup => (SpacesProfiles, "Bring in, take out", "Restore earlier Spaces", "Bring back the sidebar from an automatic backup.", "backup undo"),
    Shield => (PrivacyPasswords, "Privacy", "Block ads and trackers", "Strict tracking protection on every site.", "adblock content blocker fingerprint"),
    ShieldExceptions => (PrivacyPasswords, "Privacy", "Sites that show ads", "Sites where blocking is off.", "allow exceptions"),
    MyFilters => (PrivacyPasswords, "Privacy", "My filters", "Your own blocking rules.", "lists rules"),
    WebRtcPublicOnly => (PrivacyPasswords, "Privacy", "Keep your local address out of calls", "WebRTC uses your public interface only, or a relay behind a proxy.", "webrtc relay ip leak"),
    CleanLinks => (PrivacyPasswords, "Privacy", "Copy links without tracking", "Strips tracking parameters when you copy a link.", "utm clean url"),
    CrashReports => (PrivacyPasswords, "Privacy", "Send anonymous crash reports", "Opt-in EU diagnostics. Off by default.", "sentry eu telemetry diagnostics"),
    DailyCounts => (PrivacyPasswords, "Privacy", "Send an anonymous daily ping", "One count a day and nothing you browse. Off by default.", "usage count telemetry analytics"),
    PrivacyPolicy => (PrivacyPasswords, "Privacy", "Privacy policy", "What Woven's services keep, and for how long.", "services"),
    SiteNotifications => (PrivacyPasswords, "Site data", "Let sites ask to send notifications", "Off quiets every prompt; sites you already allowed keep working.", "push"),
    SitePermissions => (PrivacyPasswords, "Site data", "What sites may do", "Camera, microphone, location and more, site by site.", "camera microphone location permissions"),
    AppOpens => (PrivacyPasswords, "Site data", "Apps sites may open", "", "external protocol launch always allow grants"),
    ClearData => (PrivacyPasswords, "Site data", "Browsing data", "Clear history, cookies and cached files.", "clear history cookies cache"),
    ProfileScope => (PrivacyPasswords, "Passwords & Agents", "Settings below are for", "Passwords and autofill belong to a profile.", "profile scope"),
    ManagePasswords => (PrivacyPasswords, "Passwords & Agents", "Password manager", "Saved logins for this profile.", "logins vault"),
    AgentAutofill => (PrivacyPasswords, "Passwords & Agents", "Let agents request vault autofill", "Off by default. Passwords stay sealed inside your vault; models never read credentials.", "agent sign in fill"),
    SavePasswords => (PrivacyPasswords, "Passwords & Agents", "Offer to save passwords", "Ask after you sign in to a site.", "logins keychain"),
    ManagePasskeys => (PrivacyPasswords, "Passwords & Agents", "Passkeys", "Sign in with Touch ID instead of a password.", "webauthn"),
    SaveAddresses => (PrivacyPasswords, "Passwords & Agents", "Save and fill addresses", "Fill shipping and contact forms for you.", "autofill"),
    SavePayments => (PrivacyPasswords, "Passwords & Agents", "Save and fill payment methods", "Fill card forms for you. Off by default.", "autofill cards"),
    PinnedInNumberKeys => (Shortcuts, "Keys", "Include Favorites in ⌘1–⌘8", "Number keys count your Favorites first.", "favorites number keys"),
    LastTabOnNine => (Shortcuts, "Keys", "⌘9 goes to the last tab", "Otherwise ⌘9 picks the ninth tab.", "ninth"),
    ResetShortcuts => (Shortcuts, "Keys", "Reset all shortcuts", "Put every key back to Woven's defaults.", "keys hotkeys keyboard defaults"),
    Account => (SyncAccount, "Woven Account", "Woven account", "Sync Spaces, tabs and passwords across your devices.", "sign in out email"),
    Sync => (SyncAccount, "Woven Account", "Sync this device", "Spaces, tabs and passwords, end-to-end encrypted.", "end to end encrypted"),
    SyncServer => (SyncAccount, "Woven Account", "Server", "Use your own self-hosted sync server.", "self-host"),
    Devices => (SyncAccount, "Woven Account", "Devices", "Pair another device.", "pair"),
    RecoveryWords => (SyncAccount, "Woven Account", "Recovery words", "The only way back into your synced data on a new device.", "key"),
    DeleteAccount => (SyncAccount, "Woven Account", "Delete account", "Removes synced data and devices; this browser keeps everything.", "remove"),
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
    Threads => (Threads, "Defaults", "Let your threads use Woven", "Your own claude or codex CLI works in an Agent Space.", "assistant tasks"),
    ThreadAccess => (Threads, "Defaults", "Default access mode", "How much a new thread may do before it asks you.", "look work full tier level"),
    ReasoningEffort => (Threads, "Defaults", "Reasoning effort", "How long threads think before they act.", "thinking"),
    PrivateThreads => (Threads, "Defaults", "Allow starting threads in Private windows", "Off by default. Ephemeral logged-out thread; normal agents never see Private tabs.", "incognito"),
    SeeTabs => (Threads, "Defaults", "Let threads see your open tabs", "Titles and addresses only, so a thread can pick the right tab.", "titles"),
    NotifyMe => (Threads, "Defaults", "Notify me", "When a thread finishes or needs you.", "notifications alert"),
    Blocked => (Threads, "Guardrails", "Blocked sites", "", "fence bank off limits"),
    AddBlocked => (Threads, "Guardrails", "Block a site…", "", "fence bank off limits add"),
    Grants => (Threads, "Guardrails", "Remembered site permissions", "", "grants revoke allowed"),
    LinkPeek => (BrowsingDev, "Chrome & Navigation", "Link Peek (⇧Click)", "Preview links in an overlay card without losing your place.", "preview shift click"),
    DragToSplit => (BrowsingDev, "Chrome & Navigation", "Split View", "Drag a tab past the sidebar to open it side by side.", "side by side"),
    AddressPill => (BrowsingDev, "Chrome & Navigation", "Address pill", "Smart tucks the top URL pill into a notch when a site's navbar sits under it.", "url smart minimal top tuck notch"),
    ShowFullUrl => (BrowsingDev, "Chrome & Navigation", "Show full URL", "Shows the full path in the address pill instead of just the site's domain.", "address path link host domain"),
    HoverVideoPreview => (BrowsingDev, "Chrome & Navigation", "Hover video preview", "Shows a live video preview when hovering the sidebar media player.", "media player mini video card playing"),
    HideWindowButtons => (BrowsingDev, "Chrome & Navigation", "Hide window buttons", "Removes close, minimize and maximize from the sidebar.", "window decorations close minimize maximize tiling"),
    Sidebar => (BrowsingDev, "Chrome & Navigation", "Sidebar", "Auto-hide slims the floating rail on busy pages; Pinned keeps it open.", "auto hide pinned rail slim"),
    EngineSites => (BrowsingDev, "Chrome & Navigation", "Safari's engine sites", "", "webkit system engine playback grants"),
    DeveloperMode => (BrowsingDev, "Developer Mode", "Show localhost toolbar actions", "Quick DevTools, clear cache, and copy URL on localhost.", "dev tools local"),
    DeveloperSites => (BrowsingDev, "Developer Mode", "Developer Mode sites", "", "dev tools localhost grants"),
    AddLinkRule => (LinkRouting, "Rules", "Add routing rule…", "", "route site space profile"),
    LinksFromApps => (LinkRouting, "Links", "Links from other apps open in", "Unless a rule above sends them somewhere else.", "default space"),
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
            Pref::SavePasswords | Pref::SaveAddresses | Pref::SavePayments | Pref::AgentAutofill
        )
    }

    pub fn segmented(self) -> bool {
        matches!(
            self,
            Pref::Theme | Pref::Surface | Pref::ReleaseTrack | Pref::Sidebar | Pref::AddressPill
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
    pub search_engine: SearchEngine,
    pub startup: Startup,
    pub ask_before_quitting: bool,
    pub downloads: Arc<str>,
    pub ask_where_to_save: bool,
    pub archive_after: ArchiveAfter,
    pub unload_idle_tabs: bool,
    pub page_zoom: PageZoom,
    pub ask_before_profile_move: bool,
    pub shield: bool,
    pub clean_links: bool,
    pub site_notifications: bool,
    pub webrtc_public_interface_only: bool,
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
    pub notify: Notify,
    pub private_threads: bool,
    pub sidebar: Sidebar,
    pub address_pill: AddressPill,
    pub link_peek: bool,
    pub drag_to_split: bool,
    pub show_full_url: bool,
    pub hide_window_buttons: bool,
    pub hover_video_preview: bool,
    pub developer_mode: bool,
    pub links_from_apps: Arc<str>,
    pub sign_in_peek: bool,
    pub auto_update: bool,
    pub release_track: ReleaseTrack,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Appearance::System,
            surface: SurfaceStyle::Glass,
            search_engine: SearchEngine::DuckDuckGo,
            startup: Startup::Restore,
            ask_before_quitting: false,
            downloads: "Downloads".into(),
            ask_where_to_save: false,
            archive_after: ArchiveAfter::Hours12,
            unload_idle_tabs: true,
            page_zoom: PageZoom::P100,
            ask_before_profile_move: true,
            shield: true,
            clean_links: true,
            site_notifications: true,
            webrtc_public_interface_only: true,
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
            notify: Notify::NeedsMe,
            private_threads: false,
            sidebar: Sidebar::AutoHide,
            address_pill: AddressPill::Smart,
            link_peek: true,
            drag_to_split: true,
            show_full_url: false,
            hide_window_buttons: false,
            hover_video_preview: true,
            developer_mode: false,
            links_from_apps: "The Space in front".into(),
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
}

impl SiteList {
    pub const ALL: [SiteList; 4] = [
        SiteList::AppOpens,
        SiteList::DeveloperMode,
        SiteList::SystemEngine,
        SiteList::Zoom,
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
}

impl SiteLists {
    pub fn of(&self, list: SiteList) -> &[ListedSite] {
        match list {
            SiteList::AppOpens => &self.app_opens,
            SiteList::DeveloperMode => &self.developer_mode,
            SiteList::SystemEngine => &self.system_engine,
            SiteList::Zoom => &self.zoom,
        }
    }

    fn of_mut(&mut self, list: SiteList) -> &mut Vec<ListedSite> {
        match list {
            SiteList::AppOpens => &mut self.app_opens,
            SiteList::DeveloperMode => &mut self.developer_mode,
            SiteList::SystemEngine => &mut self.system_engine,
            SiteList::Zoom => &mut self.zoom,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProfilePrefs {
    pub save_passwords: bool,
    pub agent_autofill: bool,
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
}

impl Provider {
    pub fn maker(&self) -> Option<(&'static str, u32)> {
        match &*self.name {
            "Claude" => Some(("Anthropic", 0xD97757FF)),
            "Codex" => Some(("OpenAI", 0x10A37FFF)),
            _ => None,
        }
    }

    pub fn mark(&self) -> Option<(&'static str, f32)> {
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
            (false, true) => "Disconnect",
            (false, false) => "Connect",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkRule {
    pub site: Arc<str>,
    pub space: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AboutInfo {
    pub version: Arc<str>,
    pub engine: Arc<str>,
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Pref(Pref),
    Provider(Arc<str>),
    DeleteProfile(Arc<str>),
    Stage,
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
    pub activity: Vec<ActivityEntry>,
    activity_query: String,
    pub activity_filter: ActivityFilter,
    draft: Option<(Pref, String)>,
    managing: Option<Pref>,
    pub is_default: bool,
    pub account: Option<Arc<str>>,
    pub link_rules: Vec<LinkRule>,
    pub about: AboutInfo,
    pub window_buttons_optional: bool,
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
            activity: Vec::new(),
            activity_query: String::new(),
            activity_filter: ActivityFilter::All,
            draft: None,
            managing: None,
            is_default: false,
            account: None,
            link_rules: Vec::new(),
            about,
            window_buttons_optional: cfg!(target_os = "linux"),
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
        changed
    }

    pub fn type_text(&mut self, typed: &str) {
        let into = self.typing_into();
        into.extend(typed.chars().filter(|c| !c.is_control()));
    }

    pub fn backspace(&mut self) {
        self.typing_into().pop();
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
        match (self.query.is_empty(), self.activity_query.is_empty()) {
            (false, _) => self.query.clear(),
            (true, false) if self.room == SettingsRoom::ActivityLog => self.activity_query.clear(),
            _ => return Some(Request::Close),
        }
        None
    }

    pub fn shown(&self, pref: Pref) -> bool {
        let signed_in = self.account.is_some();
        match pref {
            Pref::RecoveryWords | Pref::DeleteAccount => signed_in,
            Pref::SyncServer => !signed_in,
            Pref::Devices
            | Pref::ShieldExceptions
            | Pref::MyFilters
            | Pref::DeveloperMode
            | Pref::InstallCli => false,
            Pref::ThreadAccess
            | Pref::ReasoningEffort
            | Pref::SeeTabs
            | Pref::NotifyMe
            | Pref::PrivateThreads => self.prefs.threads,
            Pref::McpAccess => self.prefs.mcp,
            Pref::ClaudeCodeStarts
            | Pref::CodexStarts
            | Pref::OtherAppStarts
            | Pref::CommandStarts => self.prefs.mcp && self.prefs.starts.of(pref).is_some(),
            Pref::HideWindowButtons => self.window_buttons_optional,
            _ => SiteList::of(pref).is_none_or(|list| !self.listed_sites(list).is_empty()),
        }
    }

    pub fn listed(&self, pref: Pref) -> bool {
        match pref {
            Pref::AddBlocked => self.managing == Some(Pref::Blocked),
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
            Pref::AskBeforeProfileMove => p.ask_before_profile_move,
            Pref::Shield => p.shield,
            Pref::CleanLinks => p.clean_links,
            Pref::SiteNotifications => p.site_notifications,
            Pref::WebRtcPublicOnly => p.webrtc_public_interface_only,
            Pref::CrashReports => p.crash_reports,
            Pref::DailyCounts => p.daily_counts,
            Pref::PinnedInNumberKeys => p.pinned_in_number_keys,
            Pref::LastTabOnNine => p.last_tab_on_nine,
            Pref::Sync => p.sync,
            Pref::Mcp => p.mcp,
            Pref::Threads => p.threads,
            Pref::SeeTabs => p.see_tabs,
            Pref::PrivateThreads => p.private_threads,
            Pref::LinkPeek => p.link_peek,
            Pref::DragToSplit => p.drag_to_split,
            Pref::ShowFullUrl => p.show_full_url,
            Pref::HoverVideoPreview => p.hover_video_preview,
            Pref::HideWindowButtons => p.hide_window_buttons,
            Pref::DeveloperMode => p.developer_mode,
            Pref::SignInPeek => p.sign_in_peek,
            Pref::AutoUpdate => p.auto_update,
            Pref::SavePasswords => scoped.save_passwords,
            Pref::AgentAutofill => scoped.agent_autofill,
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
            Pref::AskBeforeProfileMove => &mut p.ask_before_profile_move,
            Pref::Shield => &mut p.shield,
            Pref::CleanLinks => &mut p.clean_links,
            Pref::SiteNotifications => &mut p.site_notifications,
            Pref::WebRtcPublicOnly => &mut p.webrtc_public_interface_only,
            Pref::CrashReports => &mut p.crash_reports,
            Pref::DailyCounts => &mut p.daily_counts,
            Pref::PinnedInNumberKeys => &mut p.pinned_in_number_keys,
            Pref::LastTabOnNine => &mut p.last_tab_on_nine,
            Pref::Sync => &mut p.sync,
            Pref::Mcp => &mut p.mcp,
            Pref::Threads => &mut p.threads,
            Pref::SeeTabs => &mut p.see_tabs,
            Pref::PrivateThreads => &mut p.private_threads,
            Pref::LinkPeek => &mut p.link_peek,
            Pref::DragToSplit => &mut p.drag_to_split,
            Pref::ShowFullUrl => &mut p.show_full_url,
            Pref::HoverVideoPreview => &mut p.hover_video_preview,
            Pref::HideWindowButtons => &mut p.hide_window_buttons,
            Pref::DeveloperMode => &mut p.developer_mode,
            Pref::SignInPeek => &mut p.sign_in_peek,
            Pref::AutoUpdate => &mut p.auto_update,
            Pref::SavePasswords => &mut scoped.save_passwords,
            Pref::AgentAutofill => &mut scoped.agent_autofill,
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
            Pref::SearchEngine => of(p.search_engine),
            Pref::Startup => of(p.startup),
            Pref::ArchiveAfter => of(p.archive_after),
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

    pub fn get(&self, pref: Pref) -> Control {
        if let Some(on) = self.switch(pref) {
            return Control::Switch(on);
        }
        if let Some((options, at)) = self.choice(pref) {
            return Control::Choice(options, at);
        }
        let p = &self.prefs;
        match pref {
            Pref::DefaultBrowser => match self.is_default {
                true => Control::Button("Default"),
                false => Control::Button("Make Default"),
            },
            Pref::Downloads | Pref::Import | Pref::RestoreBackup => Control::Button("Choose…"),
            Pref::LinksFromApps => Control::Value(p.links_from_apps.clone()),
            Pref::SyncServer => Control::Value(p.sync_server.clone()),
            Pref::DefaultModel => Control::Button("Add provider…"),
            Pref::Account => match &self.account {
                Some(_) => Control::Button("Sign out"),
                None => Control::Button("Sign in…"),
            },
            Pref::ManagePasswords => Control::Button("Passwords ›"),
            Pref::ResetShortcuts => Control::Button("Reset"),
            Pref::CheckNow => Control::Button("Check for updates"),
            Pref::ClearData => Control::Button("Clear…"),
            Pref::RecoveryWords => Control::Button("Copy…"),
            Pref::DeleteAccount => Control::Button("Delete…"),
            Pref::NewSpace | Pref::NewProfile => Control::Button("New…"),
            Pref::Export => Control::Button("Export…"),
            Pref::Blocked
            | Pref::Grants
            | Pref::ZoomedSites
            | Pref::AppOpens
            | Pref::EngineSites
            | Pref::DeveloperSites => match self.managing == Some(pref) {
                true => Control::Button("Done"),
                false => Control::Button("Manage ›"),
            },
            Pref::AddBlocked | Pref::AddLinkRule | Pref::AddProvider => Control::Add,
            Pref::CopyConfig => Control::Buttons(vec![
                ("Copy MCP config", Pref::CopyConfig),
                ("Install CLI", Pref::InstallCli),
            ]),
            Pref::InstallCli => Control::Button("Install CLI"),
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
            return Some(match self.profiles.len() {
                1 => sites,
                _ => format!("{}: {sites}", self.scope().name),
            });
        }
        match pref {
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
        let models = self.models.len();
        let p = &mut self.prefs;
        match pref {
            Pref::Theme => set(&mut p.theme, at)?,
            Pref::Surface => set(&mut p.surface, at)?,
            Pref::SearchEngine => set(&mut p.search_engine, at)?,
            Pref::Startup => set(&mut p.startup, at)?,
            Pref::ArchiveAfter => set(&mut p.archive_after, at)?,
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
            _ => None,
        };
        if change.is_none() {
            self.draft = Some((pref, text));
        }
        change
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

    pub fn block(&mut self, site: &str) -> Option<Change> {
        let site = site.trim().to_lowercase();
        let profile = self.scope().name.clone();
        let blocked = &mut self.profiles[self.scope].prefs.blocked;
        let fresh = !site.is_empty() && !blocked.iter().any(|it| **it == *site);
        fresh.then(|| {
            let site: Arc<str> = site.into();
            blocked.push(site.clone());
            Change::Block { profile, site }
        })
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

    pub fn add_rule(&mut self, site: &str, space: u64) -> Option<Change> {
        let site = site.trim().to_lowercase();
        let known = self.spaces.iter().any(|entry| entry.id == space);
        let taken = self.link_rules.iter().any(|rule| *rule.site == *site);
        (known && !site.is_empty() && !taken).then_some(())?;
        self.link_rules.push(LinkRule {
            site: site.into(),
            space,
        });
        Some(Change::LinkRules)
    }

    pub fn next_rule_space(&mut self, at: usize) -> Option<Change> {
        let rule = self.link_rules.get(at)?;
        let ids: Vec<u64> = self.spaces.iter().map(|space| space.id).collect();
        let now = ids.iter().position(|id| *id == rule.space).unwrap_or(0);
        let next = *ids.get((now + 1) % ids.len().max(1))?;
        (next != rule.space).then_some(())?;
        self.link_rules[at].space = next;
        Some(Change::LinkRules)
    }

    pub fn remove_rule(&mut self, at: usize) -> Option<Change> {
        (at < self.link_rules.len()).then(|| {
            self.link_rules.remove(at);
            Change::LinkRules
        })
    }

    pub fn route(&self, host: &str) -> Option<&Space> {
        let host = host.to_lowercase();
        let rule = self.link_rules.iter().find(|rule| {
            host == *rule.site
                || host
                    .strip_suffix(&*rule.site)
                    .is_some_and(|rest| rest.ends_with('.'))
        })?;
        self.spaces.iter().find(|space| space.id == rule.space)
    }

    pub fn activity_shown(&self) -> Vec<(usize, &ActivityEntry)> {
        let query = self.activity_query.trim();
        (self.activity.iter().enumerate())
            .filter(|(_, entry)| self.activity_filter.keeps(entry))
            .filter(|(_, entry)| query.is_empty() || entry.matches(query))
            .collect()
    }

    pub fn cycle_filter(&mut self) {
        let at = self.activity_filter.index();
        self.activity_filter = ActivityFilter::ALL[(at + 1) % ActivityFilter::ALL.len()];
    }

    pub fn key(&mut self, key: &str, command: bool, typed: Option<&str>) -> Option<Request> {
        match key {
            "escape" => return self.escape(),
            "backspace" => self.backspace(),
            "up" | "down" if self.query.is_empty() && self.draft.is_none() => {
                let at = (SettingsRoom::ALL.iter())
                    .position(|room| *room == self.room)
                    .unwrap_or(0);
                let to = match key {
                    "up" => at.saturating_sub(1),
                    _ => (at + 1).min(SettingsRoom::ALL.len() - 1),
                };
                self.open(SettingsRoom::ALL[to]);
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

pub fn activity_title(entry: &ActivityEntry) -> String {
    match entry.site.is_empty() {
        true => entry.action.to_string(),
        false => format!("{} · {}", entry.site, entry.action),
    }
}

pub fn activity_cue(entry: &ActivityEntry) -> String {
    match entry.refused() {
        true => format!("{} · Refused: {}", entry.agent, entry.refused),
        false => format!("{} · Allowed", entry.agent),
    }
}

pub trait SettingsHost {
    fn changed(&self, change: &Change, state: &SettingsState, cx: &mut App);
    fn request(&self, request: Request, cx: &mut App);
}

pub struct SettingsView {
    host: Rc<dyn SettingsHost>,
    state: SettingsState,
    focus_handle: FocusHandle,
    input: Option<Entity<TextInput>>,
    drafting: bool,
    watching: Vec<Subscription>,
}

type Listener = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

impl SettingsView {
    pub fn new(host: Rc<dyn SettingsHost>, state: SettingsState, cx: &mut Context<Self>) -> Self {
        Self {
            host,
            state,
            focus_handle: cx.focus_handle(),
            input: None,
            drafting: false,
            watching: Vec::new(),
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
            Typing::Search => ("", "Search settings"),
            Typing::Filter => (ACTIVITY_HINT, "Filter activity"),
            Typing::Draft(pref) => (draft_words(pref).0, pref.label()),
        };
        input.update(cx, |input, cx| {
            if input.text() != typed {
                input.set_text(&typed, window, cx);
            }
            input.set_placeholder(placeholder, cx);
            input.set_label(Some(label.into()), cx);
            let _ = input.focus_handle(cx).tab_stop(typing != Typing::Search);
        });
        let drafting = matches!(typing, Typing::Draft(_));
        let began = drafting && !self.drafting;
        self.drafting = drafting;
        if began || self.focus_handle.is_focused(window) {
            cx.defer_in(window, Self::focus_input);
        }
    }

    fn typing_at(&self, at: Typing) -> Option<Entity<TextInput>> {
        (self.state.typing() == at)
            .then(|| self.input.clone())
            .flatten()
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
        match pref {
            Pref::AddBlocked | Pref::AddLinkRule => {
                return self.update_state(cx, |s| s.begin(pref));
            }
            Pref::Blocked | Pref::Grants => return self.update_state(cx, |s| s.manage(pref)),
            _ if SiteList::of(pref).is_some() => {
                return self.update_state(cx, |s| s.manage(pref));
            }
            _ => {}
        }
        let change = match self.state.get(pref) {
            Control::Switch(_) => self.state.toggle(pref),
            Control::Choice(..) => self.state.cycle(pref),
            _ => {
                self.host.request(Request::Pref(pref), cx);
                None
            }
        };
        self.apply(change, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if crate::skin::overlay_open(window, cx) {
            return;
        }
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        let typing = (self.input.as_ref()).is_some_and(|input| input.read(cx).is_focused(window));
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
        let on = self
            .state
            .query()
            .is_empty()
            .then(|| room_key(self.state.room));
        let mut rail = crate::skin::rail(
            "woven-settings-rail",
            on,
            theme.ink,
            move |el, key, on| match room_of(key) {
                Some(room) => nav_item(theme, room, on, el),
                None => el,
            },
        )
        .looping(false)
        .style_root(|el, _, _, _| el.flex_1().min_h_0())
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
                    move |label, item| segment(theme, label, item),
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
                let words = options.get(*at).map_or("Choose", |it| it);
                let id = ("woven-choice", pref as usize);
                (
                    dropdown(theme, id, words, Icon::ChevronDown, CONTROL)
                        .on_press(pressed(cx))
                        .into_any_element(),
                    true,
                )
            }
            Control::Value(value) => (
                dropdown(
                    theme,
                    ("woven-value", pref as usize),
                    value,
                    Icon::ChevronRight,
                    CONTROL,
                )
                .on_press(pressed(cx))
                .into_any_element(),
                true,
            ),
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
            .style_root(|el, _, _, _| el.w_full())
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
        );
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
        div()
            .id(("woven-draft", pref as usize))
            .w_full()
            .min_h(px(ROW))
            .py(px(ROW_PAD))
            .flex()
            .items_center()
            .gap(px(ROW_GAP))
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
                        .on_press(
                            self.listener(cx, |view, cx| {
                                view.update_state(cx, SettingsState::cancel)
                            }),
                        ),
                    )
                    .child(
                        button(theme, ("woven-draft-add", pref as usize), act, true).on_press(
                            self.listener(cx, |view, cx| {
                                let change = view.state.commit();
                                view.apply(change, cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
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
            let manage = button(theme, ("woven-profile-manage", at), "Manage", false)
                .on_press(self.listener(cx, |view, cx| view.host.request(Request::Stage, cx)));
            let name = profile.name.clone();
            let delete = button(theme, ("woven-profile-delete", at), "Delete…", false).on_press(
                self.listener(cx, move |view, cx| {
                    view.host.request(Request::DeleteProfile(name.clone()), cx)
                }),
            );
            let end = div()
                .flex()
                .flex_row()
                .gap(px(8.))
                .child(delete)
                .child(manage)
                .into_any_element();
            rows.push(
                setting_row(
                    theme,
                    ("woven-profile", at),
                    profile.name.to_string(),
                    Some(cue),
                    None,
                    Some(end),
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
            let space = self.state.space_name(rule.space).unwrap_or("Missing Space");
            let profile = (self.state.spaces().iter())
                .find(|entry| entry.id == rule.space)
                .map_or(String::new(), |entry| format!(" · {}", entry.profile));
            let end = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    dropdown(
                        theme,
                        ("woven-rule-space", at),
                        space,
                        Icon::ChevronDown,
                        CONTROL,
                    )
                    .on_press(self.listener(cx, move |view, cx| {
                        let change = view.state.next_rule_space(at);
                        view.apply(change, cx);
                    })),
                )
                .child(
                    button(theme, ("woven-rule-remove", at), "Remove", false).on_press(
                        self.listener(cx, move |view, cx| {
                            let change = view.state.remove_rule(at);
                            view.apply(change, cx);
                        }),
                    ),
                );
            rows.push(
                setting_row(
                    theme,
                    ("woven-rule", at),
                    rule.site.to_string(),
                    Some(format!("From any app{profile}")),
                    None,
                    Some(end.into_any_element()),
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
            (SettingsRoom::SpacesProfiles, PROFILES) => self.profile_rows(theme, cx),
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
        match room {
            SettingsRoom::About => return vec![self.about_card(theme, cx)],
            SettingsRoom::ActivityLog => return self.activity(theme, cx),
            _ => {}
        }
        let mut sections = Vec::new();
        if room == SettingsRoom::LinkRouting {
            sections.push(note(theme, LINK_ROUTING_INTRO, 13.).into_any_element());
        }
        for group in room.groups() {
            let mut rows = self.leading_rows(theme, room, group, cx);
            for pref in self.state.prefs_in(room, group) {
                rows.push(self.pref_row(theme, pref, cx));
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
        let check = match self.state.get(Pref::CheckNow) {
            Control::Button(words) => words,
            _ => Pref::CheckNow.label(),
        };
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
                    ),
            )
            .child(
                button(theme, "woven-check-updates", check, true)
                    .on_press(self.listener(cx, |view, cx| view.press(Pref::CheckNow, cx))),
            );
        let mut rows = Vec::new();
        for group in SettingsRoom::About.groups() {
            for pref in self.state.prefs_in(SettingsRoom::About, group) {
                rows.push(self.pref_row(theme, pref, cx));
            }
        }
        div()
            .flex_none()
            .px(px(22.))
            .py(px(24.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .rounded(px(CARD_RADIUS))
            .bg(rgba(theme.well))
            .shadow(well(theme))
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
        let query = self.state.activity_query();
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
        let filter = dropdown(
            theme,
            "woven-activity-filter",
            self.state.activity_filter.label(),
            Icon::ChevronDown,
            FILTER,
        )
        .on_press(self.listener(cx, |view, cx| {
            view.update_state(cx, SettingsState::cycle_filter)
        }));
        let bar = div()
            .flex_none()
            .flex()
            .gap(px(10.))
            .child(search)
            .child(filter)
            .into_any_element();
        let shown = self.state.activity_shown();
        let rows: Vec<AnyElement> = match shown.is_empty() {
            true => {
                let words =
                    match query.is_empty() && self.state.activity_filter == ActivityFilter::All {
                        true => "No agent activity yet",
                        false => "No matching activity",
                    };
                vec![
                    setting_row(theme, "woven-activity-empty", words, None, None, None)
                        .text_color(rgba(theme.ink3))
                        .into_any_element(),
                ]
            }
            false => (shown.into_iter())
                .map(|(at, entry)| {
                    setting_row(
                        theme,
                        ("woven-activity", at),
                        activity_title(entry),
                        Some(activity_cue(entry)),
                        None,
                        Some(
                            div()
                                .flex_none()
                                .text_size(px(11.5))
                                .text_color(rgba(theme.ink3))
                                .child(format!("{} ›", entry.when))
                                .into_any_element(),
                        ),
                    )
                    .into_any_element()
                })
                .collect(),
        };
        vec![bar, section(theme, None, rows)]
    }

    fn pane(&self, theme: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let (title, sections): (SharedString, Vec<AnyElement>) = match self.state.results() {
            Some(found) => {
                let mut sections = Vec::new();
                for room in SettingsRoom::ALL {
                    let mut rows = Vec::new();
                    for pref in found.iter().filter(|pref| pref.room() == room) {
                        rows.push(self.pref_row(theme, *pref, cx));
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
            None => (self.state.room.name().into(), self.room_sections(theme, cx)),
        };
        div()
            .id("woven-settings-pane")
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
                    .text_size(px(TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink))
                    .child(title)
                    .children(self.typing_at(Typing::Search).map(|input| {
                        div()
                            .id("woven-settings-search")
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(px(0.))
                            .overflow_hidden()
                            .child(input)
                    })),
            )
            .children(sections)
            .into_any_element()
    }
}

const ACTIVITY_HINT: &str = "Filter by domain, thread, or action…";

fn draft_words(pref: Pref) -> (&'static str, &'static str) {
    match pref {
        Pref::AddLinkRule => ("github.com", "Add"),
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

fn well(theme: &Theme) -> Vec<BoxShadow> {
    vec![inset_top(theme.well_line), line(theme.well_line)]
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

fn section(theme: &Theme, label: Option<&str>, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .children(label.map(|label| {
            div()
                .mb(px(GROUP_GAP))
                .text_size(px(GROUP_TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(theme.ink3))
                .child(label.to_uppercase())
        }))
        .child(
            div()
                .px(px(CARD_PAD_X))
                .py(px(CARD_PAD_Y))
                .flex()
                .flex_col()
                .rounded(px(CARD_RADIUS))
                .bg(rgba(theme.well))
                .shadow(well(theme))
                .children(divided(theme, rows)),
        )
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

fn setting_row(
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
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .children(cue.map(|cue| {
            div()
                .text_size(px(ROW_CUE))
                .line_height(relative(1.4))
                .text_color(rgba(theme.ink3))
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
            false => theme.ink3,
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
        .px(px(10.))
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

fn toggle(theme: &Theme, on: bool, progress: f32) -> gpui::Div {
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
        let theme = theme_of(window);
        crate::skin::wear(glass::dark(theme), window, cx);
        self.sync_input(window, cx);
        let surface = self.state.prefs.surface;
        let rail = self.rail(theme, cx);
        let pane = self.pane(theme, cx);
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
            .on_key_down(cx.listener(Self::key_down))
            .child(rail)
            .child(pane);
        wp::foundation::focus::tab_keys(root)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{EntityInputHandler, Modifiers, TestAppContext, VisualTestContext, size};
    use woven_primitives::test_support::{keys, press, tap};

    use super::*;
    use crate::model::TabInfo;

    fn tab(id: u64) -> TabInfo {
        TabInfo {
            id,
            title: "Docs".into(),
            url: "https://docs.example".into(),
            pinned: false,
        }
    }

    fn space(id: u64, name: &str, profile: &str) -> Space {
        Space {
            id,
            name: name.into(),
            profile: profile.into(),
            tabs: vec![tab(id * 10), tab(id * 10 + 1)],
            selected: id * 10,
        }
    }

    fn profile(name: &str) -> Profile {
        Profile {
            name: name.into(),
            prefs: ProfilePrefs::default(),
        }
    }

    fn state() -> SettingsState {
        SettingsState::new(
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
        )
    }

    fn entry(agent: &str, action: &str, refused: &str) -> ActivityEntry {
        ActivityEntry {
            agent: agent.into(),
            action: action.into(),
            site: "rail.example".into(),
            refused: refused.into(),
            when: "now".into(),
        }
    }

    #[test]
    fn three_categories_hold_ten_rooms_and_about_is_pinned_apart() {
        let names = |category: Category| -> Vec<&str> {
            (SettingsRoom::ALL.into_iter())
                .filter(|room| room.category() == Some(category))
                .map(SettingsRoom::name)
                .collect()
        };
        assert_eq!(
            names(Category::General),
            [
                "General",
                "Spaces & Profiles",
                "Privacy & Passwords",
                "Shortcuts",
                "Sync & Account"
            ]
        );
        assert_eq!(
            names(Category::Agents),
            ["Providers", "Threads", "Activity Log"]
        );
        assert_eq!(
            names(Category::Features),
            ["Browsing & Dev Mode", "Link Routing"]
        );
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
    fn every_room_but_the_log_shows_at_least_one_pref() {
        let state = state();
        for room in SettingsRoom::ALL {
            let count: usize = (room.groups().iter())
                .map(|group| state.prefs_in(room, group).len())
                .sum();
            assert_eq!(
                count > 0,
                room != SettingsRoom::ActivityLog,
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
            [Pref::Surface, Pref::Theme]
        );
        assert_eq!(
            state.prefs_in(SettingsRoom::General, "Default browser"),
            [Pref::DefaultBrowser, Pref::SearchEngine]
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
        assert_eq!(state.get(Pref::DefaultBrowser), Control::Button("Default"));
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
    fn privacy_is_strict_by_default_and_agent_autofill_is_a_real_opt_in() {
        let prefs = Preferences::default();
        assert!(!prefs.crash_reports && !prefs.daily_counts);
        assert!(prefs.webrtc_public_interface_only && prefs.shield && prefs.clean_links);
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
    fn every_switch_and_choice_round_trips() {
        let mut state = state();
        state.models = vec![ModelChoice {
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
                ("Install CLI", Pref::InstallCli)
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
        assert_eq!(state.next_rule_space(0), Some(Change::LinkRules));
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
        assert_eq!(state.results(), Some(vec![Pref::WebRtcPublicOnly]));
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
        state.activity = vec![
            entry("Claude", "click", ""),
            entry("Codex", "type", "Look only"),
            entry("Claude", "navigate", ""),
        ];
        assert_eq!(activity_title(&state.activity[0]), "rail.example · click");
        assert_eq!(activity_cue(&state.activity[0]), "Claude · Allowed");
        assert_eq!(
            activity_cue(&state.activity[1]),
            "Codex · Refused: Look only"
        );
        state.open(SettingsRoom::ActivityLog);
        state.key("c", false, Some("claude"));
        assert_eq!(state.activity_query(), "claude");
        assert_eq!(state.query(), "", "typing in the log searches the log");
        assert_eq!(state.activity_shown().len(), 2);
        state.cycle_filter();
        assert_eq!(state.activity_filter.label(), "Actions");
        state.cycle_filter();
        assert!(state.activity_shown().is_empty(), "no refused Claude rows");
        state.cycle_filter();
        assert_eq!(state.escape(), None);
        assert_eq!(state.activity_query(), "");
        assert_eq!(state.escape(), Some(Request::Close));
    }

    #[test]
    fn threads_off_hides_their_rows() {
        let mut state = state();
        assert!(state.shown(Pref::ReasoningEffort));
        state.toggle(Pref::Threads);
        assert_eq!(
            state.prefs_in(SettingsRoom::Threads, "Defaults"),
            [Pref::Threads]
        );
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
                state.open(SettingsRoom::Threads);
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
        assert!(drawn("Activity Log", &view, cx));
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
        assert!(drawn("Copy MCP config", &view, cx) && drawn("Install CLI", &view, cx));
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
        assert!(drawn("Work", &view, cx) && drawn("Manage", &view, cx));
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
    fn guardrails_manage_opens_the_blocked_list(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx);
        open_room(SettingsRoom::Threads, &view, cx);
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
        assert_eq!(mark.label.as_ref(), "Sync & Account");
        for room in SettingsRoom::ALL {
            let id = format!("settings-room-{room:?}").to_lowercase();
            let mark = crate::probe::find(&id).unwrap_or_else(|| panic!("{id} not drawn"));
            assert_eq!(mark.label.as_ref(), room.name());
        }
    }

    #[gpui::test]
    fn arrows_in_the_rail_step_over_headings_and_open_rooms(cx: &mut TestAppContext) {
        let (view, _, cx) = sized(cx);
        click(cx, "settings-room-syncaccount");
        assert_eq!(room(&view, cx), SettingsRoom::SyncAccount);
        keys(cx, "down");
        assert_eq!(room(&view, cx), SettingsRoom::Providers);
        keys(cx, "up up");
        assert_eq!(room(&view, cx), SettingsRoom::Shortcuts);
        click(cx, "settings-room-linkrouting");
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
            Some(vec![Pref::WebRtcPublicOnly])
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
            Some(vec![Pref::WebRtcPublicOnly])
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
                state.activity = vec![
                    entry("Claude", "click", ""),
                    entry("Codex", "type", "Look only"),
                ];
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
