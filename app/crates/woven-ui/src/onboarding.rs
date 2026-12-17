use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Background, BoxShadow, ClickEvent, Context, Div, ElementId, Entity,
    FocusHandle, Focusable, FontWeight, Render, SharedString, Subscription, Svg, Toggled, Window,
    WindowAppearance, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
    relative, rgba, size, svg,
};
use woven_primitives as wp;
use woven_primitives::controls::RadioGroupPart;
use woven_primitives::prelude::{Key, Primitive};
use woven_text_input::{Colors, TextInput};

use crate::rail::{LIGHT_GREEN, LIGHT_RED, LIGHT_YELLOW};
use crate::skin;
use crate::tokens::{SurfaceStyle, Theme};

pub const WIDTH: f32 = 1240.;
pub const HEIGHT: f32 = 780.;
pub const FULL_WIDTH: f32 = 1440.;
pub const FULL_HEIGHT: f32 = 900.;
pub const RAIL_WIDTH: f32 = 548.;
pub const WELCOME_RAIL: f32 = 640.;
pub const TITLE: f32 = 32.;
pub const HERO: f32 = 52.;
pub const FINALE_HERO: f32 = 56.;
pub const HEADLINE: f32 = 34.;
pub const GESTURE_TITLE: f32 = 17.;
pub const LEDE: f32 = 15.;
pub const BUTTON: f32 = 40.;
pub const FIELD: f32 = 44.;
pub const CTA: f32 = 46.;
pub const SWITCH_WIDTH: f32 = 36.;
pub const SWITCH_HEIGHT: f32 = 21.;
pub const CHECK: f32 = 20.;
pub const GRID: f32 = 64.;
pub const WATERMARK: f32 = 0.045;
pub const DISPLAY: &str = "Outfit";
pub const IMPORT_TIME: Duration = Duration::from_millis(1400);
const WAIT_FOR_IMPORT: f32 = 0.85;
pub const CLI_LINE: Duration = Duration::from_millis(260);
pub const REVEAL_SPAN: f32 = 0.3;
pub const DEFAULT_SPACE: &str = "Studio";
pub const HOME: &str = "wovenbrowser.com";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub canvas: u32,
    pub raised: u32,
    pub stage: u32,
    pub ink: u32,
    pub ink2: u32,
    pub ink3: u32,
    pub ink4: u32,
    pub hair: u32,
    pub hair2: u32,
    pub input: u32,
    pub card_on: u32,
    pub seg: u32,
    pub seg_on: u32,
    pub track: u32,
    pub done: u32,
    pub lift: u32,
    pub shade: u32,
    pub glow: u32,
    pub dusk: u32,
    pub amber: u32,
    pub amber_wash: u32,
    pub button: u32,
    pub button_ink: u32,
}

pub const WARM_CORD: Palette = Palette {
    canvas: 0xF3F0E8FF,
    raised: 0xFBF9F4FF,
    stage: 0xEAE6DCFF,
    ink: 0x161618FF,
    ink2: 0x161618B3,
    ink3: 0x16161875,
    ink4: 0x1616183D,
    hair: 0x1616181A,
    hair2: 0x1616182E,
    input: 0xFFFFFFFF,
    card_on: 0xFFFFFFFF,
    seg: 0xEAE6DCFF,
    seg_on: 0xFFFFFFFF,
    track: 0x16161821,
    done: 0x16161873,
    lift: 0x1616181A,
    shade: 0x1616182E,
    glow: 0xFFFFFF8C,
    dusk: 0x1616180A,
    amber: crate::tokens::LIGHT.signal,
    amber_wash: 0xD58A3C24,
    button: 0x161618FF,
    button_ink: 0xFBF9F4FF,
};

pub const WARM_CHARCOAL: Palette = Palette {
    canvas: 0x141416FF,
    raised: 0x1C1D21FF,
    stage: 0x0E0F12FF,
    ink: 0xF3F0E8FF,
    ink2: 0xF3F0E8B8,
    ink3: 0xF3F0E875,
    ink4: 0xF3F0E838,
    hair: 0xF3F0E81A,
    hair2: 0xF3F0E82E,
    input: 0x1C1D21FF,
    card_on: 0x222328FF,
    seg: 0xF3F0E812,
    seg_on: 0x2A2B31FF,
    track: 0xF3F0E824,
    done: 0xF3F0E873,
    lift: 0x00000059,
    shade: 0x00000073,
    glow: 0xF3F0E80F,
    dusk: 0x00000059,
    amber: crate::tokens::DARK.signal,
    amber_wash: 0xE3A05A2E,
    button: 0xF3F0E8FF,
    button_ink: 0x141416FF,
};

impl Palette {
    pub fn of(dark: bool) -> &'static Palette {
        match dark {
            true => &WARM_CHARCOAL,
            false => &WARM_CORD,
        }
    }

    fn dark(&self) -> bool {
        self == &WARM_CHARCOAL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HostOs {
    MacOs,
    Windows,
    Linux,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub title: &'static str,
    pub keys: String,
    pub body: String,
}

impl HostOs {
    pub const ALL: [HostOs; 3] = [HostOs::MacOs, HostOs::Windows, HostOs::Linux];

    pub fn current() -> HostOs {
        match () {
            _ if cfg!(target_os = "macos") => HostOs::MacOs,
            _ if cfg!(target_os = "windows") => HostOs::Windows,
            _ => HostOs::Linux,
        }
    }

    pub fn browsers(self) -> &'static [Browser] {
        match self {
            HostOs::MacOs => &[Browser::Arc, Browser::Chrome, Browser::Safari],
            HostOs::Windows => &[
                Browser::Chrome,
                Browser::Edge,
                Browser::Firefox,
                Browser::Arc,
            ],
            HostOs::Linux => &[Browser::Chrome, Browser::Firefox, Browser::Brave],
        }
    }

    pub fn vaults(self) -> &'static [Vault] {
        match self {
            HostOs::MacOs => &[Vault::OnePassword, Vault::Bitwarden, Vault::ICloud],
            HostOs::Windows | HostOs::Linux => {
                &[Vault::OnePassword, Vault::Bitwarden, Vault::KeePassXc]
            }
        }
    }

    pub fn cli_path(self) -> &'static str {
        match self {
            HostOs::MacOs => "~/.local/bin/woven",
            HostOs::Windows => "%LOCALAPPDATA%\\woven\\bin\\woven.exe",
            HostOs::Linux => "~/.local/bin/woven",
        }
    }

    pub fn cli_dir(self) -> &'static str {
        match self {
            HostOs::MacOs => "~/.local/bin",
            HostOs::Windows => "%LOCALAPPDATA%\\woven\\bin",
            HostOs::Linux => "~/.local/bin",
        }
    }

    pub fn shell(self) -> &'static str {
        match self {
            HostOs::MacOs => "zsh",
            HostOs::Windows => "PowerShell",
            HostOs::Linux => "bash",
        }
    }

    pub fn modifier(self) -> &'static str {
        match self {
            HostOs::MacOs => "⌘",
            HostOs::Windows | HostOs::Linux => "Ctrl",
        }
    }

    pub fn chord(self, key: &str) -> String {
        match self {
            HostOs::MacOs => format!("⌘{key}"),
            HostOs::Windows | HostOs::Linux => format!("Ctrl+{key}"),
        }
    }

    pub fn click(self, with: Click) -> String {
        match (self, with) {
            (HostOs::MacOs, Click::Shift) => "⇧Click".into(),
            (HostOs::MacOs, Click::Option) => "⌥Click".into(),
            (_, Click::Shift) => "Shift+Click".into(),
            (_, Click::Option) => "Alt+Click".into(),
        }
    }

    pub fn gestures(self) -> [Gesture; 4] {
        let (t, l, s) = (self.chord("T"), self.chord("L"), self.chord("S"));
        [
            Gesture {
                title: "One Field",
                keys: format!("{t} · {l}"),
                body: format!(
                    "Press {t} for Search or Ask. Press {l} to edit the current address."
                ),
            },
            Gesture {
                title: "Sidebar",
                keys: s.clone(),
                body: format!(
                    "Press {s} or click the sidebar button to see Spaces, pins, tabs and Tasks."
                ),
            },
            Gesture {
                title: "Link Peek",
                keys: self.click(Click::Shift),
                body: "Preview any link in a clean floating sheet without leaving the page; press Esc to drop back.".into(),
            },
            Gesture {
                title: "Split View",
                keys: self.click(Click::Option),
                body: "Open any link side by side, or drag a tab onto either edge of the window to split.".into(),
            },
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Click {
    Shift,
    Option,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Browser {
    Arc,
    Chrome,
    Safari,
    Edge,
    Firefox,
    Brave,
    Ilo,
    Dia,
    Ardia,
    Vivaldi,
    Opera,
    Chromium,
    Helium,
    Zen,
    LibreWolf,
}

pub const OFFERED: usize = 4;

impl Browser {
    pub const ALL: [Browser; 15] = [
        Browser::Arc,
        Browser::Chrome,
        Browser::Safari,
        Browser::Edge,
        Browser::Firefox,
        Browser::Brave,
        Browser::Ilo,
        Browser::Dia,
        Browser::Ardia,
        Browser::Vivaldi,
        Browser::Opera,
        Browser::Chromium,
        Browser::Helium,
        Browser::Zen,
        Browser::LibreWolf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Browser::Arc => "Arc",
            Browser::Chrome => "Chrome",
            Browser::Safari => "Safari",
            Browser::Edge => "Edge",
            Browser::Firefox => "Firefox",
            Browser::Brave => "Brave",
            Browser::Ilo => "ilo",
            Browser::Dia => "Dia",
            Browser::Ardia => "Ardia",
            Browser::Vivaldi => "Vivaldi",
            Browser::Opera => "Opera",
            Browser::Chromium => "Chromium",
            Browser::Helium => "Helium",
            Browser::Zen => "Zen",
            Browser::LibreWolf => "LibreWolf",
        }
    }

    pub fn named(name: &str) -> Option<Browser> {
        Browser::ALL
            .into_iter()
            .find(|browser| browser.name() == name)
    }

    pub fn badge(self) -> u32 {
        match self {
            Browser::Arc => 0x2563EBFF,
            Browser::Chrome => 0x10B981FF,
            Browser::Safari => 0x0284C7FF,
            Browser::Edge => 0x0EA5E9FF,
            Browser::Firefox => 0xEA580CFF,
            Browser::Brave => 0xF97316FF,
            Browser::Ilo => 0x18181BFF,
            Browser::Dia => 0x7C3AEDFF,
            Browser::Ardia => 0xBE185DFF,
            Browser::Vivaldi => 0xDC2626FF,
            Browser::Opera => 0xE11D48FF,
            Browser::Chromium => 0x3B82F6FF,
            Browser::Helium => 0x0F766EFF,
            Browser::Zen => 0x52525BFF,
            Browser::LibreWolf => 0x2563EBFF,
        }
    }

    fn letter(self) -> String {
        self.name()
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Vault {
    OnePassword,
    Bitwarden,
    ICloud,
    KeePassXc,
}

impl Vault {
    pub fn short(self) -> &'static str {
        match self {
            Vault::OnePassword => "1Password",
            Vault::Bitwarden => "Bitwarden",
            Vault::ICloud => "iCloud Passwords",
            Vault::KeePassXc => "KeePassXC",
        }
    }

    pub fn name(self, os: HostOs) -> String {
        match (self, os) {
            (Vault::OnePassword, HostOs::MacOs) => "1Password (Touch ID)".into(),
            (Vault::OnePassword, HostOs::Windows) => "1Password (Windows Hello)".into(),
            _ => self.short().into(),
        }
    }

    pub fn unlock(self, os: HostOs) -> &'static str {
        match (self, os) {
            (Vault::OnePassword | Vault::ICloud, HostOs::MacOs) => "Touch ID",
            (Vault::OnePassword, HostOs::Windows) => "Windows Hello",
            (Vault::OnePassword, HostOs::Linux) => "your 1Password unlock",
            (Vault::Bitwarden, _) => "your Bitwarden unlock",
            _ => "your vault's unlock",
        }
    }

    pub fn blurb(self, os: HostOs) -> String {
        match (self, os) {
            (Vault::OnePassword, HostOs::Linux) => "Unlock & autofill extension".into(),
            (Vault::OnePassword, _) => format!("{} unlock & autofill extension", self.unlock(os)),
            (Vault::Bitwarden, _) => "Open-source vault & passkeys".into(),
            (Vault::ICloud, _) => "Sync with macOS & iPhone Keychain".into(),
            (Vault::KeePassXc, _) => "Local vault through KeePassXC-Browser".into(),
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            Vault::ICloud => "Enable",
            _ => "Install",
        }
    }

    fn badge(self) -> (u32, &'static str) {
        match self {
            Vault::OnePassword => (0x2563EBFF, "icons/key-round.svg"),
            Vault::Bitwarden => (0x175DDCFF, "icons/shield.svg"),
            Vault::ICloud => (0x161618FF, "icons/cloud.svg"),
            Vault::KeePassXc => (0x6CAC4DFF, "icons/lock.svg"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::Auto, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::Auto => "Auto",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn dark(self, os_dark: bool) -> bool {
        match self {
            Appearance::Auto => os_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        }
    }
}

pub const SURFACES: [SurfaceStyle; 2] = [SurfaceStyle::Glass, SurfaceStyle::Solid];

pub fn surface_label(style: SurfaceStyle) -> &'static str {
    match style {
        SurfaceStyle::Glass => "Glass",
        SurfaceStyle::Solid => "Solid",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SidebarMode {
    #[default]
    Compact,
    Expanded,
}

pub const RAIL_COMPACT: f32 = 48.;
pub const RAIL_EXPANDED: f32 = 260.;

impl SidebarMode {
    pub const ALL: [SidebarMode; 2] = [SidebarMode::Compact, SidebarMode::Expanded];

    pub fn label(self) -> &'static str {
        match self {
            SidebarMode::Compact => "Compact",
            SidebarMode::Expanded => "Expanded",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            SidebarMode::Compact => RAIL_COMPACT,
            SidebarMode::Expanded => RAIL_EXPANDED,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AddressPill {
    #[default]
    Smart,
    Minimal,
}

impl AddressPill {
    pub const ALL: [AddressPill; 2] = [AddressPill::Smart, AddressPill::Minimal];

    pub fn label(self) -> &'static str {
        match self {
            AddressPill::Smart => "Smart",
            AddressPill::Minimal => "Minimal",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Antigravity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Model {
    pub provider: Provider,
    pub id: &'static str,
    pub label: &'static str,
    pub cue: &'static str,
}

const ANTHROPIC_MODELS: [Model; 3] = [
    Model {
        provider: Provider::Anthropic,
        id: "claude-opus-5-5",
        label: "Claude Opus 5.5",
        cue: "",
    },
    Model {
        provider: Provider::Anthropic,
        id: "claude-sonnet-5-5",
        label: "Claude Sonnet 5.5",
        cue: "Fast",
    },
    Model {
        provider: Provider::Anthropic,
        id: "claude-haiku-5-5",
        label: "Claude Haiku 5.5",
        cue: "Fastest",
    },
];

const OPENAI_MODELS: [Model; 1] = [Model {
    provider: Provider::OpenAi,
    id: "codex",
    label: "GPT-5.3-Codex",
    cue: "OpenAI",
}];

const ANTIGRAVITY_MODELS: [Model; 3] = [
    Model {
        provider: Provider::Antigravity,
        id: "gemini-4-neon",
        label: "Gemini 4 Neon",
        cue: "",
    },
    Model {
        provider: Provider::Antigravity,
        id: "gemini-4-carbon",
        label: "Gemini 4 Carbon",
        cue: "Fast",
    },
    Model {
        provider: Provider::Antigravity,
        id: "gemini-4-hydrogen",
        label: "Gemini 4 Hydrogen",
        cue: "Fastest",
    },
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProviderSetup {
    #[default]
    SignIn,
    Install,
    Unavailable(&'static str),
}

impl ProviderSetup {
    fn label(self) -> &'static str {
        match self {
            Self::SignIn => "Sign in",
            Self::Install => "Install and sign in",
            Self::Unavailable(why) => why,
        }
    }

    pub fn available(self) -> bool {
        !matches!(self, Self::Unavailable(_))
    }
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Anthropic, Provider::OpenAi, Provider::Antigravity];

    pub fn label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic · Claude",
            Provider::OpenAi => "OpenAI · ChatGPT",
            Provider::Antigravity => "Google · Antigravity",
        }
    }

    pub fn cli(self) -> &'static str {
        match self {
            Provider::Anthropic => "Claude",
            Provider::OpenAi => "ChatGPT",
            Provider::Antigravity => "agy",
        }
    }

    pub fn connected(self) -> String {
        match self {
            Provider::OpenAi => format!("Signed in with {}", self.cli()),
            Provider::Anthropic | Provider::Antigravity => {
                format!("Connected via local {} CLI", self.cli())
            }
        }
    }

    pub fn models(self) -> &'static [Model] {
        match self {
            Provider::Anthropic => &ANTHROPIC_MODELS,
            Provider::OpenAi => &OPENAI_MODELS,
            Provider::Antigravity => &ANTIGRAVITY_MODELS,
        }
    }

    fn badge(self) -> (u32, Mark<'static>) {
        match self {
            Provider::Anthropic => (0xD97757FF, Mark::Icon("makers/claude-spark.svg", 0.)),
            Provider::OpenAi => (0x10A37FFF, Mark::Icon("makers/openai-blossom.svg", 0.)),
            Provider::Antigravity => (0x4285F4FF, Mark::Letter("A", 0.)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Effort {
    Low,
    #[default]
    Medium,
    High,
}

impl Effort {
    pub fn label(self) -> &'static str {
        match self {
            Effort::Low => "Low",
            Effort::Medium => "Medium",
            Effort::High => "High",
        }
    }

    pub fn next(self) -> Effort {
        match self {
            Effort::Low => Effort::Medium,
            Effort::Medium => Effort::High,
            Effort::High => Effort::Low,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum McpMode {
    #[default]
    ReadOnly,
    Guard,
    Full,
}

impl McpMode {
    pub const ALL: [McpMode; 3] = [McpMode::ReadOnly, McpMode::Guard, McpMode::Full];

    pub fn label(self) -> &'static str {
        match self {
            McpMode::ReadOnly => "Read only",
            McpMode::Guard => "Guard",
            McpMode::Full => "Full",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            McpMode::ReadOnly => "read-only",
            McpMode::Guard => "guard",
            McpMode::Full => "full",
        }
    }

    pub fn means(self) -> &'static str {
        match self {
            McpMode::ReadOnly => "agents read pages and never act",
            McpMode::Guard => "agents act and ask before anything sensitive",
            McpMode::Full => "agents act on sites you granted without asking",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ImportPhase {
    #[default]
    Idle,
    Importing {
        progress: f32,
    },
    Done,
}

impl ImportPhase {
    pub fn progress(self) -> f32 {
        match self {
            ImportPhase::Idle => 0.,
            ImportPhase::Importing { progress } => progress.clamp(0., 1.),
            ImportPhase::Done => 1.,
        }
    }

    pub fn reveal(self, index: usize, count: usize) -> f32 {
        let start = index as f32 / count.max(1) as f32 * (1. - REVEAL_SPAN);
        ((self.progress() - start) / REVEAL_SPAN).clamp(0., 1.)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CliInstallState {
    #[default]
    Ready,
    Installing {
        step: usize,
    },
    Installed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Welcome,
    Browser,
    Material,
    Agents,
    Passwords,
    Cli,
    Woven,
}

impl Step {
    pub const ALL: [Step; 7] = [
        Step::Welcome,
        Step::Browser,
        Step::Material,
        Step::Agents,
        Step::Passwords,
        Step::Cli,
        Step::Woven,
    ];

    pub fn index(self) -> usize {
        Step::ALL.iter().position(|&step| step == self).unwrap_or(0)
    }

    pub fn next(self) -> Step {
        Step::ALL[(self.index() + 1).min(Step::ALL.len() - 1)]
    }

    pub fn back(self) -> Step {
        Step::ALL[self.index().saturating_sub(1)]
    }

    pub fn count(self) -> String {
        format!("{:02} / {:02}", self.index() + 1, Step::ALL.len())
    }

    pub fn title(self) -> &'static str {
        match self {
            Step::Welcome => "The web,\nwithout the noise.",
            Step::Browser => "Bring your browser.",
            Step::Material => "Set your material.",
            Step::Agents => "Choose your AI provider.",
            Step::Passwords => "Keep your vault sealed.",
            Step::Cli => "Connect your dev tools.",
            Step::Woven => "You’re woven in.",
        }
    }

    pub fn lede(self) -> &'static str {
        match self {
            Step::Welcome => {
                "Full-bleed pages, effortless Spaces, and your own AI agents — open source and built to stay yours."
            }
            Step::Browser => {
                "Import Spaces, pinned tabs, and history directly on this machine. Nothing leaves it."
            }
            Step::Material => {
                "Choose translucent Liquid Glass or crisp Solid, and name your first Space."
            }
            Step::Agents => {
                "Connect a provider you already use or skip this step. You can add a local model or your own server in Settings → Models."
            }
            Step::Passwords => {
                "Install your password manager now so sign-ins work from tab one. Agents get sessions, never passwords."
            }
            Step::Cli => {
                "Let T3 Code, Cursor, Claude Code, or your terminal drive woven in isolated tabs under your rules."
            }
            Step::Woven => {
                "Four quiet gestures are all you need. Everything else stays out of sight until you reach for it."
            }
        }
    }

    pub fn full_bleed(self) -> bool {
        matches!(self, Step::Welcome | Step::Woven)
    }
}

pub const SEED_FAVORITES: [&str; 4] = ["GitHub", "Linear", "Figma", "Mail"];
pub const SEED_TABS: [&str; 3] = [HOME, "Release Notes", "Engineering Notes"];
const MARK_COLORS: [u32; 6] = [
    0x18181BFF, 0x5E6AD2FF, 0x0F766EFF, 0xEA580CFF, 0x2563EBFF, 0x7C3AEDFF,
];

pub fn mark_of(name: &str) -> (String, u32) {
    let letter = (name.chars().find(|c| c.is_alphanumeric()))
        .unwrap_or('w')
        .to_uppercase()
        .to_string();
    let color = match SEED_FAVORITES.iter().position(|seed| *seed == name) {
        Some(at) => MARK_COLORS[at],
        None => MARK_COLORS[name.bytes().map(usize::from).sum::<usize>() % MARK_COLORS.len()],
    };
    (letter, color)
}

pub fn spring(t: f32) -> f32 {
    match t {
        t if t <= 0. => 0.,
        t if t >= 1. => 1.,
        t => 1. - (-6. * t).exp() * (10. * t).cos(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnboardingConfig {
    pub os: HostOs,
    pub version: SharedString,
    pub mono: SharedString,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detected {
    pub browser: Browser,
    pub profiles: Vec<String>,
    pub kinds: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Out,
    SigningIn,
    In,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BroughtSpace {
    pub name: String,
    pub pins: usize,
    pub tabs: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brought {
    pub spaces: Vec<BroughtSpace>,
    pub favorites: Vec<String>,
    pub tabs: Vec<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favorite {
    pub name: String,
    pub kept: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OnboardingAction {
    Step(Step),
    ChooseBrowser(Browser),
    Import(Browser),
    SkipImport,
    KeepFavorite(usize, bool),
    Appearance(Appearance),
    Surface(SurfaceStyle),
    Sidebar(SidebarMode),
    AddressPill(AddressPill),
    NameSpace(String),
    Connect(Provider),
    CancelSignIn(Provider),
    AddProvider,
    DefaultModel(Model),
    Effort(Effort),
    Vault(Vault),
    InstallVault(Vault),
    InstallCli {
        path: &'static str,
        mcp: bool,
        mode: McpMode,
    },
    Mcp(bool),
    CopyMcpConfig,
    McpMode(McpMode),
    Telemetry(bool),
    MakeDefault,
    Finish {
        space: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum McpConfig {
    #[default]
    Prepare,
    Preparing,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OnboardingState {
    pub config: OnboardingConfig,
    pub os_dark: bool,
    pub step: Step,
    pub browser: Browser,
    pub detected: Vec<Detected>,
    pub import: ImportPhase,
    pub brought: Option<Brought>,
    pub favorites: Vec<Favorite>,
    pub appearance: Appearance,
    pub surface: SurfaceStyle,
    pub sidebar: SidebarMode,
    pub address: AddressPill,
    pub space: String,
    pub provider_setup: [ProviderSetup; Provider::ALL.len()],
    pub connected: Vec<Provider>,
    pub signing_in: Vec<Provider>,
    pub failed: Vec<(Provider, String)>,
    pub added: Vec<Provider>,
    pub adding: bool,
    pub model: Option<Model>,
    pub effort: Effort,
    pub vault: Vault,
    pub opened_vaults: Vec<Vault>,
    pub cli: CliInstallState,
    pub cli_location: Option<String>,
    pub cli_hint: Option<&'static str>,
    pub mcp: bool,
    pub mcp_config: McpConfig,
    pub mcp_mode: McpMode,
    pub copied: bool,
    pub telemetry: bool,
    pub made_default: bool,
    await_results: bool,
    clock: Duration,
}

impl OnboardingState {
    pub fn new(config: OnboardingConfig, os_dark: bool) -> Self {
        let os = config.os;
        Self {
            config,
            os_dark,
            step: Step::Welcome,
            browser: os.browsers()[0],
            detected: Vec::new(),
            import: ImportPhase::Idle,
            brought: None,
            favorites: Vec::new(),
            appearance: Appearance::Auto,
            surface: SurfaceStyle::Glass,
            sidebar: SidebarMode::Compact,
            address: AddressPill::Smart,
            space: DEFAULT_SPACE.into(),
            provider_setup: [ProviderSetup::SignIn; Provider::ALL.len()],
            connected: Vec::new(),
            signing_in: Vec::new(),
            failed: Vec::new(),
            added: Vec::new(),
            adding: false,
            model: None,
            effort: Effort::Medium,
            vault: os.vaults()[0],
            opened_vaults: Vec::new(),
            cli: CliInstallState::Ready,
            cli_location: None,
            cli_hint: None,
            mcp: false,
            mcp_config: McpConfig::Prepare,
            mcp_mode: McpMode::ReadOnly,
            copied: false,
            telemetry: false,
            made_default: false,
            await_results: false,
            clock: Duration::ZERO,
        }
    }

    pub fn os(&self) -> HostOs {
        self.config.os
    }

    pub fn dark(&self) -> bool {
        self.appearance.dark(self.os_dark)
    }

    pub fn palette(&self) -> &'static Palette {
        Palette::of(self.dark())
    }

    pub fn theme(&self) -> &'static Theme {
        Theme::of(self.dark())
    }

    pub fn space_name(&self) -> &str {
        match self.space.trim() {
            "" => DEFAULT_SPACE,
            name => name,
        }
    }

    pub fn profiles(&self, browser: Browser) -> Option<&[String]> {
        (self.detected.iter())
            .find(|each| each.browser == browser)
            .map(|each| each.profiles.as_slice())
    }

    pub fn kinds(&self, browser: Browser) -> Option<&[String]> {
        (self.detected.iter())
            .find(|each| each.browser == browser)
            .map(|each| each.kinds.as_slice())
    }

    pub fn here(&self, browser: Browser) -> bool {
        self.profiles(browser).is_some()
    }

    pub fn offered(&self) -> Vec<Browser> {
        let found = self.detected.iter().map(|each| each.browser);
        let mut offered: Vec<Browser> = Vec::new();
        for browser in found.chain(self.os().browsers().iter().copied()) {
            if offered.len() < OFFERED && !offered.contains(&browser) {
                offered.push(browser);
            }
        }
        if !offered.contains(&self.browser)
            && let Some(last) = offered.last_mut()
        {
            *last = self.browser;
        }
        offered
    }

    pub fn link(&self, provider: Provider) -> Link {
        let failed = self.failed.iter().find(|(each, _)| *each == provider);
        match (
            self.connected.contains(&provider),
            self.signing_in.contains(&provider),
            failed,
        ) {
            (true, _, _) => Link::In,
            (false, true, _) => Link::SigningIn,
            (false, false, Some((_, why))) => Link::Failed(why.clone()),
            (false, false, None) => Link::Out,
        }
    }

    pub fn setup(&self, provider: Provider) -> ProviderSetup {
        self.provider_setup[provider as usize]
    }

    pub fn shown_providers(&self) -> Vec<Provider> {
        (Provider::ALL.into_iter())
            .filter(|&provider| {
                matches!(self.link(provider), Link::In | Link::SigningIn)
                    || self.setup(provider).available()
                        && (self.added.contains(&provider)
                            || matches!(self.link(provider), Link::Failed(_)))
            })
            .collect()
    }

    pub fn addable_providers(&self) -> Vec<Provider> {
        let shown = self.shown_providers();
        (Provider::ALL.into_iter())
            .filter(|provider| !shown.contains(provider))
            .collect()
    }

    pub fn linked(&mut self, provider: Provider, link: Link) {
        self.signing_in.retain(|each| *each != provider);
        self.connected.retain(|each| *each != provider);
        self.failed.retain(|(each, _)| *each != provider);
        match link {
            Link::Out => {}
            Link::SigningIn => self.signing_in.push(provider),
            Link::In => self.connected.push(provider),
            Link::Failed(why) => self.failed.push((provider, why)),
        }
        let kept = self
            .model
            .filter(|model| self.connected.contains(&model.provider));
        self.model = kept
            .or_else(|| (self.connected.first()).and_then(|first| first.models().first().copied()));
    }

    pub fn browser_cue(&self, browser: Browser) -> String {
        let plural = counted;
        match (&self.brought, self.import) {
            (Some(brought), ImportPhase::Done) if browser == self.browser => format!(
                "{} · {}",
                plural(brought.spaces.len(), "Space", "Spaces"),
                plural(
                    brought.spaces.iter().map(|space| space.pins).sum(),
                    "pin",
                    "pins"
                )
            ),
            _ => match self.profiles(browser) {
                Some(profiles) => plural(profiles.len(), "profile", "profiles"),
                None => "Not on this machine".into(),
            },
        }
    }

    pub fn kept_favorites(&self) -> Vec<&str> {
        (self.favorites.iter())
            .filter(|favorite| favorite.kept)
            .map(|favorite| favorite.name.as_str())
            .collect()
    }

    fn clear_import(&mut self) {
        self.import = ImportPhase::Idle;
        self.brought = None;
        self.favorites.clear();
    }

    pub fn bring(&mut self, brought: Brought) {
        self.favorites.clear();
        if !brought.favorites.is_empty() {
            self.favorites = (brought.favorites.iter().take(SEED_FAVORITES.len()))
                .map(|name| Favorite {
                    name: name.clone(),
                    kept: true,
                })
                .collect();
        }
        self.brought = Some(brought);
    }

    pub fn act(&mut self, action: &OnboardingAction) {
        match action {
            OnboardingAction::Step(step) => {
                if *step == Step::Welcome && self.importing() {
                    self.clear_import();
                }
                self.step = *step;
            }
            OnboardingAction::ChooseBrowser(browser) => {
                if self.browser != *browser && !self.importing() {
                    self.browser = *browser;
                    self.clear_import();
                }
            }
            OnboardingAction::Import(browser) => {
                if !self.importing() && self.here(*browser) {
                    self.clear_import();
                    self.browser = *browser;
                    self.import = ImportPhase::Importing { progress: 0. };
                }
            }
            OnboardingAction::SkipImport => {
                self.clear_import();
                self.step = Step::Material;
            }
            OnboardingAction::KeepFavorite(at, kept) => {
                if let Some(favorite) = self.favorites.get_mut(*at) {
                    favorite.kept = *kept;
                }
            }
            OnboardingAction::Appearance(appearance) => self.appearance = *appearance,
            OnboardingAction::Surface(surface) => self.surface = *surface,
            OnboardingAction::Sidebar(sidebar) => self.sidebar = *sidebar,
            OnboardingAction::AddressPill(address) => self.address = *address,
            OnboardingAction::NameSpace(name) => self.space = name.trim().to_string(),
            OnboardingAction::Connect(provider) => {
                if !self.setup(*provider).available() {
                    return;
                }
                if !self.added.contains(provider) {
                    self.added.push(*provider);
                }
                self.adding = false;
                if matches!(self.link(*provider), Link::Out | Link::Failed(_)) {
                    self.linked(*provider, Link::SigningIn);
                }
            }
            OnboardingAction::CancelSignIn(provider) => {
                if self.link(*provider) == Link::SigningIn {
                    self.linked(*provider, Link::Out);
                }
            }
            OnboardingAction::AddProvider => {
                self.adding = !self.adding && !self.addable_providers().is_empty();
            }
            OnboardingAction::DefaultModel(model) => {
                if self.connected.contains(&model.provider) {
                    self.model = Some(*model);
                }
            }
            OnboardingAction::Effort(effort) => self.effort = *effort,
            OnboardingAction::Vault(vault) => self.vault = *vault,
            OnboardingAction::InstallVault(vault) => {
                self.vault = *vault;
                if !self.opened_vaults.contains(vault) {
                    self.opened_vaults.push(*vault);
                }
            }
            OnboardingAction::InstallCli { .. } => {
                if self.cli == CliInstallState::Ready {
                    self.cli = CliInstallState::Installing { step: 0 };
                    self.clock = Duration::ZERO;
                }
            }
            OnboardingAction::Mcp(on) => {
                self.mcp = *on;
                self.copied = false;
            }
            OnboardingAction::CopyMcpConfig => {}
            OnboardingAction::McpMode(mode) => self.mcp_mode = *mode,
            OnboardingAction::Telemetry(on) => self.telemetry = *on,
            OnboardingAction::MakeDefault => self.made_default = true,
            OnboardingAction::Finish { .. } => {}
        }
    }

    pub fn importing(&self) -> bool {
        matches!(self.import, ImportPhase::Importing { .. })
    }

    pub fn animating(&self) -> bool {
        if self.await_results {
            return matches!(self.import, ImportPhase::Importing { progress } if progress < WAIT_FOR_IMPORT);
        }
        self.importing() || matches!(self.cli, CliInstallState::Installing { .. })
    }

    pub fn advance(&mut self, dt: Duration) {
        if let ImportPhase::Importing { progress } = self.import {
            let progress = progress + dt.as_secs_f32() / IMPORT_TIME.as_secs_f32();
            self.import = if self.await_results {
                ImportPhase::Importing {
                    progress: progress.min(WAIT_FOR_IMPORT),
                }
            } else if progress >= 1. {
                ImportPhase::Done
            } else {
                ImportPhase::Importing { progress }
            };
        }
        if !self.await_results && matches!(self.cli, CliInstallState::Installing { .. }) {
            self.clock += dt;
            let step = (self.clock.as_millis() / CLI_LINE.as_millis()) as usize;
            self.cli = match step >= self.cli_lines().len() {
                true => CliInstallState::Installed,
                false => CliInstallState::Installing { step },
            };
        }
    }

    pub fn install_action(&self) -> OnboardingAction {
        OnboardingAction::InstallCli {
            path: self.os().cli_path(),
            mcp: self.mcp,
            mode: self.mcp_mode,
        }
    }

    pub fn command_path(&self) -> &str {
        self.cli_location
            .as_deref()
            .unwrap_or_else(|| self.os().cli_path())
    }

    pub fn cli_lines(&self) -> Vec<String> {
        vec![
            format!("Adding the command at {}", self.command_path()),
            match self.mcp {
                true => format!("{} · {}", self.mcp_mode.label(), self.mcp_mode.means()),
                false => "Local MCP stays off until you turn it on".into(),
            },
            "Check the installation in Settings → Developers.".into(),
        ]
    }

    pub fn visible_cli_lines(&self) -> usize {
        match self.cli {
            CliInstallState::Ready => 0,
            CliInstallState::Installing { step } => step + 1,
            CliInstallState::Installed => self.cli_lines().len(),
        }
    }

    pub fn status_lines(&self) -> [(&'static str, String); 3] {
        [
            (
                "cli",
                match self.cli {
                    CliInstallState::Installed => {
                        format!("{} ({})", self.command_path(), self.config.version)
                    }
                    CliInstallState::Installing { .. } => "installing…".into(),
                    CliInstallState::Ready => "not installed yet".into(),
                },
            ),
            (
                "mcp",
                match self.mcp {
                    true => "external access enabled".into(),
                    false => "off".into(),
                },
            ),
            (
                "default",
                format!("{} (activity log enabled)", self.mcp_mode.id()),
            ),
        ]
    }

    pub fn models(&self) -> Vec<Model> {
        self.connected
            .iter()
            .flat_map(|provider| provider.models().iter().copied())
            .collect()
    }

    pub fn summary(&self) -> [(String, String); 4] {
        [
            (
                self.space_name().into(),
                format!(
                    "· {}",
                    match self.surface {
                        SurfaceStyle::Glass => "Liquid Glass",
                        SurfaceStyle::Solid => "Solid",
                    }
                ),
            ),
            match self.model {
                Some(model) => (model.label.into(), "default".into()),
                None => ("No model".into(), "yet".into()),
            },
            match self.opened_vaults.last() {
                Some(vault) => (vault.short().into(), "store opened".into()),
                None => ("Password manager".into(), "skipped".into()),
            },
            match (self.cli, self.mcp) {
                (CliInstallState::Installed, true) => {
                    ("CLI & MCP".into(), self.mcp_mode.id().into())
                }
                (CliInstallState::Installed, false) => ("CLI installed".into(), "MCP off".into()),
                (CliInstallState::Installing { .. }, _) => ("CLI".into(), "installing…".into()),
                (_, true) => ("MCP".into(), self.mcp_mode.id().into()),
                (_, false) => ("MCP".into(), "off".into()),
            },
        ]
    }
}

pub trait OnboardingHost {
    fn await_results(&self) -> bool {
        false
    }

    fn act(&self, action: &OnboardingAction, state: &OnboardingState, cx: &mut App);
}

fn said(words: impl Into<SharedString>) -> SharedString {
    let words = words.into();
    #[cfg(test)]
    crate::button::BUILT.with_borrow_mut(|built| built.push(words.to_string()));
    words
}

fn os_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

type Listener = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type Shared = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(Clone)]
struct VaultCard {
    vault: Vault,
    blurb: SharedString,
    words: SharedString,
    install: Option<Shared>,
}

pub struct OnboardingView {
    host: Rc<dyn OnboardingHost>,
    state: OnboardingState,
    space_input: Entity<TextInput>,
    focus_handle: FocusHandle,
    frame: Option<Instant>,
    worn: Option<bool>,
    model_menu: bool,
    _appearance: Subscription,
}

impl OnboardingView {
    pub fn new(
        host: Rc<dyn OnboardingHost>,
        config: OnboardingConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut state = OnboardingState::new(config, os_dark(window));
        state.await_results = host.await_results();
        let space_input = cx.new(|cx| {
            TextInput::new(DEFAULT_SPACE, cx).with_text(SharedString::from(state.space.clone()))
        });
        cx.observe(&space_input, |view, input, cx| {
            view.state.space = input.read(cx).text().to_string();
            cx.notify();
        })
        .detach();
        let appearance = cx.observe_window_appearance(window, |view, window, cx| {
            view.state.os_dark = os_dark(window);
            cx.notify();
        });
        Self {
            host,
            state,
            space_input,
            focus_handle: cx.focus_handle(),
            frame: None,
            worn: None,
            model_menu: false,
            _appearance: appearance,
        }
    }

    pub fn state(&self) -> &OnboardingState {
        &self.state
    }

    pub fn update_state(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut OnboardingState),
    ) {
        update(&mut self.state);
        cx.notify();
    }

    pub fn act(&mut self, action: OnboardingAction, cx: &mut Context<Self>) {
        if let OnboardingAction::Connect(provider) = &action
            && (!self.state.setup(*provider).available()
                || matches!(self.state.link(*provider), Link::In | Link::SigningIn))
        {
            return;
        }
        self.state.act(&action);
        self.host.act(&action, &self.state, cx);
        cx.notify();
    }

    fn click(&self, action: OnboardingAction, cx: &mut Context<Self>) -> Listener {
        Box::new(cx.listener(move |view, _: &ClickEvent, _, cx| view.act(action.clone(), cx)))
    }

    fn continue_from(&mut self, cx: &mut Context<Self>) {
        if self.state.step == Step::Material {
            let name = self.state.space_name().to_string();
            self.act(OnboardingAction::NameSpace(name), cx);
        }
        let next = self.state.step.next();
        self.act(OnboardingAction::Step(next), cx);
    }

    fn tick(&mut self, window: &Window) {
        if !self.state.animating() {
            self.frame = None;
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.frame.replace(now) {
            self.state.advance(now - last);
        }
        window.request_animation_frame();
    }

    fn wear(&mut self, cx: &mut Context<Self>) {
        let dark = self.state.dark();
        if self.worn == Some(dark) {
            return;
        }
        self.worn = Some(dark);
        let placeholder = rgba(self.state.palette().ink3);
        self.space_input.update(cx, |input, cx| {
            input.wear(Colors::placeholder(placeholder));
            cx.notify();
        });
    }

    fn mono(&self) -> SharedString {
        self.state.config.mono.clone()
    }

    fn shared(&self, action: OnboardingAction, cx: &mut Context<Self>) -> Shared {
        Rc::new(cx.listener(move |view, _: &ClickEvent, _, cx| view.act(action.clone(), cx)))
    }

    fn segmented<T: Copy + PartialEq + 'static>(
        &self,
        p: &'static Palette,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        to: fn(T) -> OnboardingAction,
        cx: &mut Context<Self>,
    ) -> wp::controls::SegmentedControl {
        let values: Rc<[(Key, T)]> = (options.iter())
            .map(|&(value, label)| (Key::from(label), value))
            .collect();
        let picked = (values.iter())
            .find(|(_, value)| *value == current)
            .map(|(key, _)| key.clone());
        let keys = values.clone();
        skin::segmented(
            id,
            options.iter().map(|&(_, label)| (label, said(label))),
            picked,
            p.ink,
            px(999.),
            move |pill| pill.bg(rgba(p.seg_on)).shadow(vec![cast(p.lift, 1., 3.)]),
            move |label, item| {
                let at = keys.iter().position(|(key, _)| *key == item.key);
                skin::marked(
                    label
                        .px(px(12.))
                        .py(px(4.))
                        .rounded_full()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(if item.selected { p.ink } else { p.ink3 }))
                        .when(!item.selected, |seg| {
                            seg.hover(|seg| seg.text_color(rgba(p.ink2)))
                        }),
                    format!("{id}-{}", at.unwrap_or_default()),
                    item.label.clone(),
                )
            },
        )
        .p(px(3.))
        .gap(px(2.))
        .rounded_full()
        .bg(rgba(p.seg))
        .on_change(cx.listener(move |view, key: &Key, _, cx| {
            let chosen = values.iter().find(|(each, _)| each == key);
            if let Some(&(_, value)) = chosen {
                view.act(to(value), cx);
            }
        }))
    }

    fn toggle(
        &self,
        p: &'static Palette,
        id: impl Into<ElementId>,
        on: bool,
        to: fn(bool) -> OnboardingAction,
        cx: &mut Context<Self>,
    ) -> wp::controls::Switch {
        let id = id.into();
        let name = SharedString::from(id.to_string());
        skin::switch(id, on, p.ink, move |on, progress| {
            skin::marked(switch(p, on, progress), name.clone(), name.clone())
        })
        .on_change(cx.listener(move |view, on: &bool, _, cx| {
            cx.stop_propagation();
            view.act(to(*on), cx);
        }))
    }

    fn rail(&mut self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let step = self.state.step;
        let body = match step {
            Step::Browser => self.browser_controls(p, cx),
            Step::Material => self.material_controls(p, cx),
            Step::Agents => self.agent_controls(p, cx),
            Step::Passwords => self.password_controls(p, cx),
            Step::Cli => self.cli_controls(p, cx),
            Step::Welcome | Step::Woven => div(),
        };
        div()
            .flex_none()
            .w(px(RAIL_WIDTH))
            .h_full()
            .pt(px(40.))
            .pb(px(40.))
            .pl(px(56.))
            .pr(px(52.))
            .flex()
            .flex_col()
            .bg(rgba(p.canvas))
            .border_r_1()
            .border_color(rgba(p.hair))
            .child(rail_top(p, step, self.mono(), false).mb(px(36.)))
            .child(
                div()
                    .child(display(TITLE, 36.).child(said(step.title())))
                    .child(lede(p, LEDE).mt(px(10.)).child(said(step.lede()))),
            )
            .child(body)
            .child(div().flex_1().min_h(px(24.)))
            .child(self.footer(p, cx))
    }

    fn footer(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let step = self.state.step;
        let next = step.next();
        let back_words = said("Back");
        let back = button(
            p,
            "woven-onboarding-back",
            back_words.clone(),
            Kind::Ghost,
            move |face| {
                face.child(arrow("icons/arrow-left.svg", 13., p.ink2))
                    .child(back_words.clone())
            },
        )
        .on_press(self.click(OnboardingAction::Step(step.back()), cx));
        let go_words = said("Continue");
        let go_on = button(
            p,
            "woven-onboarding-continue",
            go_words.clone(),
            Kind::Primary,
            move |face| {
                face.child(go_words.clone()).child(arrow(
                    "icons/arrow-right.svg",
                    14.,
                    p.button_ink,
                ))
            },
        )
        .on_press(cx.listener(|view, _: &ClickEvent, _, cx| view.continue_from(cx)));
        let mut skip = |action| {
            let words = said("Skip");
            button(
                p,
                "woven-onboarding-skip",
                words.clone(),
                Kind::Plain,
                move |face| face.child(words.clone()),
            )
            .on_press(self.click(action, cx))
        };
        let end = match step {
            Step::Browser => {
                let browser = self.state.browser;
                let skip = skip(OnboardingAction::SkipImport);
                match self.state.import {
                    ImportPhase::Idle if !self.state.here(browser) => {
                        let words = said(format!("{} isn't here", browser.name()));
                        div().child(skip).child(
                            button(
                                p,
                                "woven-onboarding-import",
                                words.clone(),
                                Kind::Plain,
                                move |face| face.text_color(rgba(p.ink3)).child(words.clone()),
                            )
                            .disabled(true),
                        )
                    }
                    ImportPhase::Idle => {
                        let words = said(format!("Import from {}", browser.name()));
                        div().child(skip).child(
                            button(
                                p,
                                "woven-onboarding-import",
                                words.clone(),
                                Kind::Primary,
                                move |face| {
                                    face.child(words.clone()).child(arrow(
                                        "icons/arrow-right.svg",
                                        14.,
                                        p.button_ink,
                                    ))
                                },
                            )
                            .on_press(self.click(OnboardingAction::Import(browser), cx)),
                        )
                    }
                    ImportPhase::Importing { progress } => {
                        let words =
                            said(format!("Importing… {}%", (progress * 100.).round() as u32));
                        div().child(skip).child(
                            button(
                                p,
                                "woven-onboarding-import",
                                words.clone(),
                                Kind::Plain,
                                move |face| face.child(words.clone()),
                            )
                            .disabled(true),
                        )
                    }
                    ImportPhase::Done => div().child(skip).child(go_on),
                }
            }
            Step::Passwords | Step::Cli => {
                div().child(skip(OnboardingAction::Step(next))).child(go_on)
            }
            _ => div().child(go_on),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(back)
            .child(end.flex().gap(px(8.)))
    }

    fn browser_controls(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let browsers: Rc<[Browser]> = state.offered().into();
        let cues: Rc<[(Browser, SharedString, bool)]> = (browsers.iter())
            .map(|&browser| {
                let found = state.profiles(browser).is_some();
                (browser, said(state.browser_cue(browser)), found)
            })
            .collect();
        let cards = browsers.iter().fold(
            wp::controls::RadioGroup::new("woven-onboarding-browser").unstyled(),
            |group, browser| group.item(browser.name(), said(browser.name())),
        );
        let cards = cards
            .horizontal(true)
            .value(Some(Key::from(state.browser.name())))
            .style_root(|el, _, _, _| el.mt(px(26.)).flex().gap(px(10.)))
            .style_part(RadioGroupPart::Item, move |el, _, _, _| {
                skin::ring(el.flex_1().min_w_0().rounded(px(16.)), p.ink)
            })
            .render_item(move |snap, _, _| {
                let Some(item) = &snap.item else {
                    return div().into_any_element();
                };
                let Some(at) = cues.iter().position(|each| item.key == each.0.name()) else {
                    return div().into_any_element();
                };
                let (browser, cue, found) = cues[at].clone();
                skin::marked(
                    card_btn(p, item.checked)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(badge(
                                    browser.badge(),
                                    30.,
                                    8.,
                                    Mark::Text(browser.letter(), 13.),
                                ))
                                .when(item.checked, |top| top.child(check(p))),
                        )
                        .child(
                            div()
                                .mt(px(4.))
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(item.label.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgba(if found { p.ink3 } else { p.ink4 }))
                                .child(cue),
                        ),
                    format!("woven-onboarding-browser-{at}"),
                    item.label.clone(),
                )
                .into_any_element()
            })
            .on_change(cx.listener(move |view, key: &Option<Key>, _, cx| {
                let chosen = (browsers.iter()).find(|each| key.as_deref() == Some(each.name()));
                if let Some(&browser) = chosen {
                    view.act(OnboardingAction::ChooseBrowser(browser), cx);
                }
            }));
        let favorites = state.favorites.iter().enumerate().map(|(at, favorite)| {
            let (letter, color) = mark_of(&favorite.name);
            let kept = favorite.kept;
            let name = said(favorite.name.clone());
            let skip = (!kept).then(|| said("Skip"));
            wp::controls::Checkbox::new(("woven-onboarding-favorite", at))
                .unstyled()
                .checked(if kept { Toggled::True } else { Toggled::False })
                .style_root(move |el, _, _, _| skin::ring(el.rounded(px(11.)), p.ink))
                .render(move |_, _, _| {
                    skin::marked(
                        row(p, kept)
                            .child(badge(color, 20., 4., Mark::Text(letter.clone(), 10.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(kept, |name| name.font_weight(FontWeight::MEDIUM))
                                    .when(!kept, |name| name.text_color(rgba(p.ink2)))
                                    .child(name.clone()),
                            )
                            .child(match &skip {
                                None => check(p).into_any_element(),
                                Some(skip) => quiet(p).child(skip.clone()).into_any_element(),
                            }),
                        format!("woven-onboarding-favorite-{at}"),
                        name.clone(),
                    )
                })
                .on_change(cx.listener(move |view, next: &Toggled, _, cx| {
                    let kept = *next == Toggled::True;
                    view.act(OnboardingAction::KeepFavorite(at, kept), cx);
                }))
        });
        let browser = state.browser;
        let favorites: Vec<_> = favorites.collect();
        let summary = match (state.import, favorites.is_empty()) {
            (ImportPhase::Done, false) => div()
                .child(kicker(p, "FAVORITES TO CARRY OVER").mb(px(8.)))
                .child(group(p).children(favorites)),
            (ImportPhase::Done, true) => div().child(kicker(p, "FAVORITES")).child(
                sub_text(
                    p,
                    format!("{} had no Favorites to carry over.", browser.name()),
                )
                .mt(px(6.)),
            ),
            _ => match state.kinds(browser) {
                Some(kinds) if !kinds.is_empty() => {
                    let rows = kinds.iter().map(|kind| {
                        row(p, false)
                            .min_h(px(34.))
                            .child(arrow("icons/check.svg", 13., p.ink3))
                            .child(div().flex_1().min_w_0().child(said(kind.clone())))
                    });
                    div()
                        .child(
                            div()
                                .mb(px(8.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(p.ink3))
                                .child(said(format!(
                                    "WHAT COMES OVER FROM {}",
                                    browser.name().to_uppercase()
                                ))),
                        )
                        .child(group(p).children(rows))
                }
                _ => div().child(kicker(p, "NOTHING TO IMPORT HERE")).child(
                    sub_text(
                        p,
                        format!(
                            "{} isn't on this machine. Pick a browser found here, or skip.",
                            browser.name()
                        ),
                    )
                    .mt(px(6.)),
                ),
            },
        };
        div().child(cards).child(summary.mt(px(22.)))
    }

    fn material_controls(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let line = |title: &'static str, control: wp::controls::SegmentedControl| {
            row(p, false)
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::MEDIUM)
                        .child(said(title)),
                )
                .child(control)
        };
        div()
            .child(
                group(p)
                    .mt(px(24.))
                    .child(line(
                        "Appearance",
                        self.segmented(
                            p,
                            "woven-onboarding-appearance",
                            &Appearance::ALL.map(|it| (it, it.label())),
                            state.appearance,
                            OnboardingAction::Appearance,
                            cx,
                        ),
                    ))
                    .child(line(
                        "Surface",
                        self.segmented(
                            p,
                            "woven-onboarding-surface",
                            &SURFACES.map(|it| (it, surface_label(it))),
                            state.surface,
                            OnboardingAction::Surface,
                            cx,
                        ),
                    ))
                    .child(line(
                        "Sidebar",
                        self.segmented(
                            p,
                            "woven-onboarding-sidebar",
                            &SidebarMode::ALL.map(|it| (it, it.label())),
                            state.sidebar,
                            OnboardingAction::Sidebar,
                            cx,
                        ),
                    ))
                    .child(line(
                        "Address pill",
                        self.segmented(
                            p,
                            "woven-onboarding-address",
                            &AddressPill::ALL.map(|it| (it, it.label())),
                            state.address,
                            OnboardingAction::AddressPill,
                            cx,
                        ),
                    )),
            )
            .child(
                div()
                    .mt(px(22.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(kicker(p, "FIRST SPACE"))
                    .child(
                        field(p)
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.space_input.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgba(p.ink3))
                            .child(said(
                                "You can add as many Spaces as you like later from the sidebar.",
                            )),
                    ),
            )
    }

    fn agent_controls(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let shown = state.shown_providers();
        let rows = shown.iter().map(|&provider| {
            let at = provider as usize;
            let link = state.link(provider);
            let connected = link == Link::In;
            let action = match link {
                Link::In | Link::SigningIn => OnboardingAction::CancelSignIn(provider),
                Link::Out | Link::Failed(_) => OnboardingAction::Connect(provider),
            };
            let failed = matches!(link, Link::Failed(_));
            let (color, mark) = provider.badge();
            let label = said(provider.label());
            let sub = said(match &link {
                Link::In => provider.connected(),
                Link::SigningIn => "Signing in… finish in the window that opened".into(),
                Link::Out => "Sign in with your own account".into(),
                Link::Failed(why) => why.clone(),
            });
            let sign_in = match link {
                Link::In => None,
                Link::SigningIn => Some(said("Cancel")),
                Link::Failed(_) if state.setup(provider) == ProviderSetup::SignIn => {
                    Some(said("Try again"))
                }
                Link::Out | Link::Failed(_) => Some(said(state.setup(provider).label())),
            };
            let named = match &sign_in {
                Some(words) => SharedString::from(format!("{label}, {words}")),
                None => label.clone(),
            };
            skin::button(
                ("woven-onboarding-provider", at),
                p.ink,
                px(11.),
                move |_| {
                    let sub = match failed {
                        true => sub_text(p, sub.clone()).text_color(rgba(p.amber)),
                        false => sub_text(p, sub.clone()),
                    };
                    row(p, connected)
                        .min_h(px(52.))
                        .child(badge(color, 30., 8., mark.sized(16.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
                                .child(sub),
                        )
                        .child(match &sign_in {
                            None => check(p).into_any_element(),
                            Some(words) => {
                                let name = format!("woven-onboarding-sign-in-{at}");
                                skin::marked(
                                    face(p, Kind::Small, Kind::Small.shape())
                                        .flex_none()
                                        .child(words.clone()),
                                    name.clone(),
                                    name,
                                )
                                .into_any_element()
                            }
                        })
                },
            )
            .aria_label(named)
            .disabled(connected)
            .on_press(self.click(action, cx))
        });
        let rows: Vec<_> = rows.collect();
        let addable = state.addable_providers();
        let adding = state.adding && !addable.is_empty();
        let more = said("Add a provider…");
        let more_named = more.clone();
        let add = (!addable.is_empty()).then(|| {
            skin::button("woven-onboarding-add-provider", p.ink, px(11.), move |_| {
                row(p, false)
                    .min_h(px(42.))
                    .text_color(rgba(p.ink2))
                    .child(
                        div()
                            .flex_none()
                            .size(px(30.))
                            .rounded(px(8.))
                            .bg(rgba(p.seg))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(16.))
                            .child("+"),
                    )
                    .child(skin::marked(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .child(more.clone()),
                        "woven-onboarding-add-provider",
                        "woven-onboarding-add-provider",
                    ))
                    .child(match adding {
                        true => arrow("icons/chevron-down.svg", 11., p.ink3).into_any_element(),
                        false => quiet(p).child("›").into_any_element(),
                    })
            })
            .aria_label(more_named)
            .on_press(self.click(OnboardingAction::AddProvider, cx))
        });
        let options = (adding.then_some(addable).into_iter().flatten()).map(|provider| {
            let at = provider as usize;
            let (color, mark) = provider.badge();
            let label = said(provider.label());
            let setup = state.setup(provider);
            let name = format!("woven-onboarding-add-provider-{at}");
            let words = setup.label();
            let named = format!("{label}, {words}");
            skin::button(
                ("woven-onboarding-add-provider-pick", at),
                p.ink,
                px(11.),
                move |_| {
                    row(p, false)
                        .min_h(px(42.))
                        .child(badge(color, 30., 8., mark.sized(16.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label.clone())
                                .when(!setup.available(), |line| {
                                    line.child(skin::marked(
                                        sub_text(p, words),
                                        name.clone(),
                                        words.to_string(),
                                    ))
                                }),
                        )
                        .when(setup.available(), |line| {
                            line.child(skin::marked(
                                face(p, Kind::Small, Kind::Small.shape())
                                    .flex_none()
                                    .child(said(words)),
                                name.clone(),
                                words.to_string(),
                            ))
                        })
                },
            )
            .aria_label(named)
            .disabled(!setup.available())
            .on_press(self.click(OnboardingAction::Connect(provider), cx))
        });
        let options: Vec<_> = options.collect();
        let models = state.models();
        let picker = match state.model {
            Some(model) => {
                let (color, mark) = model.provider.badge();
                let label = said(model.label);
                let effort = said(state.effort.label());
                let (model_named, effort_named) =
                    (format!("Model, {label}"), format!("Effort, {effort}"));
                field(p)
                    .px(px(12.))
                    .justify_between()
                    .child(
                        skin::button("woven-onboarding-model", p.ink, px(8.), move |_| {
                            skin::marked(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(badge(color, 20., 5., mark.sized(12.)))
                                    .child(label.clone()),
                                "woven-onboarding-model",
                                "woven-onboarding-model",
                            )
                        })
                        .flex_1()
                        .aria_label(model_named)
                        .on_press(cx.listener(
                            |view, _: &ClickEvent, _, cx| {
                                view.model_menu = !view.model_menu;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        skin::button("woven-onboarding-effort", p.ink, px(6.), move |_| {
                            skin::marked(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .text_size(px(12.))
                                    .text_color(rgba(p.ink3))
                                    .child(effort.clone())
                                    .child(arrow("icons/chevron-down.svg", 11., p.ink3)),
                                "woven-onboarding-effort",
                                "woven-onboarding-effort",
                            )
                        })
                        .aria_label(effort_named)
                        .on_press(self.click(OnboardingAction::Effort(state.effort.next()), cx)),
                    )
            }
            None => field(p)
                .px(px(12.))
                .text_color(rgba(p.ink3))
                .child(said("Connect a provider to choose a default model")),
        };
        let menu = (self.model_menu && !models.is_empty()).then(|| {
            let picks: Rc<[(Model, Option<SharedString>)]> = (models.iter())
                .map(|&model| {
                    let cue = (state.model != Some(model)).then(|| said(model.cue));
                    (model, cue)
                })
                .collect();
            let menu = models.iter().fold(
                wp::controls::RadioGroup::new("woven-onboarding-model-pick").unstyled(),
                |menu, model| menu.item(model.id, said(model.label)),
            );
            let chosen = picks.clone();
            let view = cx.entity().downgrade();
            menu.value(state.model.map(|model| Key::from(model.id)))
                .style_root(move |el, _, _, _| grouped(el, p))
                .style_part(RadioGroupPart::Item, move |el, _, _, _| {
                    skin::ring(el.rounded(px(11.)), p.ink)
                })
                .render_item(move |snap, _, _| {
                    let Some(item) = &snap.item else {
                        return div().into_any_element();
                    };
                    let Some(at) = picks.iter().position(|each| item.key == each.0.id) else {
                        return div().into_any_element();
                    };
                    let (model, cue) = picks[at].clone();
                    let (color, mark) = model.provider.badge();
                    let view = view.clone();
                    row(p, item.checked)
                        .id(("woven-onboarding-model-row", at))
                        .min_h(px(34.))
                        .on_click(move |_, _, cx| {
                            view.update(cx, |view, cx| {
                                view.model_menu = false;
                                cx.notify();
                            })
                            .ok();
                        })
                        .child(badge(color, 16., 4., mark.sized(10.)))
                        .child(div().flex_1().child(item.label.clone()))
                        .child(match cue {
                            None => check(p).into_any_element(),
                            Some(cue) => quiet(p).child(cue).into_any_element(),
                        })
                        .into_any_element()
                })
                .on_change(cx.listener(move |view, key: &Option<Key>, _, cx| {
                    let found = chosen.iter().find(|each| key.as_deref() == Some(each.0.id));
                    if let Some(&(model, _)) = found {
                        view.act(OnboardingAction::DefaultModel(model), cx);
                    }
                }))
        });
        div()
            .child(
                group(p)
                    .mt(px(22.))
                    .children(rows)
                    .children(add)
                    .children(options),
            )
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(kicker(p, "DEFAULT MODEL ACROSS ALL PROVIDERS"))
                    .child(picker)
                    .children(menu),
            )
    }

    fn password_controls(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let os = state.os();
        let vaults = os.vaults();
        let cards: Rc<[VaultCard]> = (vaults.iter())
            .map(|&vault| {
                let opened = state.opened_vaults.contains(&vault);
                let install =
                    (!opened).then(|| self.shared(OnboardingAction::InstallVault(vault), cx));
                let end = match opened {
                    true => said("Opened"),
                    false => said(vault.verb()),
                };
                VaultCard {
                    vault,
                    blurb: said(vault.blurb(os)),
                    words: end,
                    install,
                }
            })
            .collect();
        let picks = vaults.iter().fold(
            wp::controls::RadioGroup::new("woven-onboarding-vault").unstyled(),
            |group, vault| group.item(vault.short(), said(vault.short())),
        );
        let picks = picks
            .value(Some(Key::from(state.vault.short())))
            .style_root(|el, _, _, _| el.mt(px(24.)).flex().flex_col().gap(px(10.)))
            .style_part(RadioGroupPart::Item, move |el, _, _, _| {
                skin::ring(el.rounded(px(16.)), p.ink)
            })
            .render_item(move |snap, _, _| {
                let Some(item) = &snap.item else {
                    return div().into_any_element();
                };
                let Some(at) = cards.iter().position(|each| item.key == each.vault.short()) else {
                    return div().into_any_element();
                };
                let VaultCard {
                    vault,
                    blurb,
                    words,
                    install,
                } = cards[at].clone();
                let (color, mark) = vault.badge();
                let end = match install {
                    None => div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(check(p))
                        .child(words)
                        .into_any_element(),
                    Some(install) => button(
                        p,
                        ("woven-onboarding-vault-install", at),
                        words.clone(),
                        Kind::Small,
                        move |face| face.child(words.clone()),
                    )
                    .on_press(move |click, window, cx| install(click, window, cx))
                    .into_any_element(),
                };
                skin::marked(
                    card_btn(p, item.checked)
                        .flex_row()
                        .items_center()
                        .gap(px(13.))
                        .px(px(15.))
                        .py(px(13.))
                        .child(badge(color, 36., 10., Mark::Icon(mark, 16.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(item.label.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgba(p.ink3))
                                        .child(blurb),
                                ),
                        )
                        .child(end),
                    format!("woven-onboarding-vault-{at}"),
                    item.label.clone(),
                )
                .into_any_element()
            })
            .on_change(cx.listener(move |view, key: &Option<Key>, _, cx| {
                let chosen = (vaults.iter()).find(|each| key.as_deref() == Some(each.short()));
                if let Some(&vault) = chosen {
                    view.act(OnboardingAction::Vault(vault), cx);
                }
            }));
        div().child(picks).child(
            div()
                .mt(px(18.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.5))
                .text_color(rgba(p.ink2))
                .child(arrow("icons/shield.svg", 14., p.ink2))
                .child(said("Agents get sessions, never passwords.")),
        )
    }

    fn cli_controls(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let mono = self.mono();
        let code = |words: String| {
            div()
                .font_family(mono.clone())
                .text_size(px(11.5))
                .child(said(words))
        };
        let head = |icon: &'static str, title: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(9.))
                .child(
                    div()
                        .flex_none()
                        .size(px(30.))
                        .rounded(px(8.))
                        .bg(rgba(p.seg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(arrow(icon, 14., p.ink)),
                )
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(said(title)),
                )
        };
        let install = match state.cli {
            CliInstallState::Ready => {
                let words = said("Install");
                button(
                    p,
                    "woven-onboarding-install",
                    words.clone(),
                    Kind::Small,
                    move |face| face.child(words.clone()),
                )
                .on_press(self.click(state.install_action(), cx))
                .into_any_element()
            }
            CliInstallState::Installing { .. } => cue(p, "Installing…").into_any_element(),
            CliInstallState::Installed => div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(check(p))
                .child(said("Installed"))
                .into_any_element(),
        };
        let cli = card_btn(p, state.cli == CliInstallState::Installed)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(head("icons/terminal.svg", "woven CLI"))
                    .child(install),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_baseline()
                    .gap_x(px(4.))
                    .text_size(px(12.5))
                    .text_color(rgba(p.ink2))
                    .child(said("Command"))
                    .child(code(state.command_path().to_owned())),
            )
            .when_some(state.cli_hint, |card, hint| card.child(sub_text(p, hint)));
        let mcp = card_btn(p, false)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(head("icons/network.svg", "Local MCP Server"))
                    .child(self.toggle(
                        p,
                        "woven-onboarding-mcp",
                        state.mcp,
                        OnboardingAction::Mcp,
                        cx,
                    )),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgba(p.ink2))
                    .child(said(
                        "Allow the CLI and connected apps to use browser tools. Review access in Settings → Developers.",
                    )),
            )
            .child(div().mt(px(4.)).flex().child({
                let words = said(match state.mcp_config {
                    McpConfig::Ready if state.copied => "Copied",
                    McpConfig::Ready => "Copy MCP config",
                    McpConfig::Preparing => "Preparing…",
                    McpConfig::Prepare => "Prepare MCP config",
                    McpConfig::Failed => "Retry setup",
                });
                let live = state.mcp && state.mcp_config != McpConfig::Preparing;
                button(
                    p,
                    "woven-onboarding-copy-mcp",
                    words.clone(),
                    Kind::Small,
                    move |face| {
                        face.child(arrow("icons/copy.svg", 12., p.ink))
                            .child(words.clone())
                            .when(!live, |copy| copy.opacity(0.5))
                    },
                )
                .disabled(!live)
                .on_press(self.click(OnboardingAction::CopyMcpConfig, cx))
            }))
            .when(state.mcp && state.mcp_config == McpConfig::Ready, |card| {
                card.child(sub_text(p, "This config grants access. Paste it only into an app you trust."))
            });
        div()
            .child(
                div()
                    .mt(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(cli)
                    .child(mcp),
            )
            .child(
                group(p).mt(px(16.)).child(
                    row(p, false)
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(said("External access default")),
                        )
                        .child(self.segmented(
                            p,
                            "woven-onboarding-mcp-mode",
                            &McpMode::ALL.map(|it| (it, it.label())),
                            state.mcp_mode,
                            OnboardingAction::McpMode,
                            cx,
                        )),
                ),
            )
    }

    fn welcome(&self, p: &'static Palette, room: gpui::Size<f32>, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let stage_room = size(room.width - WELCOME_RAIL, room.height);
        let label = said("Get started");
        let start = shaped(
            p,
            "woven-onboarding-start",
            label.clone(),
            Kind::Primary,
            Shape {
                height: FIELD,
                pad: 22.,
                ..Kind::Primary.shape()
            },
            move |face| {
                face.child(label.clone())
                    .child(arrow("icons/arrow-right.svg", 14., p.button_ink))
            },
        )
        .flex_1()
        .on_press(self.click(OnboardingAction::Step(Step::Browser), cx));
        let rail = div()
            .relative()
            .flex_none()
            .w(px(WELCOME_RAIL))
            .h_full()
            .pt(px(48.))
            .pr(px(64.))
            .pb(px(44.))
            .pl(px(68.))
            .flex()
            .flex_col()
            .child(rail_top(p, Step::Welcome, self.mono(), true).mb(px(58.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(58.))
                            .rounded(px(14.))
                            .bg(rgba(0xF5F6F8FF))
                            .border_1()
                            .border_color(rgba(0x1616181A))
                            .shadow(vec![cast(0x00000047, 10., 28.)])
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(knot(0x161618FF, 37.)),
                    )
                    .child(
                        display(HERO, 55.)
                            .mt(px(6.))
                            .child(said(Step::Welcome.title())),
                    )
                    .child(
                        lede(p, 16.)
                            .max_w(px(440.))
                            .child(said(Step::Welcome.lede())),
                    ),
            )
            .child(
                div()
                    .mt(px(36.))
                    .max_w(px(448.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().flex().child(start))
                    .child(sub_text(
                        p,
                        "Start locally. You can set up sync later in Settings → Devices.",
                    )),
            )
            .child(div().flex_1().min_h(px(24.)))
            .child(
                div()
                    .border_t_1()
                    .border_color(rgba(p.hair))
                    .pt(px(18.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(rgba(p.ink3))
                    .child(
                        div()
                            .text_size(px(12.))
                            .child(said("Open source (GPL-3.0)")),
                    )
                    .child(
                        div()
                            .font_family(self.mono())
                            .text_size(px(11.5))
                            .child(said(format!("woven {}", state.config.version))),
                    ),
            );
        let look = Look::of(state);
        let window = living(
            state,
            look,
            size(940., fit(680., stage_room.height, 80.)),
            HOME,
            Page {
                kicker: HOME.to_uppercase(),
                title: "The browser disappears when you read.",
            },
        );
        div()
            .size_full()
            .relative()
            .flex()
            .overflow_hidden()
            .child(
                stage(p)
                    .ml(px(WELCOME_RAIL))
                    .pl(px(56.))
                    .child(div().size_full().flex().items_center().child(window)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(-140.))
                    .bottom(px(-180.))
                    .child(knot(faint(p.ink), 560.)),
            )
            .child(div().absolute().top_0().left_0().h_full().child(rail))
    }

    fn finale(&self, p: &'static Palette, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let space = state.space_name().to_string();
        let mono = self.mono();
        let made = state.made_default;
        let default_words = said(match made {
            true => "woven is your default",
            false => "Make woven default",
        });
        let default_shape = Shape {
            height: CTA,
            pad: 22.,
            text: 14.,
        };
        let make_default = shaped(
            p,
            "woven-onboarding-default",
            default_words.clone(),
            Kind::Plain,
            default_shape,
            move |face| {
                face.when(made, |face| face.text_color(rgba(p.ink2)))
                    .child(default_words.clone())
            },
        )
        .disabled(made)
        .on_press(self.click(OnboardingAction::MakeDefault, cx));
        let enter_words = said("Open Woven");
        let enter_shape = Shape {
            height: CTA,
            pad: 28.,
            text: 14.5,
        };
        let enter = shaped(
            p,
            "woven-onboarding-enter",
            enter_words.clone(),
            Kind::Primary,
            enter_shape,
            move |face| {
                face.child(enter_words.clone()).child(arrow(
                    "icons/arrow-right.svg",
                    14.,
                    p.button_ink,
                ))
            },
        )
        .on_press(self.click(OnboardingAction::Finish { space }, cx));
        let gestures = state.os().gestures().map(|gesture| {
            card_btn(p, false)
                .flex_1()
                .min_w_0()
                .px(px(20.))
                .py(px(22.))
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(display(GESTURE_TITLE, 22.).child(said(gesture.title)))
                        .child(kbd(p, mono.clone(), gesture.keys)),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(rgba(p.ink2))
                        .child(said(gesture.body)),
                )
        });
        let telemetry = group(p).px(px(14.)).py(px(10.)).child(
            div()
                .id("woven-onboarding-telemetry")
                .p(px(4.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said("Help improve woven")),
                        )
                        .child(sub_text(
                            p,
                            "Opt in to crash reports (EU Sentry) and a single anonymous daily ping so we know how many people use woven. Off by default.",
                        )),
                )
                .child(self.toggle(
                    p,
                    "woven-onboarding-telemetry-switch",
                    state.telemetry,
                    OnboardingAction::Telemetry,
                    cx,
                ))
                .on_click(self.click(OnboardingAction::Telemetry(!state.telemetry), cx)),
        );
        let strip = div()
            .border_t_1()
            .border_color(rgba(p.hair))
            .pt(px(20.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .text_size(px(13.))
            .text_color(rgba(p.ink3))
            .child(div().flex().items_center().gap(px(22.)).children(
                state.summary().into_iter().map(|(strong, rest)| {
                    div()
                        .flex()
                        .gap(px(4.))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .text_color(rgba(p.ink))
                                .font_weight(FontWeight::MEDIUM)
                                .child(said(strong)),
                        )
                        .child(said(rest))
                }),
            ))
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(px(11.5))
                    .child(said(HOME)),
            );
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgba(p.canvas))
            .child(
                div()
                    .absolute()
                    .right(px(-110.))
                    .top(px(-120.))
                    .child(knot(faint(p.ink), 520.)),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .pt(px(44.))
                    .px(px(72.))
                    .pb(px(48.))
                    .flex()
                    .flex_col()
                    .child(rail_top(p, Step::Woven, mono.clone(), true))
                    .child(
                        div().flex_1().flex().flex_col().justify_center().child(
                            div()
                                .w_full()
                                .max_w(px(980.))
                                .mx_auto()
                                .flex()
                                .flex_col()
                                .gap(px(34.))
                                .child(
                                    div()
                                        .flex()
                                        .items_end()
                                        .justify_between()
                                        .gap(px(40.))
                                        .child(
                                            div()
                                                .child(
                                                    display(FINALE_HERO, 59.)
                                                        .child(said(Step::Woven.title())),
                                                )
                                                .child(
                                                    lede(p, 17.)
                                                        .mt(px(10.))
                                                        .max_w(px(480.))
                                                        .child(said(Step::Woven.lede())),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .pb(px(6.))
                                                .flex()
                                                .gap(px(10.))
                                                .child(make_default)
                                                .child(enter),
                                        ),
                                )
                                .child(div().flex().gap(px(14.)).children(gestures))
                                .child(telemetry)
                                .child(strip),
                        ),
                    ),
            )
    }

    fn preview(&self, room: gpui::Size<f32>) -> AnyElement {
        let state = &self.state;
        let look = Look::of(state);
        let fitted = |width: f32, height: f32| {
            size(fit(width, room.width, 96.), fit(height, room.height, 80.))
        };
        match state.step {
            Step::Browser => import_preview(state, look, fitted(760., 560.)).into_any_element(),
            Step::Material => living(
                state,
                look,
                fitted(780., 580.),
                HOME,
                Page {
                    kicker: state.space_name().to_uppercase(),
                    title: "Built to stay fast and stay yours.",
                },
            )
            .into_any_element(),
            Step::Agents => field_preview(state, look, fitted(780., 570.)).into_any_element(),
            Step::Passwords => vault_preview(state, look, fitted(760., 550.)).into_any_element(),
            Step::Cli => {
                terminal_preview(state, self.mono(), fit(720., room.width, 96.)).into_any_element()
            }
            Step::Welcome | Step::Woven => div().into_any_element(),
        }
    }
}

fn fit(want: f32, room: f32, margin: f32) -> f32 {
    want.min(room - margin).max(want * 0.6)
}

fn alpha(color: u32, a: f32) -> u32 {
    (color & 0xFFFFFF00) | ((a.clamp(0., 1.) * 255.).round() as u32)
}

fn faint(color: u32) -> u32 {
    alpha(color, WATERMARK)
}

fn cast(color: u32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

fn ring(color: u32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    }
}

fn highlight(color: u32) -> BoxShadow {
    BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(1.)),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: true,
    }
}

fn glow(color: u32, blur: f32, spread: f32) -> Div {
    div().absolute().size(px(1.)).shadow(vec![BoxShadow {
        color: rgba(color).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }])
}

fn display(size: f32, line: f32) -> Div {
    div()
        .font_family(DISPLAY)
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(px(line))
}

fn lede(p: &Palette, size: f32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.58))
        .text_color(rgba(p.ink2))
}

fn kicker(p: &Palette, words: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(p.ink3))
        .child(said(words))
}

fn cue(p: &Palette, words: &'static str) -> Div {
    quiet(p).child(said(words))
}

fn quiet(p: &Palette) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(rgba(p.ink3))
        .whitespace_nowrap()
}

fn sub_text(p: &Palette, words: impl Into<SharedString>) -> Div {
    div()
        .mt(px(1.))
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(rgba(p.ink3))
        .child(said(words))
}

fn arrow(path: &'static str, side: f32, color: u32) -> Svg {
    svg()
        .path(path)
        .flex_none()
        .size(px(side))
        .text_color(rgba(color))
}

fn knot(color: u32, side: f32) -> Svg {
    let path = match side {
        side if side < 24. => "brand/knot-32.svg",
        _ => "brand/knot.svg",
    };
    svg()
        .path(path)
        .flex_none()
        .size(px(side))
        .text_color(rgba(color))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Primary,
    Plain,
    Ghost,
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    height: f32,
    pad: f32,
    text: f32,
}

impl Kind {
    fn shape(self) -> Shape {
        let (height, pad, text) = match self {
            Kind::Small => (30., 12., 12.),
            Kind::Ghost => (BUTTON, 10., 13.5),
            Kind::Primary | Kind::Plain => (BUTTON, 18., 13.5),
        };
        Shape { height, pad, text }
    }
}

fn face(p: &'static Palette, kind: Kind, shape: Shape) -> Div {
    let face = div()
        .flex_grow(1.)
        .h(px(shape.height))
        .px(px(shape.pad))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .rounded_full()
        .border_1()
        .text_size(px(shape.text))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap();
    match kind {
        Kind::Primary => face
            .bg(rgba(p.button))
            .border_color(rgba(p.button))
            .text_color(rgba(p.button_ink))
            .shadow(vec![cast(p.shade, 8., 22.)]),
        Kind::Plain | Kind::Small => face
            .bg(rgba(p.raised))
            .border_color(rgba(p.hair2))
            .text_color(rgba(p.ink))
            .hover(|face| face.bg(rgba(p.card_on))),
        Kind::Ghost => face
            .border_color(gpui::transparent_black())
            .text_color(rgba(p.ink2))
            .hover(|face| face.text_color(rgba(p.ink))),
    }
}

fn button(
    p: &'static Palette,
    id: impl Into<ElementId>,
    named: impl Into<SharedString>,
    kind: Kind,
    fill: impl Fn(Div) -> Div + 'static,
) -> wp::controls::Button {
    shaped(p, id, named, kind, kind.shape(), fill)
}

fn shaped(
    p: &'static Palette,
    id: impl Into<ElementId>,
    named: impl Into<SharedString>,
    kind: Kind,
    shape: Shape,
    fill: impl Fn(Div) -> Div + 'static,
) -> wp::controls::Button {
    let id = id.into();
    let name = SharedString::from(id.to_string());
    skin::button(id, p.ink, px(shape.height / 2.), move |_| {
        skin::marked(fill(face(p, kind, shape)), name.clone(), name.clone())
    })
    .aria_label(named)
}

fn group(p: &Palette) -> Div {
    grouped(div(), p)
}

fn grouped<E: Styled>(el: E, p: &Palette) -> E {
    el.p(px(6.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(px(16.))
        .bg(rgba(p.raised))
        .border_1()
        .border_color(rgba(p.hair))
        .shadow(vec![cast(alpha(p.ink, 0.03), 1., 2.)])
}

fn row(p: &Palette, on: bool) -> Div {
    div()
        .min_h(px(44.))
        .px(px(12.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(11.))
        .rounded(px(11.))
        .border_1()
        .text_size(px(13.5))
        .text_color(rgba(p.ink))
        .border_color(rgba(if on { p.hair2 } else { 0 }))
        .when(on, |row| row.bg(rgba(p.canvas)))
}

fn card_btn(p: &Palette, on: bool) -> Div {
    div()
        .px(px(16.))
        .py(px(15.))
        .flex()
        .flex_col()
        .gap(px(7.))
        .rounded(px(16.))
        .border_1()
        .text_color(rgba(p.ink))
        .map(|card| match on {
            true => card
                .bg(rgba(p.card_on))
                .border_color(rgba(p.ink))
                .shadow(vec![ring(p.ink, 1.), cast(p.lift, 10., 26.)]),
            false => card
                .bg(rgba(p.raised))
                .border_color(rgba(p.hair))
                .shadow(vec![cast(alpha(p.ink, 0.03), 1., 2.)]),
        })
}

fn field(p: &Palette) -> Div {
    div()
        .h(px(FIELD))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(12.))
        .bg(rgba(p.input))
        .border_1()
        .border_color(rgba(p.hair2))
        .text_size(px(14.))
        .text_color(rgba(p.ink))
}

fn switch(p: &Palette, on: bool, progress: f32) -> Div {
    let knob = 16.;
    let inset = (SWITCH_HEIGHT - knob) / 2.;
    let travel = SWITCH_WIDTH - knob - inset * 2.;
    div()
        .flex_none()
        .relative()
        .w(px(SWITCH_WIDTH))
        .h(px(SWITCH_HEIGHT))
        .rounded_full()
        .bg(rgba(if on { p.ink } else { alpha(p.ink, 0.16) }))
        .child(
            div()
                .absolute()
                .top(px(inset))
                .left(px(inset + travel * progress))
                .size(px(knob))
                .rounded_full()
                .bg(rgba(0xFFFFFFFF))
                .shadow(vec![cast(0x0000002E, 1., 3.)]),
        )
}

fn check(p: &Palette) -> Div {
    div()
        .flex_none()
        .size(px(CHECK))
        .rounded_full()
        .bg(rgba(p.ink))
        .flex()
        .items_center()
        .justify_center()
        .child(arrow("icons/check.svg", 13., p.button_ink))
}

fn kbd(p: &Palette, mono: SharedString, keys: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(rgba(p.seg))
        .border_1()
        .border_color(rgba(p.hair))
        .font_family(mono)
        .text_size(px(11.))
        .text_color(rgba(p.ink2))
        .whitespace_nowrap()
        .child(said(keys))
}

#[derive(Clone)]
enum Mark<'a> {
    Letter(&'a str, f32),
    Text(String, f32),
    Icon(&'static str, f32),
}

impl<'a> Mark<'a> {
    fn sized(&self, size: f32) -> Mark<'a> {
        match self.clone() {
            Mark::Letter(letter, _) => Mark::Letter(letter, size),
            Mark::Text(text, _) => Mark::Text(text, size),
            Mark::Icon(path, _) => Mark::Icon(path, size),
        }
    }
}

fn badge(color: u32, side: f32, radius: f32, mark: Mark) -> Div {
    let tile = div()
        .flex_none()
        .size(px(side))
        .rounded(px(radius))
        .bg(rgba(color))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgba(0xFFFFFFFF))
        .font_weight(FontWeight::BOLD);
    match mark {
        Mark::Letter(letter, size) => tile.text_size(px(size)).child(letter.to_string()),
        Mark::Text(letter, size) => tile.text_size(px(size)).child(letter),
        Mark::Icon(path, size) => tile.child(arrow(path, size, 0xFFFFFFFF)),
    }
}

fn brand(p: &Palette, big: bool) -> Div {
    let (mark, size) = match big {
        true => (22., 18.),
        false => (20., 16.),
    };
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .child(knot(p.ink, mark))
        .child(display(size, size + 4.).child(said("woven")))
}

fn progress(p: &Palette, step: Step, mono: SharedString) -> Div {
    let at = step.index();
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .children(Step::ALL.iter().map(|each| {
            let index = each.index();
            div()
                .w(px(if index == at { 28. } else { 16. }))
                .h(px(2.5))
                .rounded_full()
                .bg(rgba(match index {
                    index if index == at => p.ink,
                    index if index < at => p.done,
                    _ => p.track,
                }))
        }))
        .child(
            div()
                .ml(px(8.))
                .font_family(mono)
                .text_size(px(11.))
                .text_color(rgba(p.ink3))
                .child(said(step.count())),
        )
}

fn rail_top(p: &Palette, step: Step, mono: SharedString, big: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(brand(p, big))
        .child(progress(p, step, mono))
}

fn grid(color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let mask = |x: f32, y: f32| {
                let dx = (x - width / 2.) / (width * 0.4);
                let dy = (y - height / 2.) / (height * 0.4);
                let d = (dx * dx + dy * dy).sqrt();
                (1. - (d - 0.35) / 0.65).clamp(0., 1.)
            };
            let segment = 32.;
            let mut paint = |x: f32, y: f32, w: f32, h: f32, at: (f32, f32)| {
                let a = 0.032 * mask(at.0, at.1);
                if a * 255. >= 1. {
                    window.paint_quad(fill(
                        gpui::Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h))),
                        rgba(alpha(color, a)),
                    ));
                }
            };
            let mut x = 0.;
            while x < width {
                let mut y = 0.;
                while y < height {
                    paint(x, y, 1., segment, (x, y + segment / 2.));
                    y += segment;
                }
                x += GRID;
            }
            let mut y = 0.;
            while y < height {
                let mut x = 0.;
                while x < width {
                    paint(x, y, segment, 1., (x + segment / 2., y));
                    x += segment;
                }
                y += GRID;
            }
        },
    )
    .absolute()
    .size_full()
}

fn stage(p: &Palette) -> Div {
    let line = match p.dark() {
        true => 0xF3F0E8FF,
        false => 0x161618FF,
    };
    div()
        .flex_1()
        .h_full()
        .relative()
        .overflow_hidden()
        .bg(rgba(p.stage))
        .child(
            glow(p.glow, 320., 160.)
                .left(relative(0.62))
                .top(relative(0.24)),
        )
        .child(
            glow(p.dusk, 260., 120.)
                .left(relative(0.2))
                .top(relative(0.95)),
        )
        .child(grid(line))
}

fn framed(p: &Palette, content: impl IntoElement) -> Div {
    stage(p).child(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(content),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    dark: bool,
    surface: SurfaceStyle,
    sidebar: SidebarMode,
    smart: bool,
    os: HostOs,
}

impl Look {
    fn of(state: &OnboardingState) -> Look {
        Look {
            dark: state.dark(),
            surface: state.surface,
            sidebar: state.sidebar,
            smart: state.address == AddressPill::Smart,
            os: state.os(),
        }
    }

    fn expanded(self) -> Look {
        Look {
            sidebar: SidebarMode::Expanded,
            ..self
        }
    }

    fn rail(self) -> f32 {
        self.sidebar.width()
    }

    fn ink(self) -> u32 {
        match self.dark {
            true => 0xF3F4F6FF,
            false => 0x161618FF,
        }
    }

    fn soft(self, a: f32) -> u32 {
        match self.dark {
            true => alpha(0xFFFFFFFF, a),
            false => alpha(0x161618FF, a),
        }
    }

    fn page_ink(self, a: f32) -> u32 {
        match self.dark {
            true => alpha(0xF3F0E8FF, a),
            false => alpha(0x161618FF, a),
        }
    }

    fn page(self) -> u32 {
        match self.dark {
            true => 0x0F1115FF,
            false => 0xFFFFFFFF,
        }
    }

    fn glass(self) -> Background {
        match (self.surface, self.dark) {
            (SurfaceStyle::Glass, false) => linear_gradient(
                155.,
                linear_color_stop(rgba(0xFCFCFDE0), 0.),
                linear_color_stop(rgba(0xF4F5F8D1), 1.),
            ),
            (SurfaceStyle::Glass, true) => linear_gradient(
                155.,
                linear_color_stop(rgba(0x20232CDB), 0.),
                linear_color_stop(rgba(0x13151BD6), 1.),
            ),
            (SurfaceStyle::Solid, false) => rgba(0xF4F5F8FF).into(),
            (SurfaceStyle::Solid, true) => rgba(0x191B21FF).into(),
        }
    }

    fn glass_shadows(self, lift: f32) -> Vec<BoxShadow> {
        match self.dark {
            true => vec![
                highlight(0xFFFFFF29),
                ring(0xFFFFFF1F, 0.5),
                cast(0x0000008C, lift, lift * 2.4),
            ],
            false => vec![
                highlight(0xFFFFFFF2),
                ring(0x1616181C, 0.5),
                cast(0x16161821, lift, lift * 2.4),
            ],
        }
    }

    fn lens(self) -> u32 {
        match self.dark {
            true => 0xFFFFFF1F,
            false => 0xFFFFFFFF,
        }
    }

    fn lens_shadows(self) -> Vec<BoxShadow> {
        match self.dark {
            true => vec![highlight(0xFFFFFF26)],
            false => vec![cast(0x16161814, 1., 3.), ring(0x1616180F, 0.5)],
        }
    }
}

const BWIN_RADIUS: f32 = 20.;

fn bwin(look: Look, room: gpui::Size<f32>) -> Div {
    div()
        .relative()
        .flex_none()
        .w(px(room.width))
        .h(px(room.height))
        .rounded(px(BWIN_RADIUS))
        .overflow_hidden()
        .bg(rgba(look.page()))
        .text_color(rgba(look.ink()))
        .shadow(match look.dark {
            true => vec![ring(0xFFFFFF24, 0.5), cast(0x16161857, 38., 92.)],
            false => vec![
                ring(0x16161824, 0.5),
                cast(0x1616182E, 34., 84.),
                cast(0x16161817, 10., 26.),
            ],
        })
}

fn pane(look: Look) -> Div {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .left(px(look.rail()))
        .overflow_hidden()
}

fn whisper(look: Look, host: &'static str) -> Div {
    let pill = match look.smart {
        true => div()
            .h(px(22.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded_full()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .text_color(rgba(look.soft(if look.dark { 0.76 } else { 0.70 })))
            .bg(rgba(if look.dark { 0x1C1F26DB } else { 0xFCFCFDE0 }))
            .shadow(look.glass_shadows(6.))
            .child(said(host)),
        false => div()
            .mt(px(8.))
            .w(px(40.))
            .h(px(5.))
            .rounded_full()
            .bg(rgba(look.soft(0.22))),
    };
    div()
        .absolute()
        .top(px(12.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(pill)
}

struct Fav {
    name: String,
    shown: f32,
}

fn lights(look: Look) -> Div {
    let light = |color: u32, side: f32| div().size(px(side)).rounded_full().bg(rgba(color));
    let lit = [LIGHT_RED, LIGHT_YELLOW, LIGHT_GREEN];
    match (look.os, look.sidebar) {
        (HostOs::MacOs, SidebarMode::Compact) => {
            let at = [(8., 9.), (20., 9.), (14., 19.4)];
            let mut triad = div().relative().w(px(30.)).h(px(30.));
            for ((x, y), color) in at.into_iter().zip(lit) {
                triad = triad.child(light(color, 10.).absolute().left(px(x)).top(px(y)));
            }
            triad
        }
        (HostOs::MacOs, SidebarMode::Expanded) => div()
            .flex()
            .gap(px(8.))
            .children(lit.map(|color| light(color, 12.))),
        _ => div()
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .child(light(look.soft(0.30), 8.)),
    }
}

fn sheet(
    look: Look,
    spaces: Div,
    favorites: Vec<Fav>,
    tabs: Vec<(String, f32)>,
    empty: Option<SharedString>,
) -> Div {
    let rail = div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(look.rail()))
        .rounded_tl(px(BWIN_RADIUS))
        .rounded_bl(px(BWIN_RADIUS))
        .border_r(px(0.5))
        .border_color(rgba(look.soft(if look.dark { 0.14 } else { 0.12 })))
        .bg(look.glass())
        .flex()
        .flex_col();
    let toggle = || {
        div()
            .flex_none()
            .size(px(28.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .child(arrow(
                "icons/panel-left.svg",
                14.,
                look.soft(if look.dark { 0.50 } else { 0.46 }),
            ))
    };
    let icon = |path: &'static str| {
        div()
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .child(arrow(path, 14., look.soft(0.45)))
    };
    let utilities = [
        "icons/download.svg",
        "icons/clock.svg",
        "icons/grid-2x2.svg",
        "icons/settings.svg",
    ];
    let hair = |width: f32| {
        div()
            .flex_none()
            .w(px(width))
            .h(px(0.5))
            .bg(rgba(look.soft(0.10)))
    };
    let favicon = |on: bool| {
        div()
            .flex_none()
            .size(px(12.))
            .rounded(px(3.))
            .bg(rgba(match on {
                true => look.ink(),
                false => look.soft(if look.dark { 0.20 } else { 0.15 }),
            }))
    };
    match look.sidebar {
        SidebarMode::Compact => {
            let bare = |fav: Option<&Fav>| {
                let cell = div()
                    .flex_none()
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center();
                match fav {
                    Some(fav) => {
                        let (letter, color) = mark_of(&fav.name);
                        arrive(
                            cell.child(badge(color, 15., 4., Mark::Text(letter, 8.5))),
                            fav.shown,
                        )
                    }
                    None => cell,
                }
            };
            let grid = match favorites.len() {
                0 => div(),
                1 => div().flex().justify_center().child(bare(favorites.first())),
                _ => div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .child(bare(favorites.first()))
                            .child(bare(favorites.get(1))),
                    )
                    .when(favorites.len() > 2, |grid| {
                        grid.child(
                            div()
                                .flex()
                                .child(bare(favorites.get(2)))
                                .child(bare(favorites.get(3))),
                        )
                    }),
            };
            let tab = |(at, (_, shown)): (usize, (String, f32))| {
                let on = at == 0;
                arrive(
                    div()
                        .flex_none()
                        .w(px(34.))
                        .h(px(28.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |cell| {
                            cell.bg(rgba(look.lens())).shadow(look.lens_shadows())
                        })
                        .child(favicon(on)),
                    shown,
                )
            };
            rail.items_center()
                .pt(px(6.))
                .pb(px(10.))
                .gap(px(6.))
                .child(lights(look))
                .child(toggle())
                .child(grid)
                .child(hair(24.))
                .child(
                    div()
                        .flex_none()
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.))
                        .text_color(rgba(look.soft(0.45)))
                        .child("+"),
                )
                .children(tabs.into_iter().enumerate().map(tab))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(utilities.map(icon)),
                )
        }
        SidebarMode::Expanded => {
            let favorite = |fav: Option<&Fav>| {
                let well = div()
                    .flex_1()
                    .min_w_0()
                    .h(px(30.))
                    .px(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM);
                match fav {
                    Some(fav) => {
                        let (letter, color) = mark_of(&fav.name);
                        arrive(
                            well.child(badge(color, 15., 4., Mark::Text(letter, 8.5)))
                                .child(div().min_w_0().truncate().child(said(fav.name.clone()))),
                            fav.shown,
                        )
                    }
                    None => well,
                }
            };
            let pair = |first: Option<&Fav>, second: Option<&Fav>| {
                div()
                    .flex()
                    .gap(px(4.))
                    .child(favorite(first))
                    .child(favorite(second))
            };
            let tab = |(at, (title, shown)): (usize, (String, f32))| {
                let on = at == 0;
                arrive(
                    div()
                        .h(px(30.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(8.))
                        .text_size(px(11.5))
                        .text_color(rgba(if on { look.ink() } else { look.soft(0.68) }))
                        .when(on, |cell| {
                            cell.font_weight(FontWeight::MEDIUM)
                                .bg(rgba(look.lens()))
                                .shadow(look.lens_shadows())
                        })
                        .child(favicon(on))
                        .child(div().min_w_0().truncate().child(said(title))),
                    shown,
                )
            };
            rail.pt(px(6.))
                .px(px(7.))
                .pb(px(8.))
                .gap(px(4.))
                .child(
                    div()
                        .h(px(30.))
                        .pl(px(2.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(lights(look))
                        .child(toggle()),
                )
                .child(spaces)
                .when(!favorites.is_empty(), |rail| {
                    rail.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(pair(favorites.first(), favorites.get(1)))
                            .when(favorites.len() > 2, |grid| {
                                grid.child(pair(favorites.get(2), favorites.get(3)))
                            }),
                    )
                })
                .child(div().my(px(4.)).mx(px(4.)).child(hair(232.)))
                .child(
                    div()
                        .h(px(30.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(11.5))
                        .text_color(rgba(look.soft(0.42)))
                        .child(said("+ New Tab"))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(9.5))
                                .child(said(look.os.chord("T"))),
                        ),
                )
                .children(empty.map(|words| {
                    div()
                        .mt(px(6.))
                        .px(px(8.))
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .text_color(rgba(look.soft(0.46)))
                        .child(said(words))
                }))
                .children(tabs.into_iter().enumerate().map(tab))
                .child(div().flex_1())
                .child(
                    div()
                        .border_t(px(0.5))
                        .border_color(rgba(look.soft(0.09)))
                        .pt(px(6.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .children(utilities.map(icon)),
                )
        }
    }
}

fn space_pill(look: Look, name: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(rgba(look.soft(if look.dark { 0.09 } else { 0.06 })))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(look.ink()))
        .child(said(format!("{} ▾", name.into())))
}

fn spaces_row(look: Look) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .pt(px(3.))
        .px(px(4.))
        .pb(px(6.))
        .text_size(px(11.))
        .text_color(rgba(look.soft(0.40)))
        .whitespace_nowrap()
        .overflow_hidden()
}

struct Page {
    kicker: String,
    title: &'static str,
}

fn living(
    state: &OnboardingState,
    look: Look,
    room: gpui::Size<f32>,
    host: &'static str,
    page: Page,
) -> Div {
    let Page { kicker, title } = page;
    let kept = state.kept_favorites();
    let names: Vec<&str> = match kept.is_empty() {
        true => SEED_FAVORITES.to_vec(),
        false => kept,
    };
    let favorites = (names.into_iter().take(4))
        .map(|name| Fav {
            name: name.into(),
            shown: 1.,
        })
        .collect();
    let tabs = SEED_TABS.iter().map(|tab| (tab.to_string(), 1.)).collect();
    let card = |label: &'static str, value: &'static str| {
        div()
            .flex_1()
            .min_w_0()
            .px(px(16.))
            .py(px(14.))
            .rounded(px(12.))
            .bg(rgba(if look.dark { 0xFFFFFF0A } else { 0xF3F0E8FF }))
            .border_1()
            .border_color(rgba(if look.dark { 0xFFFFFF14 } else { 0x16161812 }))
            .child(
                div()
                    .mb(px(4.))
                    .text_size(px(10.5))
                    .text_color(rgba(look.page_ink(if look.dark { 0.44 } else { 0.46 })))
                    .child(said(label)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(look.page_ink(1.)))
                    .child(said(value)),
            )
    };
    bwin(look, room)
        .child(
            pane(look)
                .child(
                    glow(
                        match look.dark {
                            true => 0x94A3B829,
                            false => 0xEADAC38C,
                        },
                        150.,
                        70.,
                    )
                    .left(px(80.))
                    .top(px(250.)),
                )
                .child(
                    div()
                        .pt(px(72.))
                        .px(px(44.))
                        .child(
                            div()
                                .mb(px(10.))
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(
                                    look.page_ink(if look.dark { 0.44 } else { 0.46 }),
                                ))
                                .child(said(kicker)),
                        )
                        .child(
                            display(HEADLINE, 37.)
                                .mb(px(14.))
                                .max_w(px(440.))
                                .text_color(rgba(look.page_ink(1.)))
                                .child(said(title)),
                        )
                        .child(
                            div()
                                .mb(px(24.))
                                .max_w(px(430.))
                                .text_size(px(13.5))
                                .line_height(px(22.7))
                                .text_color(rgba(
                                    look.page_ink(if look.dark { 0.66 } else { 0.64 }),
                                ))
                                .child(said(
                                    "Full-bleed pages, Spaces that keep every project cleanly separated, and your own AI agents working in real tabs you can watch or take over at any moment.",
                                )),
                        )
                        .child(
                            div()
                                .max_w(px(430.))
                                .flex()
                                .gap(px(12.))
                                .child(card("Privacy", "Zero tracking, GPL-3.0"))
                                .child(card("Engine", "Native Rust UI + Chromium")),
                        ),
                )
                .child(whisper(look, host)),
        )
        .child(sheet(
            look,
            spaces_row(look).child(space_pill(look, state.space_name().to_string())),
            favorites,
            tabs,
            None,
        ))
}

fn arrive(element: Div, t: f32) -> Div {
    element
        .relative()
        .top(px((1. - spring(t)) * 10.))
        .opacity(t.clamp(0., 1.))
}

fn counted(n: usize, one: &str, many: &str) -> String {
    match n {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

fn import_preview(state: &OnboardingState, look: Look, room: gpui::Size<f32>) -> Div {
    let look = look.expanded();
    let phase = state.import;
    let idle = phase == ImportPhase::Idle;
    let browser = state.browser;
    let here = state.profiles(browser).is_some();
    let brought = state.brought.as_ref();
    let favorites: Vec<Fav> = match idle {
        true => Vec::new(),
        false => (state.kept_favorites().into_iter().take(4).enumerate())
            .map(|(at, name)| Fav {
                name: name.into(),
                shown: phase.reveal(at, 7),
            })
            .collect(),
    };
    let tabs: Vec<(String, f32)> = match (idle, brought) {
        (false, Some(brought)) => (brought.tabs.iter().take(3).cloned().enumerate())
            .map(|(at, title)| (title, phase.reveal(4 + at, 7)))
            .collect(),
        _ => Vec::new(),
    };
    let empty = (favorites.is_empty() && tabs.is_empty()).then(|| {
        said(match phase {
            ImportPhase::Idle => "Your Spaces and tabs arrive here".to_string(),
            ImportPhase::Importing { .. } => format!("Reading {}…", browser.name()),
            ImportPhase::Done => format!("No open tabs came over from {}", browser.name()),
        })
    });
    let names: Vec<String> = match brought {
        Some(brought) if !brought.spaces.is_empty() => brought
            .spaces
            .iter()
            .map(|space| space.name.clone())
            .collect(),
        _ => vec![state.space_name().to_string()],
    };
    let spaces = {
        let row = spaces_row(look);
        let current = names[0].clone();
        let row = match names.get(1) {
            Some(left) => row.child(said(left.clone())).child("·"),
            None => row,
        };
        let row = row.child(space_pill(look, current));
        match names.get(2) {
            Some(right) => row.child("·").child(said(right.clone())),
            None => row,
        }
    };
    let cards: Vec<(String, String)> = match brought {
        Some(brought) if phase == ImportPhase::Done => (brought.spaces.iter().take(4))
            .map(|space| {
                (
                    space.name.clone(),
                    format!(
                        "{} · {}",
                        counted(space.pins, "pin", "pins"),
                        counted(space.tabs, "tab", "tabs")
                    ),
                )
            })
            .collect(),
        _ => (state.profiles(browser).unwrap_or_default().iter().take(4))
            .map(|profile| (profile.clone(), "Profile".to_string()))
            .collect(),
    };
    let kicker_words = match (cards.is_empty(), phase) {
        (true, ImportPhase::Done) => format!("Nothing to import from {}", browser.name()),
        (true, _) => format!("{} isn't on this machine", browser.name()),
        (false, ImportPhase::Done) => {
            format!("Imported · {}", counted(cards.len(), "Space", "Spaces"))
        }
        (false, _) => format!(
            "Ready to import · {}",
            counted(cards.len(), "profile", "profiles")
        ),
    };
    let pad = 32.;
    let wide = ((room.width - look.rail() - pad * 2. - 10.) / 2.).max(80.);
    let card = |(at, (name, sub)): (usize, (String, String))| {
        let on = at == 0;
        div()
            .w(px(wide))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(14.))
            .border_1()
            .bg(rgba(match (look.dark, on) {
                (true, _) => 0xFFFFFF0A,
                (false, true) => 0xF3F0E8FF,
                (false, false) => 0xFBF9F4FF,
            }))
            .border_color(rgba(match on {
                true => look.page_ink(1.),
                false => look.page_ink(0.09),
            }))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(said(name)),
            )
            .child(
                div()
                    .mt(px(3.))
                    .text_size(px(11.5))
                    .text_color(rgba(look.page_ink(0.55)))
                    .truncate()
                    .child(said(sub)),
            )
    };
    let status = match (here, phase) {
        (false, _) => None,
        (true, ImportPhase::Idle) => Some("~1.2s".to_string()),
        (true, ImportPhase::Importing { progress }) => {
            Some(format!("{}%", (progress * 100.).round() as u32))
        }
        (true, ImportPhase::Done) => Some("done".to_string()),
    };
    let said_why = brought
        .and_then(|brought| brought.note.clone())
        .filter(|_| here && phase == ImportPhase::Done);
    let note = match (here, said_why) {
        (true, Some(why)) => why,
        (true, None) => format!("Local import only · {} stays untouched", browser.name()),
        (false, _) => format!("Install {} or pick a browser found here", browser.name()),
    };
    bwin(look, room)
        .child(
            pane(look)
                .child(
                    div()
                        .pt(px(64.))
                        .px(px(pad))
                        .child(
                            div()
                                .mb(px(10.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(look.page_ink(0.46)))
                                .child(said(kicker_words.to_uppercase())),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(10.))
                                .children(cards.into_iter().enumerate().map(card)),
                        )
                        .child(
                            div()
                                .mt(px(16.))
                                .px(px(14.))
                                .py(px(12.))
                                .rounded(px(12.))
                                .bg(rgba(if look.dark { 0xFFFFFF0A } else { 0xFBF9F4FF }))
                                .border_1()
                                .border_color(rgba(look.page_ink(0.08)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .text_size(px(12.))
                                .text_color(rgba(look.page_ink(0.65)))
                                .child(div().flex_1().min_w_0().child(said(note)))
                                .children(status.map(|status| {
                                    div().flex_none().text_size(px(11.)).child(said(status))
                                })),
                        ),
                )
                .child(whisper(look, HOME)),
        )
        .child(sheet(look, spaces, favorites, tabs, empty))
}

fn field_preview(state: &OnboardingState, look: Look, room: gpui::Size<f32>) -> Div {
    let os = state.os();
    let models = state.models();
    let dark = look.dark;
    let soft = |a: f32| look.soft(a);
    let ask = div()
        .w(px(540.))
        .h(px(50.))
        .pl(px(18.))
        .pr(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(25.))
        .bg(match dark {
            true => linear_gradient(
                155.,
                linear_color_stop(rgba(0x262932F0), 0.),
                linear_color_stop(rgba(0x1A1C22E0), 1.),
            ),
            false => linear_gradient(
                155.,
                linear_color_stop(rgba(0xFFFFFFF0), 0.),
                linear_color_stop(rgba(0xF7F6F2E0), 1.),
            ),
        })
        .shadow(look.glass_shadows(18.))
        .child(arrow("icons/search.svg", 14., soft(0.48)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.5))
                .text_color(rgba(match models.is_empty() {
                    true => soft(0.46),
                    false => look.ink(),
                }))
                .child(said(match models.is_empty() {
                    true => "Connect a provider to ask",
                    false => "Ask about this page, or anything",
                })),
        )
        .child(
            div()
                .px(px(6.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(rgba(soft(0.06)))
                .text_size(px(10.))
                .text_color(rgba(soft(0.48)))
                .child(said("Tab")),
        )
        .child(
            div()
                .h(px(30.))
                .p(px(3.))
                .rounded(px(15.))
                .bg(rgba(soft(0.06)))
                .flex()
                .items_center()
                .gap(px(2.))
                .text_size(px(11.5))
                .child(
                    div()
                        .px(px(9.))
                        .text_color(rgba(soft(0.46)))
                        .child(said("Search")),
                )
                .child(
                    div()
                        .h(px(24.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(12.))
                        .bg(rgba(if dark { 0x34363DFF } else { 0xFFFFFFFF }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(look.ink()))
                        .shadow(vec![cast(0x1616181A, 1., 3.)])
                        .child(said("Ask")),
                ),
        )
        .child(
            div()
                .size(px(32.))
                .rounded_full()
                .bg(rgba(look.ink()))
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgba(look.page()))
                .font_weight(FontWeight::BOLD)
                .text_size(px(13.))
                .child("↩"),
        );
    let chip = |first: bool| {
        div()
            .h(px(28.))
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(14.))
            .text_size(px(12.))
            .border(px(0.5))
            .when(first, |chip| {
                chip.bg(rgba(if dark { 0x2A2C33FF } else { 0xFFFFFFFF }))
                    .border_color(rgba(soft(0.12)))
                    .text_color(rgba(look.ink()))
                    .shadow(vec![cast(0x1616180D, 2., 6.)])
            })
            .when(!first, |chip| {
                chip.bg(rgba(if dark { 0xFFFFFF0F } else { 0xFFFFFFB8 }))
                    .border_color(rgba(soft(0.10)))
                    .text_color(rgba(soft(0.72)))
            })
    };
    let chevron = || arrow("icons/chevron-down.svg", 11., soft(0.46));
    let model_chip = match state.model {
        Some(model) => {
            let (color, mark) = model.provider.badge();
            chip(true)
                .child(badge(color, 15., 4., mark.sized(10.)))
                .child(said(model.label))
                .child(chevron())
        }
        None => chip(true).child(said("No model yet")).child(chevron()),
    };
    let chips = div()
        .flex()
        .gap(px(8.))
        .child(model_chip)
        .child(
            chip(false)
                .child(arrow("icons/sliders-horizontal.svg", 12., soft(0.72)))
                .child(said(state.effort.label()))
                .child(chevron()),
        )
        .child(
            chip(false)
                .child(arrow("icons/shield.svg", 14., soft(0.72)))
                .child(said("Guard"))
                .child(chevron()),
        );
    let mut menu_rows: Vec<AnyElement> = Vec::new();
    for (at, provider) in state.connected.iter().enumerate() {
        if at > 0 {
            menu_rows.push(
                div()
                    .mx(px(6.))
                    .my(px(3.))
                    .h(px(0.5))
                    .bg(rgba(soft(0.08)))
                    .into_any_element(),
            );
        }
        for model in provider.models() {
            let picked = state.model == Some(*model);
            let (color, mark) = provider.badge();
            menu_rows.push(
                div()
                    .h(px(31.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .text_color(rgba(if picked { look.ink() } else { soft(0.72) }))
                    .when(picked, |row| {
                        row.bg(rgba(if dark { 0xFFFFFF14 } else { 0xF3F0E8FF }))
                    })
                    .child(badge(color, 16., 4., mark.sized(10.)))
                    .child(
                        div()
                            .flex_1()
                            .when(picked, |name| name.font_weight(FontWeight::MEDIUM))
                            .child(said(model.label)),
                    )
                    .child(match picked {
                        true => arrow("icons/check.svg", 13., look.ink()).into_any_element(),
                        false => div()
                            .text_size(px(10.5))
                            .text_color(rgba(soft(0.42)))
                            .child(said(model.cue))
                            .into_any_element(),
                    })
                    .into_any_element(),
            );
        }
    }
    if menu_rows.is_empty() {
        menu_rows.push(
            div()
                .h(px(31.))
                .px(px(9.))
                .flex()
                .items_center()
                .text_size(px(12.))
                .text_color(rgba(soft(0.46)))
                .child(said("No providers yet"))
                .into_any_element(),
        );
    }
    let menu = div()
        .mt(px(4.))
        .w(px(260.))
        .p(px(6.))
        .rounded(px(14.))
        .bg(rgba(if dark { 0x1E2026F0 } else { 0xFFFFFFF0 }))
        .border(px(0.5))
        .border_color(rgba(soft(0.11)))
        .shadow(vec![cast(
            if dark { 0x00000066 } else { 0x1616181C },
            18.,
            44.,
        )])
        .flex()
        .flex_col()
        .gap(px(2.))
        .children(menu_rows);
    bwin(look, room)
        .bg(match dark {
            true => linear_gradient(
                180.,
                linear_color_stop(rgba(0x181A20FF), 0.),
                linear_color_stop(rgba(0x0F1115FF), 1.),
            ),
            false => linear_gradient(
                180.,
                linear_color_stop(rgba(0xFFFFFFFF), 0.),
                linear_color_stop(rgba(0xF5F3EEFF), 1.),
            ),
        })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(18.))
        .child(knot(alpha(look.ink(), 0.35), 34.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgba(soft(0.40)))
                .child(said(format!(
                    "{} · {} ONE FIELD",
                    state.space_name().to_uppercase(),
                    os.chord("T")
                ))),
        )
        .child(ask)
        .child(chips)
        .child(menu)
}

const HANDOFF_PILL: &str = "Agent paused · Sign in, then hand back ↩";

fn vault_preview(state: &OnboardingState, look: Look, room: gpui::Size<f32>) -> Div {
    let dark = look.dark;
    let soft = |a: f32| look.soft(a);
    let theme = Theme::of(dark);
    let (vault_color, vault_mark) = state.vault.badge();
    let input = |value: &'static str, strong: bool| {
        div()
            .h(px(38.))
            .px(px(12.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(10.))
            .border(px(if strong { 1.5 } else { 1. }))
            .border_color(rgba(if strong { look.ink() } else { soft(0.14) }))
            .text_size(px(13.))
            .child(said(value))
    };
    let response = div()
        .px(px(12.))
        .py(px(10.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(14.))
        .bg(rgba(theme.signal_glow))
        .border_1()
        .border_color(rgba(theme.signal))
        .child(
            div()
                .flex_none()
                .size(px(8.))
                .rounded_full()
                .bg(rgba(theme.signal)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .child(said(HANDOFF_PILL)),
        );
    bwin(look, room)
        .bg(rgba(if dark { 0x16171BFF } else { 0xFBF9F4FF }))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .w(px(360.))
                .p(px(28.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .rounded(px(18.))
                .bg(rgba(if dark { 0x1F2126FF } else { 0xFFFFFFFF }))
                .border_1()
                .border_color(rgba(soft(0.10)))
                .shadow(vec![cast(
                    if dark { 0x00000059 } else { 0x16161817 },
                    20.,
                    52.,
                )])
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(badge(0x5E6AD2FF, 24., 6., Mark::Letter("L", 12.)))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said("Sign in to Linear")),
                        ),
                )
                .child(input("mara@studio.example", false))
                .child(input("••••••••••••", true).child(badge(
                    vault_color,
                    20.,
                    5.,
                    Mark::Icon(vault_mark, 12.),
                )))
                .child(response)
                .child(
                    div()
                        .pt(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(11.5))
                        .text_color(rgba(soft(0.52)))
                        .child(arrow("icons/shield.svg", 14., soft(0.52)))
                        .child(said(
                            "Agent receives the logged-in tab, never the password.",
                        )),
                ),
        )
        .child(whisper(look, "linear.app"))
}

fn terminal_preview(state: &OnboardingState, mono: SharedString, width: f32) -> Div {
    let p = state.palette();
    let os = state.os();
    let ink = 0xF3F0E8FF;
    let prompt = match os {
        HostOs::Windows => "PS>",
        HostOs::MacOs | HostOs::Linux => "$",
    };
    let command = |words: String| {
        div()
            .flex()
            .gap(px(8.))
            .child(div().text_color(rgba(alpha(ink, 0.45))).child(prompt))
            .child(said(words))
    };
    let out = |words: String, a: f32| {
        div()
            .pl(px(16.))
            .text_color(rgba(alpha(ink, a)))
            .child(said(words))
    };
    let mut body = vec![command("Browser access".into())];
    body.extend(
        state
            .status_lines()
            .into_iter()
            .map(|(what, value)| out(format!("{what:<10} {value}"), 0.78)),
    );
    if !state.await_results && matches!(state.cli, CliInstallState::Installing { .. }) {
        body.extend(
            state
                .cli_lines()
                .into_iter()
                .take(state.visible_cli_lines())
                .map(|line| out(line, 0.78)),
        );
    }
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .px(px(24.))
                .py(px(22.))
                .rounded(px(16.))
                .bg(rgba(0x161618FF))
                .text_color(rgba(ink))
                .shadow(vec![cast(0x16161838, 24., 60.)])
                .when(p.dark(), |terminal| {
                    terminal.border_1().border_color(rgba(0xF3F0E81A))
                })
                .child(
                    div()
                        .mb(px(14.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.5))
                        .text_color(rgba(alpha(ink, 0.48)))
                        .child(said("Developer setup"))
                        .child(said(state.mcp_mode.label())),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(12.5))
                        .line_height(px(23.))
                        .children(body),
                ),
        )
        .child(
            div()
                .px(px(20.))
                .py(px(16.))
                .rounded(px(16.))
                .bg(rgba(p.raised))
                .border_1()
                .border_color(rgba(p.hair))
                .text_color(rgba(p.ink))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(said("Every external action is logged")),
                        )
                        .child(sub_text(
                            p,
                            "Inspect or revoke any CLI or MCP session anytime in Settings → Activity Log.",
                        )),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(11.))
                        .py(px(5.))
                        .rounded_full()
                        .bg(rgba(p.seg))
                        .font_family(mono)
                        .text_size(px(11.))
                        .text_color(rgba(p.ink2))
                        .child(said(state.mcp_mode.label())),
                ),
        )
}

impl Focusable for OnboardingView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OnboardingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.state.os_dark = os_dark(window);
        skin::wear(self.state.dark(), window, cx);
        self.tick(window);
        self.wear(cx);
        let p = self.state.palette();
        let viewport = window.viewport_size();
        let room = size(f32::from(viewport.width), f32::from(viewport.height));
        let body = match self.state.step {
            Step::Welcome => self.welcome(p, room, cx),
            Step::Woven => self.finale(p, cx),
            _ => {
                let stage_room = size(room.width - RAIL_WIDTH, room.height);
                div()
                    .size_full()
                    .flex()
                    .child(self.rail(p, cx))
                    .child(framed(p, self.preview(stage_room)))
            }
        };
        wp::foundation::focus::tab_keys(
            div()
                .id("woven-onboarding")
                .role(gpui::Role::Dialog)
                .aria_label(SharedString::from(
                    self.state.step.title().replace('\n', " "),
                ))
                .children(crate::probe::frame())
                .track_focus(&self.focus_handle)
                .size_full()
                .bg(rgba(p.canvas))
                .text_color(rgba(p.ink))
                .text_size(px(13.5))
                .child(body),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use woven_primitives::test_support::tap;

    use super::*;

    const SOURCE: &str = include_str!("onboarding.rs");

    fn config(os: HostOs) -> OnboardingConfig {
        OnboardingConfig {
            os,
            version: "0.4.1".into(),
            mono: "Menlo".into(),
        }
    }

    fn state(os: HostOs) -> OnboardingState {
        OnboardingState::new(config(os), false)
    }

    fn detected(browser: Browser, profiles: &[&str]) -> Detected {
        Detected {
            browser,
            profiles: profiles.iter().map(|name| name.to_string()).collect(),
            kinds: vec!["Bookmarks".into(), "History".into()],
        }
    }

    fn run(state: &mut OnboardingState, total: Duration) {
        let frame = Duration::from_millis(16);
        let mut spent = Duration::ZERO;
        while spent < total {
            state.advance(frame);
            spent += frame;
        }
    }

    #[test]
    fn each_os_offers_its_own_browsers() {
        let names = |os: HostOs| -> Vec<&str> { os.browsers().iter().map(|b| b.name()).collect() };
        assert_eq!(names(HostOs::MacOs), ["Arc", "Chrome", "Safari"]);
        assert_eq!(names(HostOs::Windows), ["Chrome", "Edge", "Firefox", "Arc"]);
        assert_eq!(names(HostOs::Linux), ["Chrome", "Firefox", "Brave"]);
        for os in HostOs::ALL {
            assert_eq!(state(os).browser, os.browsers()[0]);
            assert!(os != HostOs::MacOs || !os.browsers().contains(&Browser::Edge));
            assert!(os == HostOs::MacOs || !os.browsers().contains(&Browser::Safari));
        }
    }

    #[test]
    fn each_os_offers_its_own_vaults_and_unlock() {
        let names =
            |os: HostOs| -> Vec<String> { os.vaults().iter().map(|v| v.name(os)).collect() };
        assert_eq!(
            names(HostOs::MacOs),
            ["1Password (Touch ID)", "Bitwarden", "iCloud Passwords"]
        );
        assert_eq!(
            names(HostOs::Windows),
            ["1Password (Windows Hello)", "Bitwarden", "KeePassXC"]
        );
        assert_eq!(
            names(HostOs::Linux),
            ["1Password", "Bitwarden", "KeePassXC"]
        );
        assert_eq!(Vault::OnePassword.unlock(HostOs::MacOs), "Touch ID");
        assert_eq!(Vault::OnePassword.unlock(HostOs::Windows), "Windows Hello");
        assert_eq!(
            Vault::OnePassword.blurb(HostOs::MacOs),
            "Touch ID unlock & autofill extension"
        );
        assert_eq!(Vault::ICloud.verb(), "Enable");
        assert_eq!(Vault::Bitwarden.verb(), "Install");
    }

    #[test]
    fn shortcuts_use_command_on_the_mac_and_ctrl_elsewhere() {
        assert_eq!(HostOs::MacOs.chord("T"), "⌘T");
        assert_eq!(HostOs::Windows.chord("T"), "Ctrl+T");
        assert_eq!(HostOs::Linux.chord("F"), "Ctrl+F");
        let titles = HostOs::MacOs.gestures().map(|gesture| gesture.title);
        assert_eq!(titles, ["One Field", "Sidebar", "Link Peek", "Split View"]);
        let keys = HostOs::MacOs.gestures().map(|gesture| gesture.keys);
        assert_eq!(keys, ["⌘T · ⌘L", "⌘S", "⇧Click", "⌥Click"]);
        for os in [HostOs::Windows, HostOs::Linux] {
            for gesture in os.gestures() {
                assert!(!gesture.keys.contains('⌘') && !gesture.body.contains('⌘'));
                assert!(!gesture.keys.contains('⇧') && !gesture.keys.contains('⌥'));
            }
            assert_eq!(os.gestures()[0].keys, "Ctrl+T · Ctrl+L");
        }
    }

    #[test]
    fn the_counter_reads_like_the_blueprint() {
        assert_eq!(Step::Welcome.count(), "01 / 07");
        assert_eq!(Step::Woven.count(), "07 / 07");
    }

    #[test]
    fn the_cli_lands_where_each_os_keeps_user_binaries() {
        assert_eq!(HostOs::MacOs.cli_path(), "~/.local/bin/woven");
        assert_eq!(HostOs::Linux.cli_path(), "~/.local/bin/woven");
        assert_eq!(
            HostOs::Windows.cli_path(),
            "%LOCALAPPDATA%\\woven\\bin\\woven.exe"
        );
        for os in HostOs::ALL {
            assert!(os.cli_path().starts_with(os.cli_dir()));
            let state = state(os);
            assert_eq!(
                state.install_action(),
                OnboardingAction::InstallCli {
                    path: os.cli_path(),
                    mcp: false,
                    mode: McpMode::ReadOnly
                }
            );
            assert!(state.cli_lines()[0].contains(os.cli_path()));
        }
    }

    #[test]
    fn external_access_starts_read_only() {
        let state = state(HostOs::MacOs);
        assert_eq!(state.mcp_mode, McpMode::ReadOnly);
        assert!(!state.mcp);
        assert_eq!(
            state.summary()[2],
            ("Password manager".into(), "skipped".into())
        );
        assert_eq!(state.summary()[3], ("MCP".into(), "off".into()));
        assert_eq!(
            state.status_lines()[2].1,
            "read-only (activity log enabled)"
        );
        assert_eq!(state.status_lines()[0].1, "not installed yet");
    }

    #[test]
    fn auto_follows_the_os_and_manual_choices_override_it() {
        let mut light_os = state(HostOs::MacOs);
        assert!(!light_os.dark());
        assert_eq!(light_os.palette(), &WARM_CORD);
        let mut dark_os = OnboardingState::new(config(HostOs::MacOs), true);
        assert!(dark_os.dark());
        assert_eq!(dark_os.palette(), &WARM_CHARCOAL);
        light_os.os_dark = true;
        assert!(light_os.dark(), "Auto flips live with the OS");
        light_os.act(&OnboardingAction::Appearance(Appearance::Light));
        assert!(!light_os.dark() && light_os.theme() == &crate::tokens::LIGHT);
        dark_os.act(&OnboardingAction::Appearance(Appearance::Light));
        assert_eq!(dark_os.palette(), &WARM_CORD);
        dark_os.act(&OnboardingAction::Appearance(Appearance::Dark));
        dark_os.os_dark = false;
        assert!(dark_os.dark() && dark_os.theme() == &crate::tokens::DARK);
        dark_os.act(&OnboardingAction::Appearance(Appearance::Auto));
        assert!(!dark_os.dark());
    }

    #[test]
    fn the_warm_palettes_carry_the_blueprint_colors() {
        assert_eq!(
            (
                WARM_CORD.canvas,
                WARM_CORD.raised,
                WARM_CORD.stage,
                WARM_CORD.ink,
                WARM_CORD.ink2,
                WARM_CORD.ink3,
                WARM_CORD.hair2,
            ),
            (
                0xF3F0E8FF, 0xFBF9F4FF, 0xEAE6DCFF, 0x161618FF, 0x161618B3, 0x16161875, 0x1616182E
            )
        );
        assert_eq!(
            (
                WARM_CHARCOAL.canvas,
                WARM_CHARCOAL.raised,
                WARM_CHARCOAL.stage,
                WARM_CHARCOAL.ink,
                WARM_CHARCOAL.input,
                WARM_CHARCOAL.card_on,
                WARM_CHARCOAL.seg_on,
            ),
            (
                0x141416FF, 0x1C1D21FF, 0x0E0F12FF, 0xF3F0E8FF, 0x1C1D21FF, 0x222328FF, 0x2A2B31FF
            )
        );
        assert_eq!(WARM_CORD.amber, crate::tokens::LIGHT.signal);
        assert_eq!(WARM_CHARCOAL.amber, crate::tokens::DARK.signal);
        assert_eq!(faint(WARM_CORD.ink), 0x1616180B);
    }

    #[test]
    fn import_runs_from_idle_through_a_staggered_fill_to_done() {
        let mut state = state(HostOs::MacOs);
        assert_eq!(state.import, ImportPhase::Idle);
        assert_eq!(state.import.reveal(0, 7), 0.);
        state.act(&OnboardingAction::Import(Browser::Chrome));
        assert_eq!(state.import, ImportPhase::Idle, "Chrome isn't here");
        state.detected = vec![detected(Browser::Chrome, &["Default"])];
        state.act(&OnboardingAction::Import(Browser::Chrome));
        assert_eq!(state.browser, Browser::Chrome);
        assert_eq!(state.import, ImportPhase::Importing { progress: 0. });
        assert!(state.animating());
        run(&mut state, IMPORT_TIME / 2);
        let ImportPhase::Importing { progress } = state.import else {
            panic!("{:?}", state.import);
        };
        assert!((0.4..0.6).contains(&progress), "{progress}");
        let (first, last) = (state.import.reveal(0, 7), state.import.reveal(6, 7));
        assert!(first > last, "earlier rows lead: {first} {last}");
        state.act(&OnboardingAction::ChooseBrowser(Browser::Safari));
        assert_eq!(state.browser, Browser::Chrome, "no switching mid-import");
        run(&mut state, IMPORT_TIME);
        assert_eq!(state.import, ImportPhase::Done);
        assert!(!state.animating());
        assert!((0..7).all(|at| state.import.reveal(at, 7) == 1.));
    }

    #[test]
    fn live_setup_waits_for_results_and_clears_the_preview_on_skip_or_change() {
        let mut state = state(HostOs::Linux);
        state.await_results = true;
        state.detected = vec![detected(Browser::Chrome, &["Default"])];
        state.act(&OnboardingAction::Import(Browser::Chrome));
        state.act(&state.install_action());
        state.advance(Duration::from_secs(30));
        assert!(state.importing());
        assert!(!state.animating());
        assert!(matches!(state.cli, CliInstallState::Installing { .. }));
        state.act(&OnboardingAction::SkipImport);
        assert_eq!(state.import, ImportPhase::Idle);
        assert_eq!(state.step, Step::Material);
        for action in [
            OnboardingAction::SkipImport,
            OnboardingAction::ChooseBrowser(Browser::Firefox),
        ] {
            state.import = ImportPhase::Done;
            state.bring(Brought {
                spaces: Vec::new(),
                tabs: Vec::new(),
                note: None,
                favorites: vec!["Seed catalog".into()],
            });
            assert_eq!(state.kept_favorites(), ["Seed catalog"]);
            state.act(&action);
            assert!(state.brought.is_none());
            assert!(state.kept_favorites().is_empty());
            assert_eq!(state.import, ImportPhase::Idle);
        }
    }

    #[test]
    fn browser_cards_count_what_this_machine_has_then_what_came_over() {
        let mut state = state(HostOs::MacOs);
        assert_eq!(state.browser_cue(Browser::Safari), "Not on this machine");
        assert!(state.favorites.is_empty(), "no made-up favorites");
        state.detected = vec![detected(Browser::Arc, &["Personal", "Work"])];
        assert_eq!(state.browser_cue(Browser::Arc), "2 profiles");
        state.detected.push(detected(Browser::Chrome, &["Default"]));
        assert_eq!(state.browser_cue(Browser::Chrome), "1 profile");
        state.act(&OnboardingAction::Import(Browser::Arc));
        run(&mut state, IMPORT_TIME * 2);
        state.bring(Brought {
            spaces: vec![
                BroughtSpace {
                    name: "Lab".into(),
                    pins: 3,
                    tabs: 2,
                },
                BroughtSpace {
                    name: "Home".into(),
                    pins: 1,
                    tabs: 0,
                },
            ],
            favorites: vec!["Docs".into(), "Calendar".into()],
            tabs: vec!["Notes".into()],
            note: None,
        });
        assert_eq!(state.browser_cue(Browser::Arc), "2 Spaces · 4 pins");
        assert_eq!(state.kept_favorites(), ["Docs", "Calendar"]);
        state.act(&OnboardingAction::KeepFavorite(1, false));
        assert_eq!(state.kept_favorites(), ["Docs"]);
        state.act(&OnboardingAction::ChooseBrowser(Browser::Chrome));
        assert_eq!(state.brought, None);
    }

    #[test]
    fn the_spring_settles_at_one_after_overshooting() {
        assert_eq!((spring(0.), spring(1.)), (0., 1.));
        let peak = (1..100)
            .map(|at| spring(at as f32 / 100.))
            .fold(0., f32::max);
        assert!(peak > 1.05 && peak < 1.25, "{peak}");
    }

    #[test]
    fn the_vault_preview_follows_the_vault_and_agents_always_hand_back() {
        let mut state = state(HostOs::Windows);
        assert_eq!(state.vault, Vault::OnePassword);
        state.act(&OnboardingAction::InstallVault(Vault::KeePassXc));
        state.act(&OnboardingAction::InstallVault(Vault::KeePassXc));
        assert_eq!(state.vault, Vault::KeePassXc);
        assert_eq!(state.opened_vaults, [Vault::KeePassXc]);
        assert_eq!(
            state.summary()[2],
            ("KeePassXC".to_string(), "store opened".to_string())
        );
    }

    #[test]
    fn cli_install_streams_one_line_at_a_time_then_finishes() {
        let mut state = state(HostOs::Linux);
        assert_eq!(
            (state.cli, state.visible_cli_lines()),
            (CliInstallState::Ready, 0)
        );
        state.act(&OnboardingAction::Mcp(true));
        state.act(&OnboardingAction::McpMode(McpMode::Guard));
        state.act(&state.install_action());
        assert_eq!(state.cli, CliInstallState::Installing { step: 0 });
        assert_eq!(state.visible_cli_lines(), 1);
        let lines = state.cli_lines();
        assert!(lines.iter().any(|line| line.contains("Guard")));
        assert_eq!(state.status_lines()[1].1, "external access enabled");
        let mut seen = vec![1];
        for _ in 0..lines.len() * 2 {
            run(&mut state, CLI_LINE / 2);
            seen.push(state.visible_cli_lines());
        }
        assert!(
            seen.windows(2)
                .all(|pair| pair[1] >= pair[0] && pair[1] - pair[0] <= 1)
        );
        assert_eq!(state.cli, CliInstallState::Installed);
        assert_eq!(state.visible_cli_lines(), lines.len());
        assert_eq!(state.status_lines()[0].1, "~/.local/bin/woven (0.4.1)");
        assert_eq!(state.summary()[3], ("CLI & MCP".into(), "guard".into()));
        let mut off = self::state(HostOs::Windows);
        off.act(&OnboardingAction::Mcp(false));
        assert!(off.cli_lines().iter().all(|line| !line.contains("socket")));
        assert!(off.cli_lines()[0].contains("%LOCALAPPDATA%"));
        assert_eq!(off.status_lines()[1].1, "off");
    }

    #[test]
    fn providers_feed_the_default_model() {
        let mut state = state(HostOs::MacOs);
        assert!(state.models().is_empty() && state.model.is_none());
        state.act(&OnboardingAction::DefaultModel(OPENAI_MODELS[0]));
        assert!(state.model.is_none(), "not connected yet");
        state.act(&OnboardingAction::Connect(Provider::Anthropic));
        assert_eq!(state.link(Provider::Anthropic), Link::SigningIn);
        assert!(state.connected.is_empty(), "a click alone never signs in");
        assert!(state.model.is_none());
        state.linked(Provider::Anthropic, Link::In);
        assert_eq!(state.model, Some(ANTHROPIC_MODELS[0]));
        state.linked(Provider::OpenAi, Link::In);
        state.act(&OnboardingAction::DefaultModel(OPENAI_MODELS[0]));
        assert_eq!(state.model, Some(OPENAI_MODELS[0]));
        assert_eq!(OPENAI_MODELS[0].label, "GPT-5.3-Codex");
        state.linked(Provider::OpenAi, Link::Out);
        assert_eq!(state.model, Some(ANTHROPIC_MODELS[0]));
        assert_eq!(state.effort, Effort::Medium);
        state.act(&OnboardingAction::Effort(state.effort.next()));
        assert_eq!(state.effort, Effort::High);
        assert_eq!(Effort::High.next(), Effort::Low);
    }

    #[gpui::test]
    fn welcome_opens_import_without_signing_in(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::MacOs, Step::Welcome);
        let words = drawn(&view, cx);
        assert!(!has(&words, "Sign in to sync"));
        assert!(!has(&words, "Start without an account"));
        click(cx, "woven-onboarding-start");
        assert_eq!(
            view.read_with(cx, |view, _| view.state().step),
            Step::Browser
        );
        assert_eq!(host.actions.take(), [OnboardingAction::Step(Step::Browser)]);
    }

    #[test]
    fn providers_hide_behind_add_a_provider_and_say_why_sign_in_failed() {
        let mut state = state(HostOs::MacOs);
        assert!(state.shown_providers().is_empty(), "no rows up front");
        assert_eq!(state.addable_providers(), Provider::ALL);
        state.act(&OnboardingAction::AddProvider);
        assert!(state.adding);
        state.act(&OnboardingAction::Connect(Provider::Antigravity));
        assert!(!state.adding, "picking closes the picker");
        assert_eq!(state.shown_providers(), [Provider::Antigravity]);
        assert_eq!(state.link(Provider::Antigravity), Link::SigningIn);
        state.linked(
            Provider::Antigravity,
            Link::Failed("agy isn't installed".into()),
        );
        assert_eq!(
            state.link(Provider::Antigravity),
            Link::Failed("agy isn't installed".into())
        );
        state.act(&OnboardingAction::Connect(Provider::Antigravity));
        assert_eq!(
            state.link(Provider::Antigravity),
            Link::SigningIn,
            "try again"
        );
        state.act(&OnboardingAction::CancelSignIn(Provider::Antigravity));
        assert_eq!(
            state.shown_providers(),
            [Provider::Antigravity],
            "a picked row stays"
        );
        state.linked(Provider::Anthropic, Link::In);
        assert_eq!(
            state.shown_providers(),
            [Provider::Anthropic, Provider::Antigravity]
        );
        assert_eq!(state.addable_providers(), [Provider::OpenAi]);
        state.linked(Provider::Antigravity, Link::In);
        assert_eq!(state.models()[3].label, "Gemini 4 Neon");
    }

    #[test]
    fn unavailable_providers_cannot_start_a_login_or_select_a_model() {
        let mut state = state(HostOs::Linux);
        state.provider_setup[Provider::Anthropic as usize] =
            ProviderSetup::Unavailable("Needs a sandbox");
        state.act(&OnboardingAction::AddProvider);
        state.act(&OnboardingAction::Connect(Provider::Anthropic));
        assert!(state.adding);
        assert!(state.shown_providers().is_empty());
        assert_eq!(state.link(Provider::Anthropic), Link::Out);
        assert!(state.model.is_none());
        state.provider_setup[Provider::Anthropic as usize] = ProviderSetup::Install;
        state.act(&OnboardingAction::Connect(Provider::Anthropic));
        assert_eq!(state.link(Provider::Anthropic), Link::SigningIn);
    }

    #[test]
    fn providers_sign_in_honestly_and_cancel() {
        let mut state = state(HostOs::MacOs);
        state.act(&OnboardingAction::Connect(Provider::OpenAi));
        assert_eq!(state.link(Provider::OpenAi), Link::SigningIn);
        state.act(&OnboardingAction::CancelSignIn(Provider::OpenAi));
        assert_eq!(state.link(Provider::OpenAi), Link::Out);
        state.linked(Provider::OpenAi, Link::In);
        state.act(&OnboardingAction::Connect(Provider::OpenAi));
        state.act(&OnboardingAction::CancelSignIn(Provider::OpenAi));
        assert_eq!(
            state.link(Provider::OpenAi),
            Link::In,
            "a connected CLI stays"
        );
        assert_eq!(Provider::OpenAi.cli(), "ChatGPT");
    }

    #[test]
    fn step_two_offers_what_this_machine_has_first() {
        let mut state = state(HostOs::MacOs);
        assert_eq!(
            state.offered(),
            [Browser::Arc, Browser::Chrome, Browser::Safari]
        );
        state.detected = vec![
            detected(Browser::Ilo, &["Default"]),
            detected(Browser::Helium, &["Default"]),
            detected(Browser::Chrome, &["Default", "Work"]),
        ];
        assert_eq!(
            state.offered(),
            [Browser::Ilo, Browser::Helium, Browser::Chrome, Browser::Arc]
        );
        state.act(&OnboardingAction::ChooseBrowser(Browser::Safari));
        assert_eq!(state.offered().last(), Some(&Browser::Safari));
        assert_eq!(Browser::named("ilo"), Some(Browser::Ilo));
        assert_eq!(Browser::Ilo.letter(), "I");
        for browser in Browser::ALL {
            assert_eq!(Browser::named(browser.name()), Some(browser));
        }
    }

    #[test]
    fn sidebar_choices_name_the_real_rail_states() {
        assert_eq!(SidebarMode::default(), SidebarMode::Compact);
        assert_eq!(
            SidebarMode::ALL.map(SidebarMode::label),
            ["Compact", "Expanded"]
        );
        assert_eq!(SidebarMode::ALL.map(SidebarMode::width), [48., 260.]);
    }

    #[test]
    fn onboarding_keeps_telemetry_off_until_chosen() {
        let mut state = state(HostOs::Linux);
        state.act(&OnboardingAction::Step(Step::Browser));
        assert!(!state.telemetry, "telemetry is opt-in");
        state.act(&OnboardingAction::Telemetry(true));
        assert!(state.telemetry);
    }

    #[test]
    fn steps_walk_forward_and_back_within_bounds() {
        assert_eq!(Step::Welcome.back(), Step::Welcome);
        assert_eq!(Step::Woven.next(), Step::Woven);
        let walked: Vec<Step> = (0..6)
            .scan(Step::Welcome, |step, _| {
                *step = step.next();
                Some(*step)
            })
            .collect();
        assert_eq!(walked, Step::ALL[1..]);
        assert!(Step::Welcome.full_bleed() && Step::Woven.full_bleed());
        assert!(!Step::Material.full_bleed());
    }

    #[test]
    fn the_space_name_is_plain_text_with_a_default() {
        let mut state = state(HostOs::MacOs);
        assert_eq!(state.space_name(), "Studio");
        state.act(&OnboardingAction::NameSpace("  Field notes ".into()));
        assert_eq!(state.space_name(), "Field notes");
        state.act(&OnboardingAction::NameSpace("   ".into()));
        assert_eq!(state.space_name(), "Studio");
    }

    #[test]
    fn the_source_names_no_version_no_google_and_no_emoji() {
        let banned_version = concat!("2", ".0");
        assert!(!SOURCE.contains(banned_version));
        assert!(!SOURCE.contains(&["Continue with ", "Goo", "gle"].concat()));
        let emoji = |c: char| {
            matches!(
                c as u32,
                0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0xFE0F | 0x200D | 0x2B50
            )
        };
        let found: Vec<char> = SOURCE.chars().filter(|&c| emoji(c)).collect();
        assert!(found.is_empty(), "{found:?}");
        for step in Step::ALL {
            assert!(!step.title().contains(banned_version));
        }
    }

    #[derive(Default)]
    struct Recorder {
        actions: RefCell<Vec<OnboardingAction>>,
    }

    impl OnboardingHost for Recorder {
        fn act(&self, action: &OnboardingAction, _: &OnboardingState, _: &mut App) {
            self.actions.borrow_mut().push(action.clone());
        }
    }

    fn open(
        cx: &mut TestAppContext,
        os: HostOs,
    ) -> (Entity<OnboardingView>, Rc<Recorder>, &mut VisualTestContext) {
        let host = Rc::new(Recorder::default());
        let onboarding_host: Rc<dyn OnboardingHost> = host.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            OnboardingView::new(onboarding_host, config(os), window, cx)
        });
        cx.run_until_parked();
        (view, host, cx)
    }

    fn drawn(view: &Entity<OnboardingView>, cx: &mut VisualTestContext) -> Vec<String> {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT.take()
    }

    fn has(words: &[String], expected: &str) -> bool {
        words.iter().any(|w| w == expected)
    }

    #[gpui::test]
    fn each_step_is_a_dialog_called_by_its_title_and_every_button_is_named(
        cx: &mut TestAppContext,
    ) {
        use gpui::accesskit::Role;
        let (view, _, cx) = open(cx, HostOs::Linux);
        cx.simulate_a11y_activation();
        for step in Step::ALL {
            view.update(cx, |view, cx| view.act(OnboardingAction::Step(step), cx));
            cx.run_until_parked();
            let tree = cx.a11y_tree().expect("GPUI built a tree");
            let title = step.title().replace('\n', " ");
            assert!(
                (tree.nodes.iter())
                    .any(|(_, node)| node.role() == Role::Dialog && node.label() == Some(&*title)),
                "{step:?} isn't a dialog called {title}"
            );
            let unnamed: Vec<_> = (tree.nodes.iter())
                .filter(|(_, node)| node.role() == Role::Button)
                .filter(|(_, node)| node.label().is_none_or(str::is_empty))
                .map(|(_, node)| node.author_id().unwrap_or("").to_owned())
                .collect();
            assert!(
                unnamed.is_empty(),
                "{step:?} has unnamed buttons: {unnamed:?}"
            );
        }
    }

    #[gpui::test]
    fn tab_focuses_the_welcomes_first_button_for_a_screen_reader(cx: &mut TestAppContext) {
        use gpui::accesskit::Role;
        cx.update(woven_primitives::init);
        let (view, _, cx) = open(cx, HostOs::Linux);
        cx.simulate_a11y_activation();
        cx.update(|window, cx| window.focus(&view.read(cx).focus_handle(cx), cx));
        cx.run_until_parked();
        let focused = |cx: &mut VisualTestContext| {
            let tree = cx.a11y_tree().expect("GPUI built a tree");
            let node = (tree.nodes.iter()).find(|(id, _)| *id == tree.focus);
            node.map(|(_, node)| (node.role(), node.label().unwrap_or("").to_owned()))
        };
        assert_eq!(
            focused(cx),
            Some((Role::Dialog, "The web, without the noise.".into()))
        );
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        assert_eq!(focused(cx), Some((Role::Button, "Get started".into())));
    }

    #[gpui::test]
    fn every_step_draws_in_both_themes_with_its_own_words(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx, HostOs::MacOs);
        let words = drawn(&view, cx);
        for expected in [
            "Get started",
            "Start locally. You can set up sync later in Settings → Devices.",
            "Open source (GPL-3.0)",
            "woven 0.4.1",
            "woven",
            "01 / 07",
            "The browser disappears when you read.",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        for appearance in [Appearance::Light, Appearance::Dark] {
            for step in Step::ALL {
                view.update(cx, |view, cx| {
                    view.act(OnboardingAction::Appearance(appearance), cx);
                    view.act(OnboardingAction::Step(step), cx);
                });
                let words = drawn(&view, cx);
                assert!(has(&words, step.title()), "{step:?}");
                assert!(has(&words, &step.count()), "{step:?}");
            }
        }
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Browser), cx)
        });
        let words = drawn(&view, cx);
        assert!(
            has(&words, "Arc isn't here"),
            "no import from a missing browser"
        );
        assert!(has(&words, "Not on this machine"));
        assert!(!has(&words, "~1.2s"));
        assert!(!SEED_FAVORITES.iter().any(|seed| has(&words, seed)));
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.detected = vec![
                    detected(Browser::Ilo, &["Default"]),
                    detected(Browser::Arc, &["Personal", "Work"]),
                ];
                state.browser = Browser::Arc;
            })
        });
        let words = drawn(&view, cx);
        for expected in [
            "Import from Arc",
            "WHAT COMES OVER FROM ARC",
            "Bookmarks",
            "READY TO IMPORT · 2 PROFILES",
            "Local import only · Arc stays untouched",
            "~1.2s",
            "Your Spaces and tabs arrive here",
            "ilo",
            "1 profile",
            "Skip",
            "Back",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        assert!(!has(&words, SEED_TABS[1]));
        assert!(!SEED_FAVORITES.iter().any(|seed| has(&words, seed)));
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Import(Browser::Arc), cx)
        });
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                run(state, IMPORT_TIME);
                state.bring(Brought {
                    spaces: vec![BroughtSpace {
                        name: "Lab".into(),
                        pins: 1,
                        tabs: 2,
                    }],
                    favorites: vec!["Docs".into()],
                    tabs: vec!["Notes".into(), SEED_TABS[1].into()],
                    note: None,
                });
            })
        });
        let words = drawn(&view, cx);
        for expected in [
            SEED_TABS[1],
            "Continue",
            "FAVORITES TO CARRY OVER",
            "Docs",
            "IMPORTED · 1 SPACE",
            "1 pin · 2 tabs",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Material), cx)
        });
        let words = drawn(&view, cx);
        for expected in [
            "Built to stay fast and stay yours.",
            "Native Rust UI + Chromium",
            "FIRST SPACE",
            "Address pill",
            "Compact",
            "Expanded",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Agents), cx);
            view.act(OnboardingAction::Connect(Provider::OpenAi), cx);
        });
        let words = drawn(&view, cx);
        assert!(has(&words, "Signing in… finish in the window that opened"));
        assert!(has(&words, "Cancel"));
        assert!(!has(&words, "Signed in with ChatGPT"));
        assert!(!has(&words, "Allow threads in Private windows"));
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| state.linked(Provider::OpenAi, Link::In))
        });
        let words = drawn(&view, cx);
        for expected in [
            "Signed in with ChatGPT",
            "GPT-5.3-Codex",
            "Medium",
            "Ask",
            "Search",
            "Tab",
            "Add a provider…",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Passwords), cx);
        });
        let words = drawn(&view, cx);
        assert!(has(&words, HANDOFF_PILL));
        assert!(has(&words, "Agents get sessions, never passwords."));
        assert!(!has(&words, "Let agents request password autofill"));
        assert!(has(&words, "Install") && has(&words, "Enable"));
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::InstallVault(Vault::OnePassword), cx);
        });
        let words = drawn(&view, cx);
        assert!(!has(&words, "Fill with 1Password"));
        assert!(has(&words, "Opened"));
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Cli), cx)
        });
        let words = drawn(&view, cx);
        for expected in [
            "Prepare MCP config",
            "External access default",
            "Every external action is logged",
            "Developer setup",
            "Browser access",
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        assert_eq!(
            words
                .iter()
                .filter(|w| *w == McpMode::ReadOnly.label())
                .count(),
            3,
            "the segment, the terminal header and the logged chip"
        );
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Woven), cx)
        });
        let words = drawn(&view, cx);
        for expected in [
            "Open Woven",
            "Make woven default",
            "⌘T · ⌘L",
            "Link Peek",
            "Split View",
            "Help improve woven",
            HOME,
        ] {
            assert!(has(&words, expected), "{expected}");
        }
        assert!(!view.read_with(cx, |view, _| view.state().telemetry));
        assert!(
            host.actions
                .borrow()
                .contains(&OnboardingAction::Import(Browser::Arc))
        );
    }

    #[gpui::test]
    fn the_model_menu_opens_and_picks(cx: &mut TestAppContext) {
        let (view, _, cx) = open(cx, HostOs::MacOs);
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Agents), cx);
            view.update_state(cx, |state| state.linked(Provider::Anthropic, Link::In));
        });
        let haiku = |words: Vec<String>| words.iter().filter(|w| *w == "Claude Haiku 5.5").count();
        assert_eq!(haiku(drawn(&view, cx)), 1, "only the stage menu lists it");
        view.update(cx, |view, cx| {
            view.model_menu = true;
            cx.notify();
        });
        assert_eq!(haiku(drawn(&view, cx)), 2, "the rail menu lists it too");
    }

    #[gpui::test]
    fn continuing_from_material_names_the_space(cx: &mut TestAppContext) {
        let (view, host, cx) = open(cx, HostOs::Linux);
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Material), cx);
            view.update_state(cx, |state| state.space = "Atelier".into());
            view.continue_from(cx);
        });
        assert_eq!(
            host.actions.borrow()[1..],
            [
                OnboardingAction::NameSpace("Atelier".into()),
                OnboardingAction::Step(Step::Agents)
            ]
        );
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Woven), cx)
        });
        let words = drawn(&view, cx);
        assert!(has(&words, "Open Woven"));
        assert!(has(&words, "Ctrl+T · Ctrl+L"));
        assert!(has(&words, "Shift+Click"));
    }

    fn driven(
        cx: &mut TestAppContext,
        os: HostOs,
        step: Step,
    ) -> (Entity<OnboardingView>, Rc<Recorder>, &mut VisualTestContext) {
        crate::probe::enable();
        cx.update(crate::skin::init);
        let (view, host, cx) = open(cx, os);
        cx.update(|window, _| window.activate_window());
        view.update(cx, |view, cx| view.act(OnboardingAction::Step(step), cx));
        cx.run_until_parked();
        host.actions.take();
        (view, host, cx)
    }

    fn click(cx: &mut VisualTestContext, id: &str) {
        let Some(mark) = crate::probe::find(id) else {
            panic!("no probe mark {id}");
        };
        let (x, y) = mark.center();
        cx.simulate_click(point(px(x), px(y)), Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn segmented_choices_move_with_arrow_keys(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::MacOs, Step::Material);
        click(cx, "woven-onboarding-sidebar-0");
        assert!(
            host.actions.take().is_empty(),
            "the picked segment stays put"
        );
        tap(cx, "right");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Sidebar(SidebarMode::Expanded)]
        );
        tap(cx, "left");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Sidebar(SidebarMode::Compact)]
        );
        click(cx, "woven-onboarding-appearance-2");
        tap(cx, "left");
        assert_eq!(
            host.actions.take(),
            [
                OnboardingAction::Appearance(Appearance::Dark),
                OnboardingAction::Appearance(Appearance::Light)
            ]
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.state().appearance),
            Appearance::Light
        );
    }

    #[gpui::test]
    fn switches_and_favorites_flip_once_by_pointer_and_by_space(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::MacOs, Step::Woven);
        click(cx, "woven-onboarding-telemetry-switch");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Telemetry(true)],
            "the row under the switch did not flip it back"
        );
        tap(cx, "space");
        assert_eq!(host.actions.take(), [OnboardingAction::Telemetry(false)]);
        view.update(cx, |view, cx| {
            view.act(OnboardingAction::Step(Step::Browser), cx);
            view.update_state(cx, |state| {
                state.detected = vec![detected(Browser::Arc, &["Default"])];
                state.import = ImportPhase::Done;
                state.bring(Brought {
                    favorites: SEED_FAVORITES.map(String::from).to_vec(),
                    ..Brought::default()
                });
            });
        });
        cx.run_until_parked();
        host.actions.take();
        click(cx, "woven-onboarding-favorite-1");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::KeepFavorite(1, false)]
        );
        tap(cx, "space");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::KeepFavorite(1, true)]
        );
        assert_eq!(
            view.read_with(cx, |view, _| view.state().kept_favorites().len()),
            SEED_FAVORITES.len()
        );
    }

    #[gpui::test]
    fn migrated_buttons_keep_their_probe_marks_and_keys(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::MacOs, Step::Browser);
        click(cx, "woven-onboarding-import");
        assert!(host.actions.take().is_empty(), "Arc isn't here yet");
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| {
                state.detected = vec![detected(Browser::Arc, &["Default"])]
            })
        });
        cx.run_until_parked();
        for id in [
            "woven-onboarding-back",
            "woven-onboarding-skip",
            "woven-onboarding-import",
        ] {
            let Some(mark) = crate::probe::find(id) else {
                panic!("no probe mark {id}");
            };
            assert_eq!(mark.label.as_ref(), id);
            assert_eq!(
                mark.bounds.size.height,
                px(BUTTON - 2.),
                "{id}: the mark fills the face inside its hairline border, as before"
            );
        }
        click(cx, "woven-onboarding-import");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Import(Browser::Arc)]
        );
    }

    #[gpui::test]
    fn provider_rows_answer_enter_and_space_like_a_click(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::MacOs, Step::Agents);
        assert!(
            crate::probe::find("woven-onboarding-sign-in-0").is_none(),
            "no provider row before one is added"
        );
        assert!(crate::probe::find("woven-onboarding-add-provider-0").is_none());
        click(cx, "woven-onboarding-add-provider");
        for at in 0..3 {
            let id = format!("woven-onboarding-add-provider-{at}");
            assert!(crate::probe::find(&id).is_some(), "the picker offers {id}");
        }
        click(cx, "woven-onboarding-add-provider-1");
        assert_eq!(
            host.actions.take(),
            [
                OnboardingAction::AddProvider,
                OnboardingAction::Connect(Provider::OpenAi)
            ]
        );
        assert!(crate::probe::find("woven-onboarding-add-provider-1").is_none());
        click(cx, "woven-onboarding-sign-in-1");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::CancelSignIn(Provider::OpenAi)],
            "the same face cancels while signing in"
        );
        view.update(cx, |view, cx| {
            view.update_state(cx, |state| state.linked(Provider::OpenAi, Link::In))
        });
        cx.run_until_parked();
        click(cx, "woven-onboarding-effort");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Effort(Effort::High)]
        );
        tap(cx, "enter");
        tap(cx, "space");
        assert_eq!(
            host.actions.take(),
            [
                OnboardingAction::Effort(Effort::Low),
                OnboardingAction::Effort(Effort::Medium)
            ]
        );
    }

    #[gpui::test]
    fn installing_a_vault_also_picks_its_card(cx: &mut TestAppContext) {
        let (view, host, cx) = driven(cx, HostOs::Linux, Step::Passwords);
        click(cx, "woven-onboarding-vault-install-1");
        assert_eq!(
            host.actions.take(),
            [
                OnboardingAction::InstallVault(Vault::Bitwarden),
                OnboardingAction::Vault(Vault::Bitwarden)
            ]
        );
        tap(cx, "down");
        assert_eq!(
            host.actions.take(),
            [OnboardingAction::Vault(Vault::KeePassXc)]
        );
        let state = view.read_with(cx, |view, _| view.state().clone());
        assert_eq!(
            (state.vault, state.opened_vaults),
            (Vault::KeePassXc, vec![Vault::Bitwarden])
        );
    }
}
