use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, BoxShadow, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, Render, ScrollEvent, SharedString, Stateful,
    Window, div, point, prelude::*, px, rgba,
};
use woven_text_input::TextInput;

use crate::cell::line;
use crate::field::{ComposerState, Effort, ModelChoice, Pill, placeholder_ink};
use crate::glass;
use crate::handoff::{Handoff, Move, Phase};
use crate::icon::{Icon, icon};
use crate::layout::Rect;
use crate::model::{AgentState, AgentSummary, Ask, SurfaceStyle, Tier};
use crate::tokens::{DARK, Theme};
use crate::view::theme_of;

pub const INSET: f32 = 10.;
pub const STAGE_RADIUS: f32 = 20.;
pub const HEADER: f32 = 48.;
pub const COLUMN: f32 = 600.;
pub const COLUMN_PAD: f32 = 24.;
pub const MIN_CONVERSATION: f32 = 360.;
pub const TRAY: f32 = 296.;
pub const MIN_TRAY: f32 = 220.;
pub const MAX_TRAY: f32 = 540.;
pub const SIDE_CHAT: f32 = 356.;
pub const MIN_SITE: f32 = 320.;
pub const TILE_ASPECT: f32 = 0.625;
pub const TILE_RADIUS: f32 = 12.;
pub const TILE_GAP: f32 = 12.;
pub const PIP_BAR: f32 = 26.;
pub const SPLITTER: f32 = 11.;
pub const GRIP: f32 = 38.;
pub const GRIP_WIDTH: f32 = 4.;
pub const DRAG_GRIP: f32 = 24.;
pub const HINT_TOP: f32 = 54.;
pub const STRIP: f32 = 42.;
pub const DOCK_RADIUS: f32 = 15.;
pub const ACTION: f32 = 28.;
pub const SEND: f32 = 28.;
pub const BAR_BUTTON: f32 = 26.;

pub const HAND_BACK: &str = "Hand back ↩";
pub const ALL_TILES: &str = "All tiles";
pub const VAULT: &str = "Passwords stay sealed in your vault in every mode.";
pub const ACCESS_MODE: &str = "ACCESS MODE";
pub const SAVED_LOGINS: &str = "Saved logins";
pub const ALL_MODELS: &str = "MODEL (ALL PROVIDERS)";
pub const REPLY: &str = "Reply, @ for context…";
pub const STEER: &str = "Reply or steer…";
pub const INSTEAD: &str = "Or type feedback instead of approving…";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    You,
    Agent,
    Trace,
    Live,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub from: Speaker,
    pub text: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    pub tab: u64,
    pub title: Arc<str>,
    pub host: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenTab {
    pub tab: u64,
    pub title: Arc<str>,
    pub cue: Arc<str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thread {
    pub agent: AgentSummary,
    pub title: Arc<str>,
    pub stamp: Arc<str>,
    pub running: Option<u64>,
    pub took: Option<u64>,
    pub site: Arc<str>,
    pub guard_at: Option<std::time::Instant>,
    pub allow_site: bool,
    pub space: Arc<str>,
    pub open_tabs: Vec<OpenTab>,
    pub messages: Vec<Message>,
    pub tiles: Vec<Tile>,
    pub saved_logins: bool,
    pub document_bound_sign_in: bool,
    pub speed: Option<Arc<str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Approve,
    AlwaysOnSite,
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Context,
    Access,
    Model,
    Effort,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ThreadAction {
    Send {
        prompt: String,
        model: ModelChoice,
        effort: Effort,
        tier: Tier,
    },
    Tile(u64, Move),
    Verdict(Verdict, Option<std::time::Instant>),
    SavedLogins(bool),
    CollapseSidebar(bool),
    Stop,
    Close,
}

pub trait ThreadHost {
    fn thread(&self, agent: &str, action: ThreadAction, cx: &mut App);

    fn submit(&self, agent: &str, send: ThreadAction, cx: &mut App) -> Result<(), &'static str> {
        self.thread(agent, send, cx);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileFocusState {
    Overview,
    WatchingLive { tab_id: u64 },
    InteractingPaused { tab_id: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub canvas: u32,
    pub stage: u32,
    pub user: u32,
    pub composer: u32,
    pub composer_line: u32,
    pub dock: u32,
    pub dock_line: u32,
    pub dock_shadow: u32,
    pub ok: u32,
    pub thumb: u32,
    pub kbd: u32,
}

pub const DARK_PALETTE: Palette = Palette {
    canvas: 0x0B0D12FF,
    stage: 0x111319FF,
    user: 0xFFFFFF13,
    composer: 0xFFFFFF0A,
    composer_line: 0xFFFFFF1C,
    dock: 0xFFFFFF0B,
    dock_line: 0xFFFFFF21,
    dock_shadow: 0x0000005C,
    ok: 0x34D399FF,
    thumb: 0xFFFFFF26,
    kbd: 0x00000024,
};

pub const LIGHT_PALETTE: Palette = Palette {
    canvas: 0xEEF1F6FF,
    stage: 0xFFFFFFFF,
    user: 0xF1F3F7FF,
    composer: 0xFFFFFFFF,
    composer_line: 0x0F172A21,
    dock: 0xFAFBFDFF,
    dock_line: 0x0F172A1F,
    dock_shadow: 0x0F172A14,
    ok: 0x059669FF,
    thumb: 0x0F172A29,
    kbd: 0x0F172A14,
};

pub fn palette(theme: &Theme) -> &'static Palette {
    match theme.ink == DARK.ink {
        true => &DARK_PALETTE,
        false => &LIGHT_PALETTE,
    }
}

const SITE: u32 = 0xFFFFFFFF;
const SITE_INK: u32 = 0x0F172AFF;
const SITE_INK2: u32 = 0x334155FF;
const SITE_INK3: u32 = 0x64748BFF;
const STRIP_BG: u32 = 0xF6F8FBFF;
const STRIP_LINE: u32 = 0xE2E8F0FF;
const STRIP_FILL: u32 = 0x0F172A0F;
const PIP_BAR_BG: u32 = 0xE2E5EBFF;
const PIP_INK: u32 = 0x1E293BFF;
const PIP_LINE: u32 = 0x0F172A1F;
const PIP_RING: u32 = 0x0F172A2E;
const TAKE_OVER: u32 = 0x0F172ADB;
const SEAM: u32 = 0x6366F1BF;
const DRAG_BG: u32 = 0x1F2430FF;
const DRAG_LINE: u32 = 0x818CF8D9;
const DRAG_INK: u32 = 0xE0E7FFFF;
const HINT_BG: u32 = 0x181B24F5;
const HINT_LINE: u32 = 0xFFFFFF26;
const HINT_INK: u32 = 0xE2E8F0FF;
const POP_BG: u32 = 0x1A1D24F7;
const POP_LINE: u32 = 0xFFFFFF26;
const POP_ON: u32 = 0xFFFFFF1A;
const POP_INK: u32 = 0xF3F4F6FF;
const POP_INK2: u32 = 0xF3F4F6C2;
const POP_INK3: u32 = 0xF3F4F675;
const POP_HAIR: u32 = 0xFFFFFF14;
const CLAUDE: u32 = 0xD97757FF;
const OPENAI: u32 = 0x10A37FFF;
const FAVICONS: [u32; 6] = [
    0x5E6AD2FF, 0x18181BFF, 0x2563EBFF, 0x0F766EFF, 0xEA580CFF, 0x0F172AFF,
];

pub fn stage(width: f32, height: f32) -> Rect {
    Rect {
        x: INSET,
        y: INSET,
        width: (width - 2. * INSET).max(0.),
        height: (height - 2. * INSET).max(0.),
    }
}

pub fn tray_width(wanted: f32, width: f32) -> f32 {
    wanted
        .clamp(MIN_TRAY, MAX_TRAY)
        .min((width - MIN_CONVERSATION - SPLITTER).max(0.))
}

pub fn overview(width: f32, height: f32, tray: f32) -> (Rect, Rect) {
    let tray = tray_width(tray, width);
    let chat = Rect {
        x: 0.,
        y: 0.,
        width: width - tray,
        height,
    };
    let tiles = Rect {
        x: chat.right(),
        y: 0.,
        width: tray,
        height,
    };
    (chat, tiles)
}

pub fn focus(width: f32, height: f32) -> (Rect, Rect) {
    let chat_width = SIDE_CHAT.min((width - 3. * INSET - MIN_SITE).max(0.));
    let chat = Rect {
        x: INSET,
        y: INSET,
        width: chat_width,
        height: (height - 2. * INSET).max(0.),
    };
    let site = Rect {
        x: chat.right() + INSET,
        y: INSET,
        width: (width - chat.right() - 2. * INSET).max(0.),
        height: chat.height,
    };
    (chat, site)
}

pub fn docked_width() -> f32 {
    SIDE_CHAT + 2. * INSET
}

pub fn live_tiles(count: usize, needing: usize) -> String {
    let tiles = match count {
        1 => "1 live tile".to_string(),
        count => format!("{count} live tiles"),
    };
    match needing {
        0 => tiles,
        needing => format!("{tiles} · {needing} needs you"),
    }
}

pub fn tile_height(tray: f32) -> f32 {
    (tray - 28.) * TILE_ASPECT
}

pub fn short_time(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        _ => format!("{}h", seconds / 3600),
    }
}

pub fn working_for(seconds: u64) -> String {
    format!("Working for {} ⌄", short_time(seconds))
}

pub fn completed(took: Option<u64>, sites: usize) -> String {
    let mut words = match took {
        Some(took) => format!("Completed in {}", short_time(took)),
        None => "Completed".to_string(),
    };
    match sites {
        0 => {}
        1 => words.push_str(" · 1 site"),
        sites => words.push_str(&format!(" · {sites} sites")),
    }
    words.push_str(" ⌄");
    words
}

pub fn resize_hint(width: f32) -> String {
    format!("Drag to resize · {} px", width.round() as i64)
}

pub fn sites(tiles: &[Tile]) -> Vec<Arc<str>> {
    let mut hosts: Vec<Arc<str>> = Vec::new();
    for tile in tiles {
        if !tile.host.is_empty() && !hosts.contains(&tile.host) {
            hosts.push(tile.host.clone());
        }
    }
    hosts
}

pub fn site_name(host: &str) -> String {
    let bare = host.strip_prefix("www.").unwrap_or(host);
    let first = bare.split('.').next().unwrap_or(bare);
    let mut chars = first.chars();
    (chars.next())
        .map(|letter| letter.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub fn headline(line: &str) -> String {
    let cut = [", then ", ". "]
        .iter()
        .filter_map(|mark| line.find(mark))
        .min()
        .unwrap_or(line.len());
    line[..cut].trim_end_matches('.').trim().to_string()
}

pub fn asked(line: &str) -> (String, String) {
    match line.find(". ") {
        Some(cut) => (
            format!("{}?", line[..cut].trim()),
            line[cut + 2..].trim().to_string(),
        ),
        None => (line.trim().trim_end_matches('.').to_string(), String::new()),
    }
}

pub fn mode(tier: Tier) -> &'static str {
    tier.mode()
}

pub fn effort_label(effort: Effort) -> &'static str {
    effort.label()
}

pub fn provider_ink(provider: &str) -> u32 {
    let provider = provider.to_ascii_lowercase();
    match () {
        _ if provider.contains("claude") || provider.contains("anthropic") => CLAUDE,
        _ if provider.contains("codex") || provider.contains("openai") => OPENAI,
        _ => 0x64748BFF,
    }
}

pub fn favicon_ink(host: &str) -> u32 {
    let sum = host.bytes().fold(0usize, |sum, byte| sum + byte as usize);
    FAVICONS[sum % FAVICONS.len()]
}

pub fn initial(text: &str) -> String {
    let bare = text.strip_prefix("www.").unwrap_or(text);
    (bare.chars().find(|letter| letter.is_alphanumeric()))
        .map(|letter| letter.to_uppercase().collect())
        .unwrap_or_default()
}

pub fn words(text: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for word in text.split_whitespace() {
        let chip = word.len() > 1 && word.starts_with('@');
        match out.last_mut() {
            Some((last, false)) if !chip => {
                last.push(' ');
                last.push_str(word);
            }
            _ => out.push((word.to_string(), chip)),
        }
    }
    out
}

pub fn mention(typed: &str, title: &str) -> String {
    let head = typed.trim_end();
    let head = head.strip_suffix('@').unwrap_or(head).trim_end();
    match head.is_empty() {
        true => format!("@{title} "),
        false => format!("{head} @{title} "),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Primary,
    Plain,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Review(Option<Verdict>),
    Verdict(Verdict),
    Handoff(Move),
    HandBack,
    Stop,
}

struct DockAction {
    label: String,
    kbd: Option<&'static str>,
    look: Look,
    act: Act,
    right: bool,
}

struct Dock {
    title: String,
    site: String,
    desc: String,
    preview: String,
    actions: Vec<DockAction>,
}

pub struct ThreadWorkspace {
    host: Rc<dyn ThreadHost>,
    thread: Thread,
    handoff: Option<Handoff>,
    yours: Vec<u64>,
    focused: Option<u64>,
    tray: f32,
    tray_shown: Option<bool>,
    traces: bool,
    resizing: bool,
    docked: bool,
    pressed: Option<(f32, f32)>,
    reviewing: Option<Verdict>,
    menu: Option<Menu>,
    hint: &'static str,
    input: Entity<TextInput>,
    composer: ComposerState,
    current: crate::field::Composer,
    pending_send: Option<ThreadAction>,
    notice: Option<&'static str>,
    surface: SurfaceStyle,
    focus_handle: FocusHandle,
}

impl ThreadWorkspace {
    pub fn new(
        host: Rc<dyn ThreadHost>,
        thread: Thread,
        composer: ComposerState,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(REPLY, cx).multi_line(4));
        cx.observe(&input, |view: &mut Self, _, cx| {
            if view.pending_send.is_some() && view.draft(cx) != view.pending_send {
                view.pending_send = None;
                view.notice = Some("Your draft changed. Review it again before sending.");
                cx.notify();
            }
        })
        .detach();
        let handoff = Handoff::follow(None, std::slice::from_ref(&thread.agent));
        Self {
            host,
            thread,
            handoff,
            yours: Vec::new(),
            focused: None,
            tray: TRAY,
            tray_shown: None,
            traces: true,
            resizing: false,
            docked: false,
            pressed: None,
            reviewing: None,
            menu: None,
            hint: REPLY,
            input,
            current: composer.composer,
            pending_send: None,
            notice: None,
            composer,
            surface: SurfaceStyle::default(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn thread(&self) -> &Thread {
        &self.thread
    }

    pub fn handoff(&self) -> Option<&Handoff> {
        self.handoff.as_ref()
    }

    pub fn yours(&self) -> &[u64] {
        &self.yours
    }

    pub fn input(&self) -> &Entity<TextInput> {
        &self.input
    }

    pub fn tray(&self) -> f32 {
        self.tray
    }

    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }

    pub fn docked(&self) -> bool {
        self.docked
    }

    pub fn resizing(&self) -> bool {
        self.resizing
    }

    pub fn done(&self) -> bool {
        self.thread.agent.state == AgentState::Idle
    }

    pub fn tray_shown(&self) -> bool {
        !self.thread.tiles.is_empty() && self.tray_shown.unwrap_or(!self.done())
    }

    pub fn focus_state(&self) -> TileFocusState {
        match self.focused {
            None => TileFocusState::Overview,
            Some(tab_id) if self.yours.contains(&tab_id) => {
                TileFocusState::InteractingPaused { tab_id }
            }
            Some(tab_id) => TileFocusState::WatchingLive { tab_id },
        }
    }

    pub fn guard(&self) -> Option<&Ask> {
        self.thread.agent.ask.as_ref()
    }

    fn asked_handoff(&self) -> Option<&Handoff> {
        (self.handoff.as_ref()).filter(|handoff| handoff.phase == Phase::Asked)
    }

    fn needing(&self) -> usize {
        let handing = self.handoff.as_ref().map(|handoff| handoff.tab);
        (self.thread.tiles.iter())
            .filter(|tile| handing == Some(tile.tab))
            .count()
            .max(usize::from(
                self.guard().is_some() && !self.thread.tiles.is_empty(),
            ))
    }

    pub fn placeholder(&self) -> &'static str {
        match () {
            _ if self.guard().is_some() || self.asked_handoff().is_some() => INSTEAD,
            _ if self.focused.is_some() => STEER,
            _ => REPLY,
        }
    }

    pub fn set_composer(&mut self, mut live: ComposerState, cx: &mut Context<Self>) {
        self.pending_send = None;
        self.menu = None;
        self.current = live.composer;
        if !self.input.read(cx).text().is_empty() {
            let previous = self.composer.model();
            if let Some(at) = live
                .models
                .iter()
                .position(|choice| Some(choice) == previous)
            {
                live.composer.model = at;
                live.composer.effort = self.composer.composer.effort;
                live.reconcile_effort();
                live.composer.tier = live.composer.tier.min(self.composer.composer.tier);
            } else {
                live.composer.model = live.models.len();
                live.composer.effort = Effort::Auto;
                self.notice = Some("This model changed. Choose a model before sending.");
            }
        }
        self.composer = live;
        cx.notify();
    }

    pub fn set_thread(&mut self, thread: Thread, surface: SurfaceStyle, cx: &mut Context<Self>) {
        if self.thread.speed != thread.speed || self.thread.agent.id != thread.agent.id {
            self.pending_send = None;
        }
        if self.thread.guard_at != thread.guard_at
            || self.thread.agent.ask != thread.agent.ask
            || self.thread.agent.id != thread.agent.id
            || self.thread.site != thread.site
        {
            self.reviewing = None;
        }
        self.handoff = Handoff::follow(self.handoff.take(), std::slice::from_ref(&thread.agent));
        let tabs: Vec<u64> = thread.tiles.iter().map(|tile| tile.tab).collect();
        self.yours.retain(|tab| tabs.contains(tab));
        let finished = thread.agent.state == AgentState::Idle && !self.done();
        self.thread = thread;
        self.surface = surface;
        if finished {
            self.tray_shown = None;
        }
        if self.focused.is_some_and(|tab| !tabs.contains(&tab)) {
            self.leave_focus(cx);
        }
        cx.notify();
    }

    pub fn set_docked(&mut self, docked: bool, cx: &mut Context<Self>) {
        if self.docked != docked {
            self.docked = docked;
            cx.notify();
        }
    }

    fn tell(&self, action: ThreadAction, cx: &mut Context<Self>) {
        self.host.thread(&self.thread.agent.id, action, cx);
    }

    pub fn tile(&mut self, tab: u64, step: Move, cx: &mut Context<Self>) {
        match step {
            Move::StepIn if !self.yours.contains(&tab) => self.yours.push(tab),
            Move::HandBack => self.yours.retain(|yours| *yours != tab),
            Move::StepIn => {}
            Move::Stop => return self.stop(cx),
        }
        if let Some(handoff) = self.handoff.as_ref().filter(|handoff| handoff.tab == tab) {
            self.handoff = Some(handoff.step(step));
        }
        self.tell(ThreadAction::Tile(tab, step), cx);
        cx.notify();
    }

    pub fn handoff_move(&mut self, step: Move, cx: &mut Context<Self>) {
        if let Some(handoff) = self.handoff.clone() {
            if step == Move::StepIn {
                self.focus_tile(handoff.tab, cx);
            }
            self.tile(handoff.tab, step, cx);
        }
    }

    pub fn focus_tile(&mut self, tab: u64, cx: &mut Context<Self>) {
        if !self.thread.tiles.iter().any(|tile| tile.tab == tab) || self.focused == Some(tab) {
            return;
        }
        self.menu = None;
        if self.focused.replace(tab).is_none() {
            self.tell(ThreadAction::CollapseSidebar(true), cx);
        }
        cx.notify();
    }

    pub fn page_input(&mut self, cx: &mut Context<Self>) {
        if let TileFocusState::WatchingLive { tab_id } = self.focus_state() {
            self.tile(tab_id, Move::StepIn, cx);
        }
    }

    pub fn page_press(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        if matches!(self.focus_state(), TileFocusState::WatchingLive { .. }) {
            self.pressed = Some(at);
        }
        self.page_input(cx);
    }

    pub fn take_press(&mut self) -> Option<(f32, f32)> {
        self.pressed.take()
    }

    pub fn hand_back(&mut self, cx: &mut Context<Self>) {
        if let TileFocusState::InteractingPaused { tab_id } = self.focus_state() {
            self.tile(tab_id, Move::HandBack, cx);
        }
    }

    pub fn leave_focus(&mut self, cx: &mut Context<Self>) {
        if self.focused.take().is_some() {
            self.tell(ThreadAction::CollapseSidebar(false), cx);
            cx.notify();
        }
    }

    pub fn verdict(&mut self, verdict: Verdict, cx: &mut Context<Self>) {
        if self.guard().is_some()
            && (verdict == Verdict::Deny || self.reviewing == Some(verdict))
            && (verdict != Verdict::AlwaysOnSite || self.thread.allow_site)
        {
            self.reviewing = None;
            self.tell(ThreadAction::Verdict(verdict, self.thread.guard_at), cx);
            cx.notify();
        }
    }

    pub fn toggle_tray(&mut self, cx: &mut Context<Self>) {
        self.tray_shown = Some(!self.tray_shown());
        cx.notify();
    }

    pub fn toggle_traces(&mut self, cx: &mut Context<Self>) {
        self.traces = !self.traces;
        cx.notify();
    }

    pub fn traces(&self) -> bool {
        self.traces
    }

    pub fn open_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.pending_send = None;
        self.menu = match self.menu == Some(menu) {
            true => None,
            false => Some(menu),
        };
        cx.notify();
    }

    pub fn drag_tray(&mut self, x: f32, width: f32, cx: &mut Context<Self>) {
        let stage = stage(width, 0.);
        self.tray = tray_width(stage.right() - x, stage.width);
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.yours.clear();
        self.tell(ThreadAction::Stop, cx);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.leave_focus(cx);
        self.tell(ThreadAction::Close, cx);
    }

    fn draft(&self, cx: &App) -> Option<ThreadAction> {
        let prompt = self.input.read(cx).text().trim().to_owned();
        if prompt.is_empty() || self.input.read(cx).composing() {
            return None;
        }
        Some(ThreadAction::Send {
            prompt,
            model: self.composer.model()?.clone(),
            effort: self.composer.composer.effort,
            tier: self.composer.composer.tier,
        })
    }

    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(send) = self.draft(cx) else { return };
        let chosen = self.composer.composer;
        if chosen.model != self.current.model || chosen.tier > self.current.tier {
            self.menu = None;
            self.pending_send = Some(send);
            self.notice = None;
            cx.notify();
            return;
        }
        self.deliver(send, window, cx);
    }

    fn deliver(&mut self, send: ThreadAction, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_send = None;
        if self.draft(cx).as_ref() != Some(&send) {
            self.notice = Some("Your draft changed. Review it again before sending.");
        } else if let Err(why) = self.host.submit(&self.thread.agent.id, send, cx) {
            self.notice = Some(why);
        } else {
            self.notice = None;
            self.input
                .update(cx, |input, cx| input.reset("".into(), window, cx));
        }
        cx.notify();
    }

    pub fn choose(&mut self, pill: Pill, at: usize, cx: &mut Context<Self>) {
        self.composer.choose(pill, at);
        self.pending_send = None;
        self.notice = None;
        self.menu = None;
        cx.notify();
    }

    pub fn mention(&mut self, title: &str, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).text().to_string();
        let text = mention(&typed, title);
        self.input
            .update(cx, |input, cx| input.reset(text.into(), window, cx));
        self.menu = None;
        cx.notify();
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = self.input.read(cx).text().trim().is_empty();
        let paused = matches!(self.focus_state(), TileFocusState::InteractingPaused { .. });
        match () {
            _ if empty && self.guard().is_some() => {}
            _ if empty && self.asked_handoff().is_some() => self.handoff_move(Move::StepIn, cx),
            _ if empty && paused => self.hand_back(cx),
            _ => self.send(window, cx),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if self.input.read(cx).composing() {
            return;
        }
        match (keys.key.as_str(), keys.modifiers.shift) {
            ("enter", false) => self.enter(window, cx),
            ("escape", _) if self.menu.is_some() => {
                self.menu = None;
                cx.notify();
            }
            ("escape", _) if self.pending_send.is_some() => {
                self.pending_send = None;
                cx.notify();
            }
            ("escape", _) if self.focused.is_some() => self.leave_focus(cx),
            ("escape", _) if self.reviewing.is_some() => self.act(Act::Review(None), cx),
            ("escape", _) if self.guard().is_some() => self.verdict(Verdict::Deny, cx),
            ("escape", _) => self.close(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        match act {
            Act::Review(review) => {
                self.reviewing = review;
                cx.notify();
            }
            Act::Verdict(verdict) => self.verdict(verdict, cx),
            Act::Handoff(step) => self.handoff_move(step, cx),
            Act::HandBack => self.hand_back(cx),
            Act::Stop => self.stop(cx),
        }
    }

    fn header(
        &self,
        theme: &'static Theme,
        side: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let title = match self.thread.title.is_empty() {
            true => self.thread.agent.name.to_string(),
            false => self.thread.title.to_string(),
        };
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(title.clone()));
        let reopen = (!side && !self.tray_shown() && !self.thread.tiles.is_empty()).then(|| {
            square("woven-thread-tiles", theme, Icon::Split, "Show live tiles")
                .on_click(cx.listener(|view, _, _, cx| view.toggle_tray(cx)))
        });
        let esc = side.then(|| {
            div()
                .id("woven-thread-esc")
                .cursor_pointer()
                .child(kbd(theme, "Esc", theme.fill2, theme.ink3, 6., 3.))
                .on_click(cx.listener(|view, _, _, cx| view.leave_focus(cx)))
        });
        div()
            .flex_none()
            .h(px(HEADER))
            .px(px(if side { 14. } else { 18. }))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(icon(Icon::Ask, 13., theme.ink2))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(if side { 13. } else { 13.5 }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(theme.ink))
                            .child(SharedString::from(title)),
                    ),
            )
            .children(reopen)
            .children(esc)
    }

    fn summary(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let agent = &self.thread.agent;
        let (words, color) = match agent.state {
            AgentState::Idle => (
                completed(self.thread.took, sites(&self.thread.tiles).len()),
                palette(theme).ok,
            ),
            _ => (working_for(self.thread.running?), theme.ink3),
        };
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(words.clone()));
        Some(
            div()
                .id("woven-thread-summary")
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(color))
                .when(agent.state != AgentState::Idle, |row| {
                    row.child(status_dot(theme.ink3, 5.5))
                })
                .child(SharedString::from(words))
                .on_click(cx.listener(|view, _, _, cx| view.toggle_traces(cx))),
        )
    }

    fn cites(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Option<Div> {
        if !self.done() || self.thread.tiles.is_empty() {
            return None;
        }
        let chips = sites(&self.thread.tiles)
            .into_iter()
            .enumerate()
            .map(|(at, host)| {
                let tab = (self.thread.tiles.iter())
                    .find(|tile| tile.host == host)
                    .map(|tile| tile.tab)
                    .unwrap_or_default();
                #[cfg(test)]
                crate::button::BUILT.with_borrow_mut(|built| built.push(host.to_string()));
                div()
                    .id(("woven-thread-cite", at))
                    .flex_none()
                    .h(px(22.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(7.))
                    .bg(rgba(theme.fill))
                    .shadow(vec![line(theme.hair)])
                    .cursor_pointer()
                    .hover(|chip| chip.bg(rgba(theme.fill2)))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(theme.ink2))
                    .child(favicon(&host, 12.))
                    .child(SharedString::from(host.to_string()))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.tray_shown = Some(true);
                        view.focus_tile(tab, cx);
                    }))
            });
        Some(div().flex().flex_wrap().gap(px(6.)).children(chips))
    }

    fn transcript(
        &self,
        theme: &'static Theme,
        side: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = palette(theme);
        let last_you =
            (self.thread.messages.iter()).rposition(|message| message.from == Speaker::You);
        let mut entries: Vec<gpui::AnyElement> = Vec::new();
        if !self.thread.stamp.is_empty() && !side {
            entries.push(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .text_color(rgba(theme.ink3))
                    .child(SharedString::from(self.thread.stamp.to_string()))
                    .into_any_element(),
            );
        }
        let mut summary = self.summary(theme, cx);
        if last_you.is_none()
            && let Some(summary) = summary.take()
        {
            entries.push(summary.into_any_element());
        }
        for (at, message) in self.thread.messages.iter().enumerate() {
            let text = message.text.to_string();
            match message.from {
                Speaker::You => entries.push(
                    div()
                        .w_full()
                        .px(px(15.))
                        .py(px(11.))
                        .rounded(px(14.))
                        .bg(rgba(palette.user))
                        .text_size(px(if side { 12.5 } else { 13. }))
                        .line_height(px(20.))
                        .text_color(rgba(theme.ink))
                        .child(rich(theme, &text))
                        .into_any_element(),
                ),
                Speaker::Agent => entries.push(
                    div()
                        .w_full()
                        .text_size(px(if side { 12.8 } else { 13.2 }))
                        .line_height(px(21.))
                        .text_color(rgba(theme.ink))
                        .child(SharedString::from(text))
                        .into_any_element(),
                ),
                Speaker::Trace if !self.traces => {}
                Speaker::Trace => entries.push(step_row(theme, Some(Icon::Globe), &text, false)),
                Speaker::Live => entries.push(step_row(theme, None, &text, true)),
            }
            if Some(at) == last_you
                && let Some(summary) = summary.take()
            {
                entries.push(summary.into_any_element());
            }
        }
        entries.extend(self.cites(theme, cx).map(IntoElement::into_any_element));
        div()
            .id(match side {
                true => "woven-thread-side-messages",
                false => "woven-thread-messages",
            })
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .pt(px(12.))
            .px(px(if side { 14. } else { COLUMN_PAD }))
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN))
                    .flex()
                    .flex_col()
                    .gap(px(13.))
                    .pb(px(12.))
                    .children(entries),
            )
    }

    fn dock(&self, side: bool) -> Option<Dock> {
        let host_of = |tab: u64| {
            (self.thread.tiles.iter())
                .find(|tile| tile.tab == tab)
                .map(|tile| tile.host.to_string())
                .unwrap_or_default()
        };
        if let Some(ask) = self.guard() {
            let (title, desc) = asked(&ask.line);
            let site = self.thread.site.to_string();
            if let Some(review) = self.reviewing {
                let (title, desc, confirm) = match review {
                    Verdict::AlwaysOnSite if self.thread.allow_site => (
                        format!("Always allow on {site}?"),
                        "Allow this agent to click, type and download on this site across tasks. Sensitive sites and protected actions still have separate checks.".to_owned(),
                        "Always allow".to_owned(),
                    ),
                    Verdict::Approve => (
                        "Change access for this task?".to_owned(),
                        format!("This applies across sites. {}", ask.lift.promise()),
                        format!("Allow {}", ask.lift.label()),
                    ),
                    _ => return None,
                };
                return Some(Dock {
                    title,
                    desc,
                    site,
                    preview: String::new(),
                    actions: vec![
                        DockAction {
                            label: confirm,
                            kbd: None,
                            look: Look::Primary,
                            act: Act::Verdict(review),
                            right: false,
                        },
                        DockAction {
                            label: "Back".into(),
                            kbd: Some("⎋"),
                            look: Look::Plain,
                            act: Act::Review(None),
                            right: true,
                        },
                    ],
                });
            }
            let mut actions = vec![DockAction {
                label: "Review access…".into(),
                kbd: None,
                look: Look::Primary,
                act: Act::Review(Some(Verdict::Approve)),
                right: false,
            }];
            if self.thread.allow_site && !site.is_empty() {
                actions.push(DockAction {
                    label: "Allow site…".into(),
                    kbd: None,
                    look: Look::Plain,
                    act: Act::Review(Some(Verdict::AlwaysOnSite)),
                    right: false,
                });
            }
            actions.push(DockAction {
                label: "Deny".into(),
                kbd: Some("⎋"),
                look: Look::Danger,
                act: Act::Verdict(Verdict::Deny),
                right: true,
            });
            return Some(Dock {
                title,
                site,
                desc,
                preview: String::new(),
                actions,
            });
        }
        if let Some(handoff) = self.asked_handoff() {
            let host = host_of(handoff.tab);
            let line = (self.thread.agent.handover.as_ref())
                .map(|handover| handover.line.to_string())
                .unwrap_or_default();
            let name = site_name(&host);
            let title = match headline(&line) {
                title if title.is_empty() => format!("{} needs you", self.thread.agent.name),
                title => title,
            };
            let desc = match line.trim() == title.trim() {
                true => String::new(),
                false => line,
            };
            return Some(Dock {
                title,
                site: host,
                desc,
                preview: String::new(),
                actions: vec![
                    DockAction {
                        label: match name.is_empty() {
                            true => "Take over".into(),
                            false => format!("Take over {name}"),
                        },
                        kbd: Some("↩"),
                        look: Look::Primary,
                        act: Act::Handoff(Move::StepIn),
                        right: false,
                    },
                    DockAction {
                        label: "Hand back".into(),
                        kbd: None,
                        look: Look::Plain,
                        act: Act::Handoff(Move::HandBack),
                        right: false,
                    },
                    DockAction {
                        label: "Stop".into(),
                        kbd: None,
                        look: Look::Danger,
                        act: Act::Stop,
                        right: true,
                    },
                ],
            });
        }
        let TileFocusState::InteractingPaused { tab_id } = self.focus_state() else {
            return None;
        };
        side.then(|| Dock {
            title: format!("Agent paused on {}", host_of(tab_id)),
            site: "Interacting".into(),
            desc: "Finish up on the page, then hand back so the agent goes on.".into(),
            preview: String::new(),
            actions: vec![
                DockAction {
                    label: "Hand back".into(),
                    kbd: Some("↩"),
                    look: Look::Primary,
                    act: Act::HandBack,
                    right: false,
                },
                DockAction {
                    label: "Stop".into(),
                    kbd: None,
                    look: Look::Danger,
                    act: Act::Stop,
                    right: true,
                },
            ],
        })
    }

    fn dock_view(
        &self,
        theme: &'static Theme,
        dock: Dock,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = palette(theme);
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(dock.title.clone()));
        let mut left: Vec<Stateful<Div>> = Vec::new();
        let mut right: Vec<Stateful<Div>> = Vec::new();
        for (at, action) in dock.actions.into_iter().enumerate() {
            let act = action.act;
            let at_review = (self.thread.guard_at, self.reviewing);
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push(action.label.clone()));
            let (bg, ink, weight) = match action.look {
                Look::Primary => (theme.ink, palette.stage, FontWeight::SEMIBOLD),
                Look::Plain => (theme.fill2, theme.ink, FontWeight::MEDIUM),
                Look::Danger => (theme.fill2, theme.ink2, FontWeight::MEDIUM),
            };
            let dock_id: gpui::ElementId = ("woven-thread-dock", at).into();
            let dock_probe = crate::probe::track_id(&dock_id, action.label.clone());
            let button = div()
                .id(dock_id)
                .relative()
                .children(dock_probe)
                .flex_none()
                .h(px(ACTION))
                .px(px(11.))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded(px(8.))
                .bg(rgba(bg))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(weight)
                .text_color(rgba(ink))
                .whitespace_nowrap()
                .child(SharedString::from(action.label))
                .children((action.kbd).map(|key| kbd(theme, key, palette.kbd, ink, 4., 1.)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if at_review == (view.thread.guard_at, view.reviewing) {
                        view.act(act, cx)
                    }
                }));
            match action.right {
                true => right.push(button),
                false => left.push(button),
            }
        }
        div()
            .flex_none()
            .mb(px(10.))
            .px(px(14.))
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(DOCK_RADIUS))
            .bg(rgba(palette.dock))
            .shadow(vec![
                line(palette.dock_line),
                cast(palette.dock_shadow, 12., 32.),
            ])
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(status_dot(theme.signal, 6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(theme.ink))
                                    .child(SharedString::from(dock.title)),
                            ),
                    )
                    .when(!dock.site.is_empty(), |head| {
                        head.child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .font_family("Menlo")
                                .text_color(rgba(theme.ink3))
                                .child(SharedString::from(dock.site)),
                        )
                    }),
            )
            .when(!dock.desc.is_empty(), |card| {
                card.child(
                    div()
                        .text_size(px(12.3))
                        .line_height(px(18.))
                        .text_color(rgba(theme.ink2))
                        .child(SharedString::from(dock.desc)),
                )
            })
            .when(!dock.preview.is_empty(), |card| {
                card.child(
                    div()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(9.))
                        .bg(rgba(theme.fill))
                        .shadow(vec![line(theme.hair)])
                        .truncate()
                        .font_family("Menlo")
                        .text_size(px(11.5))
                        .text_color(rgba(theme.ink2))
                        .child(SharedString::from(dock.preview)),
                )
            })
            .child(
                div()
                    .pt(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children(left)
                    .child(div().flex_1())
                    .children(right),
            )
    }

    fn bar_button(
        &self,
        id: &'static str,
        theme: &'static Theme,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.menu == Some(menu);
        div()
            .id(id)
            .flex_none()
            .h(px(BAR_BUTTON))
            .px(px(7.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(open, |button| button.bg(rgba(theme.fill2)))
            .hover(|button| button.bg(rgba(theme.fill)))
            .text_size(px(11.8))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(theme.ink2))
            .whitespace_nowrap()
            .on_click(cx.listener(move |view, _, _, cx| view.open_menu(menu, cx)))
    }

    fn send_review(&self, theme: &'static Theme, send: &ThreadAction, cx: &Context<Self>) -> Div {
        use crate::button::{Weight, button};
        let ThreadAction::Send { model, tier, .. } = send else {
            return div();
        };
        let change = self.composer.composer.model != self.current.model;
        let increase = *tier > self.current.tier;
        let approved = send.clone();
        let same = self.draft(cx).as_ref() == Some(send);
        div().flex().flex_col().gap(px(6.)).text_size(px(12.)).text_color(rgba(theme.ink))
            .when(change, |d|d.child(format!("Switch to {} and send? This model may receive earlier messages, shared pages and tool results.",model.label)))
            .when(increase, |d|d.child(format!("Allow {} for this task? {}",tier.mode(),tier.promise())))
            .when(!same,|d|d.child("Your draft changed. Review it again before sending."))
            .child(div().flex().justify_end().items_center().gap(px(6.))
                .child(button("woven-thread-cancel-send",theme,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,window,cx|{
                    me.pending_send=None;
                    window.focus(&me.input.focus_handle(cx),cx);
                    cx.notify();
                })))
                .child(button("woven-thread-confirm-send",theme,"Confirm and send",Weight::Quiet).disabled(!same).on_press(cx.listener(move|me,_,window,cx|{
                    if me.pending_send.as_ref()==Some(&approved){me.deliver(approved.clone(),window,cx);}
                }))))
    }

    fn composer(
        &self,
        theme: &'static Theme,
        side: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = palette(theme);
        let composer = self.composer.composer;
        let tier = composer.tier;
        let model = self.composer.model().cloned();
        let model_label = model.as_ref().map_or_else(
            || {
                if self.composer.models.is_empty() {
                    "Connect a provider"
                } else {
                    "Choose a model"
                }
                .to_owned()
            },
            |model| match self
                .thread
                .speed
                .as_deref()
                .filter(|_| composer.model == self.current.model)
            {
                Some(speed) => format!("{speed} · {}", model.label),
                None => model.label.to_string(),
            },
        );
        let effort = effort_label(composer.effort);
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| {
            built.extend([
                mode(tier).to_string(),
                model_label.clone(),
                effort.to_string(),
            ])
        });
        let working = matches!(
            self.thread.agent.state,
            AgentState::Working | AgentState::Waiting | AgentState::Handoff
        );
        let circle_stops = working && self.input.read(cx).text().trim().is_empty();
        let round = |id: &'static str, shape: Option<Icon>, glyph: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(BAR_BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(rgba(theme.fill))
                .cursor_pointer()
                .hover(|button| button.bg(rgba(theme.fill2)))
                .text_size(px(13.))
                .text_color(rgba(theme.ink2))
                .map(|button| match shape {
                    Some(shape) => button.child(icon(shape, 13., theme.ink2)),
                    None => button.child(glyph),
                })
        };
        let access = self
            .bar_button("woven-thread-access", theme, Menu::Access, cx)
            .child(icon(Icon::Shield, 12., theme.ink2))
            .child(mode(tier))
            .child(icon(Icon::ChevronDown, 10., theme.ink3));
        let model_button = self
            .bar_button("woven-thread-model", theme, Menu::Model, cx)
            .min_w_0()
            .flex_shrink(1.)
            .overflow_hidden()
            .relative()
            .children(crate::probe::track(
                "woven-thread-model",
                model_label.clone(),
            ))
            .when_some(model.as_ref(), |button, model| {
                button.child(badge(&model.provider, 13.))
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(model_label)),
            )
            .child(icon(Icon::ChevronDown, 10., theme.ink3));
        let effort_button = (!side && !self.composer.efforts().is_empty()).then(|| {
            self.bar_button("woven-thread-effort", theme, Menu::Effort, cx)
                .child(effort)
                .child(icon(Icon::ChevronDown, 10., theme.ink3))
        });
        let send = div()
            .id("woven-thread-send")
            .relative()
            .children(crate::probe::track(
                "woven-thread-send",
                if circle_stops { "Stop" } else { "Send" },
            ))
            .flex_none()
            .size(px(SEND))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgba(theme.ink))
            .cursor_pointer()
            .map(|button| match circle_stops {
                true => button.child(div().size(px(9.)).rounded(px(2.)).bg(rgba(palette.stage))),
                false => button.child(icon(Icon::ArrowUp, 14., palette.stage)),
            })
            .on_click(cx.listener(move |view, _, window, cx| match circle_stops {
                true => view.stop(cx),
                false => view.send(window, cx),
            }));
        let popover = self.menu.map(|menu| self.popover(theme, menu, cx));
        div()
            .flex_none()
            .relative()
            .child(
                div()
                    .px(px(12.))
                    .pt(px(11.))
                    .pb(px(9.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(DOCK_RADIUS))
                    .bg(rgba(palette.composer))
                    .shadow(vec![line(palette.composer_line), cast(0x00000014, 6., 24.)])
                    .when_some(self.notice, |el, reason| {
                        el.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgba(theme.ink2))
                                .child(reason),
                        )
                    })
                    .when_some(self.pending_send.as_ref(), |el, pending| {
                        el.child(self.send_review(theme, pending, cx))
                    })
                    .child(
                        div()
                            .min_h(px(20.))
                            .relative()
                            .children(crate::probe::track("woven-thread-input", "Reply"))
                            .text_size(px(13.))
                            .text_color(rgba(theme.ink))
                            .child(self.input.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(round("woven-thread-attach", Some(Icon::Plus), "").on_click(
                                cx.listener(|view, _, _, cx| view.open_menu(Menu::Context, cx)),
                            ))
                            .child(round("woven-thread-at", None, "@").on_click(
                                cx.listener(|view, _, _, cx| view.open_menu(Menu::Context, cx)),
                            ))
                            .child(access)
                            .child(div().flex_1())
                            .child(model_button)
                            .children(effort_button)
                            .child(send),
                    ),
            )
            .children(popover)
    }

    fn popover(&self, theme: &'static Theme, menu: Menu, cx: &mut Context<Self>) -> Div {
        let rows: Vec<gpui::AnyElement> =
            match menu {
                Menu::Context => {
                    let space = match self.thread.space.is_empty() {
                        true => "OPEN TABS".to_string(),
                        false => format!("OPEN TABS IN {}", self.thread.space.to_uppercase()),
                    };
                    let mut rows = vec![group(&space)];
                    rows.extend(self.thread.open_tabs.iter().enumerate().map(|(at, tab)| {
                        let title = tab.title.to_string();
                        pop_row(("woven-thread-context", at), at == 0)
                            .child(favicon(&title, 14.))
                            .child(row_text(&title))
                            .child(cue_text(&tab.cue, POP_INK3))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.mention(&title, window, cx)
                            }))
                            .into_any_element()
                    }));
                    if self.thread.open_tabs.is_empty() {
                        rows.push(
                            div()
                                .px(px(8.))
                                .h(px(31.))
                                .flex()
                                .items_center()
                                .text_size(px(12.))
                                .text_color(rgba(POP_INK3))
                                .child("No other tabs open")
                                .into_any_element(),
                        );
                    }
                    rows
                }
                Menu::Access => {
                    let chosen = self.composer.composer.tier;
                    let mut rows = vec![group(ACCESS_MODE)];
                    rows.extend(Tier::ALL.iter().enumerate().map(|(at, &tier)| {
                        let guard = tier == Tier::Work;
                        let ink = match (guard, tier == chosen) {
                            (true, _) => theme.signal,
                            (false, true) => POP_INK,
                            (false, false) => POP_INK2,
                        };
                        #[cfg(test)]
                        crate::button::BUILT.with_borrow_mut(|built| {
                            built.extend([tier.mode().to_string(), tier.cue().to_string()])
                        });
                        pop_row(("woven-thread-tier", at), tier == chosen)
                            .child(icon(tier_icon(tier), 13., ink))
                            .child(row_text(tier.mode()).text_color(rgba(match guard {
                                true => POP_INK,
                                false => ink,
                            })))
                            .child(cue_text(
                                tier.cue(),
                                if guard { theme.signal } else { POP_INK3 },
                            ))
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.choose(Pill::Tier, at, cx)),
                            )
                            .into_any_element()
                    }));
                    let saved = self.thread.saved_logins;
                    let supported = self.thread.document_bound_sign_in;
                    if supported || saved {
                        let label = if !supported {
                            "Turn off"
                        } else if saved {
                            "On"
                        } else {
                            "Off"
                        };
                        rows.push(
                            pop_row("woven-thread-saved-logins", false)
                                .child(icon(Icon::Lock, 13., POP_INK2))
                                .child(row_text(SAVED_LOGINS))
                                .child(cue_text(label, POP_INK3))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.tell(ThreadAction::SavedLogins(!saved), cx)
                                }))
                                .into_any_element(),
                        );
                    }
                    rows.push(
                        div()
                            .px(px(8.))
                            .pt(px(6.))
                            .pb(px(4.))
                            .text_size(px(10.5))
                            .text_color(rgba(POP_INK3))
                            .child(if supported {
                                VAULT
                            } else {
                                "Sign in yourself on this engine."
                            })
                            .into_any_element(),
                    );
                    rows
                }
                Menu::Model => {
                    let chosen = self.composer.composer.model;
                    let mut rows = vec![group(ALL_MODELS)];
                    let mut last: Option<Arc<str>> = None;
                    for (at, model) in self.composer.models.iter().enumerate() {
                        if last.as_ref().is_some_and(|last| *last != model.provider) {
                            rows.push(
                                div()
                                    .mx(px(8.))
                                    .my(px(3.))
                                    .h(px(0.5))
                                    .bg(rgba(POP_HAIR))
                                    .into_any_element(),
                            );
                        }
                        last = Some(model.provider.clone());
                        let on = at == chosen;
                        rows.push(
                            pop_row(("woven-thread-model-row", at), on)
                                .child(badge(&model.provider, 14.))
                                .child(row_text(&model.label))
                                .when(on, |row| {
                                    row.child(icon(Icon::Check, 12., palette(theme).ok))
                                })
                                .relative()
                                .children(crate::probe::track_id(
                                    &("woven-thread-model-row", at).into(),
                                    model.label.to_string(),
                                ))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.choose(Pill::Model, at, cx)
                                }))
                                .into_any_element(),
                        );
                    }
                    rows
                }
                Menu::Effort => {
                    let chosen = self.composer.composer.effort;
                    self.composer
                        .efforts()
                        .iter()
                        .enumerate()
                        .map(|(at, &effort)| {
                            pop_row(("woven-thread-effort-row", at), effort == chosen)
                                .child(row_text(effort_label(effort)))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.choose(Pill::Effort, at, cx)
                                }))
                                .into_any_element()
                        })
                        .collect()
                }
            };
        let right = matches!(menu, Menu::Model | Menu::Effort);
        let width = match menu {
            Menu::Effort => 140.,
            Menu::Context => 250.,
            Menu::Access | Menu::Model => 230.,
        };
        div()
            .absolute()
            .bottom_full()
            .mb(px(8.))
            .when(right, |pop| pop.right_0())
            .when(!right, |pop| pop.left_0())
            .w(px(width))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(14.))
            .bg(rgba(POP_BG))
            .shadow(vec![line(POP_LINE), cast(0x0000009E, 20., 50.)])
            .children(rows)
    }

    fn chat(
        &self,
        theme: &'static Theme,
        area: Rect,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let dock = self.dock(false).map(|dock| self.dock_view(theme, dock, cx));
        div()
            .absolute()
            .left(px(area.x))
            .top(px(area.y))
            .w(px(area.width))
            .h(px(area.height))
            .flex()
            .flex_col()
            .child(self.header(theme, false, cx))
            .child(hair(theme))
            .child(self.transcript(theme, false, cx))
            .child(
                div()
                    .flex_none()
                    .px(px(COLUMN_PAD))
                    .pb(px(16.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(COLUMN))
                            .flex()
                            .flex_col()
                            .children(dock)
                            .child(self.composer(theme, false, cx)),
                    ),
            )
    }

    fn side_chat(
        &self,
        theme: &'static Theme,
        area: Rect,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let watching = match self.focus_state() {
            TileFocusState::WatchingLive { tab_id } => (self.thread.tiles.iter())
                .find(|tile| tile.tab == tab_id)
                .map(|tile| format!("Watching {} · Esc for all tiles", tile.host)),
            _ => None,
        };
        let watching = watching.filter(|_| self.dock(true).is_none()).map(|words| {
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push(words.clone()));
            div().flex().pb(px(8.)).px(px(2.)).child(
                div()
                    .h(px(25.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded_full()
                    .bg(rgba(theme.fill))
                    .shadow(vec![line(theme.hair)])
                    .text_size(px(11.5))
                    .text_color(rgba(theme.ink2))
                    .child(status_dot(theme.ink3, 5.5))
                    .child(SharedString::from(words)),
            )
        });
        let dock = self.dock(true).map(|dock| self.dock_view(theme, dock, cx));
        glass::pane(theme, self.surface, STAGE_RADIUS)
            .absolute()
            .left(px(area.x))
            .top(px(area.y))
            .w(px(area.width))
            .h(px(area.height))
            .overflow_hidden()
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.header(theme, true, cx))
                    .child(hair(theme))
                    .child(self.transcript(theme, true, cx))
                    .child(
                        div()
                            .flex_none()
                            .px(px(12.))
                            .pb(px(12.))
                            .flex()
                            .flex_col()
                            .children(watching)
                            .children(dock)
                            .child(self.composer(theme, true, cx)),
                    ),
            )
    }

    fn pip(
        &self,
        theme: &'static Theme,
        tile: &Tile,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tab = tile.tab;
        let handing = self
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.tab == tab);
        let dark = glass::dark(theme);
        let (card_bg, bar_bg, bar_line, bar_ink, body_ink, body_ink3, idle_ring) = match dark {
            true => (
                theme.page, 0x1E222BFF, theme.hair, theme.ink, theme.ink, theme.ink3, theme.hair,
            ),
            false => (
                SITE, PIP_BAR_BG, PIP_LINE, PIP_INK, SITE_INK, SITE_INK3, PIP_RING,
            ),
        };
        let ring = match handing {
            true => (theme.signal & !0xFF) | 0x85,
            false => idle_ring,
        };
        let label = match tile.title.is_empty() || tile.title == tile.host {
            true => tile.host.to_string(),
            false => format!("{} · {}", tile.host, tile.title),
        };
        let tile_id: gpui::ElementId = ("woven-tile", tab).into();
        let tile_probe = crate::probe::track_id(&tile_id, label.clone());
        div()
            .id(tile_id)
            .group(SharedString::from(format!("woven-tile-{tab}")))
            .flex_none()
            .relative()
            .children(tile_probe)
            .w_full()
            .h(px(height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(TILE_RADIUS))
            .bg(rgba(card_bg))
            .shadow(vec![line(ring), cast(0x00000033, 10., 26.)])
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .h(px(PIP_BAR))
                    .pl(px(9.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .bg(rgba(bar_bg))
                    .border_b_1()
                    .border_color(rgba(bar_line))
                    .when(handing, |bar| bar.child(status_dot(theme.signal, 5.)))
                    .child(favicon(&tile.host, 13.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(bar_ink))
                            .child(SharedString::from(label)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(11.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(8.5))
                            .text_color(rgba(body_ink3))
                            .child(SharedString::from(tile.host.to_string())),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .line_height(px(13.))
                            .text_color(rgba(body_ink))
                            .child(SharedString::from(tile.title.to_string())),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .right(px(8.))
                    .bottom(px(8.))
                    .h(px(21.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(rgba(TAKE_OVER))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xFFFFFFFF))
                    .when(!handing, |pill| pill.invisible())
                    .group_hover(SharedString::from(format!("woven-tile-{tab}")), |pill| {
                        pill.visible()
                    })
                    .child("Take over ↗"),
            )
            .on_click(cx.listener(move |view, _, _, cx| view.focus_tile(tab, cx)))
    }

    fn tray_view(
        &self,
        theme: &'static Theme,
        area: Rect,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let height = tile_height(area.width);
        let header = live_tiles(self.thread.tiles.len(), self.needing());
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(header.clone()));
        let tiles: Vec<Stateful<Div>> = (self.thread.tiles.iter())
            .map(|tile| self.pip(theme, tile, height, cx))
            .collect();
        div()
            .absolute()
            .left(px(area.x))
            .top(px(area.y))
            .w(px(area.width))
            .h(px(area.height))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .h(px(HEADER))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(theme.ink2))
                    .child(SharedString::from(header))
                    .child(
                        square(
                            "woven-thread-fold-tiles",
                            theme,
                            Icon::Split,
                            "Hide live tiles",
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.toggle_tray(cx))),
                    ),
            )
            .child(hair(theme))
            .child(
                div()
                    .id("woven-thread-tray")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pt(px(12.))
                    .pr(px(16.))
                    .pb(px(14.))
                    .pl(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(TILE_GAP))
                    .children(tiles),
            )
    }

    fn splitter(
        &self,
        theme: &'static Theme,
        at: f32,
        tray: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = palette(theme);
        let active = self.resizing;
        let hint = active.then(|| {
            let words = resize_hint(tray);
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push(words.clone()));
            div()
                .absolute()
                .top(px(HINT_TOP))
                .left(px(SPLITTER / 2. - 70.))
                .w(px(140.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(9.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(rgba(HINT_BG))
                        .shadow(vec![line(HINT_LINE), cast(0x00000061, 8., 20.)])
                        .text_size(px(10.5))
                        .text_color(rgba(HINT_INK))
                        .whitespace_nowrap()
                        .child(SharedString::from(words)),
                )
        });
        let seam = match active {
            true => (2., SEAM),
            false => (1., theme.hair),
        };
        div()
            .id("woven-thread-splitter")
            .absolute()
            .left(px(at - SPLITTER / 2.))
            .top_0()
            .w(px(SPLITTER))
            .h_full()
            .cursor_col_resize()
            .flex()
            .justify_center()
            .items_center()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px((SPLITTER - seam.0) / 2.))
                    .w(px(seam.0))
                    .h_full()
                    .bg(rgba(seam.1)),
            )
            .child(match active {
                true => div()
                    .size(px(DRAG_GRIP))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgba(DRAG_BG))
                    .border_1()
                    .border_color(rgba(DRAG_LINE))
                    .shadow(vec![cast(0x00000073, 6., 18.)])
                    .text_size(px(11.))
                    .text_color(rgba(DRAG_INK))
                    .child("↔"),
                false => div()
                    .w(px(GRIP_WIDTH))
                    .h(px(GRIP))
                    .rounded_full()
                    .bg(rgba(palette.thumb)),
            })
            .children(hint)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _: &MouseDownEvent, _, cx| {
                    view.resizing = true;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    fn strip(&self, tab: u64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let paused = self.yours.contains(&tab);
        let needs = self
            .asked_handoff()
            .is_some_and(|handoff| handoff.tab == tab);
        let pills = self.thread.tiles.iter().map(|tile| {
            let on = tile.tab == tab;
            let other = tile.tab;
            let label = match tile.title.is_empty() || tile.title == tile.host || !on {
                true if on => tile.host.to_string(),
                true => match tile.title.is_empty() {
                    true => tile.host.to_string(),
                    false => tile.title.to_string(),
                },
                false => format!("{} · {}", tile.host, tile.title),
            };
            div()
                .id(("woven-thread-switch", other))
                .flex_none()
                .max_w(px(220.))
                .h(px(26.))
                .px(px(if on { 9. } else { 8. }))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |pill| {
                    pill.bg(rgba(SITE))
                        .shadow(vec![line(0x0F172A1A), cast(0x0F172A0F, 1., 3.)])
                })
                .when(!on, |pill| pill.hover(|pill| pill.bg(rgba(STRIP_FILL))))
                .text_size(px(12.))
                .font_weight(if on {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(if on { SITE_INK } else { SITE_INK3 }))
                .child(favicon(&tile.host, if on { 14. } else { 13. }))
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
                .on_click(cx.listener(move |view, _, _, cx| view.focus_tile(other, cx)))
        });
        let (dot, words, ink) = match (needs, paused) {
            (true, _) => (0xD97706FF, "Needs you · Take over to continue", SITE_INK),
            (false, true) => (0xD97706FF, "Paused · You’re in control", SITE_INK),
            (false, false) => (
                SITE_INK3,
                "Agent working · Click anywhere on page to pause",
                SITE_INK2,
            ),
        };
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(words.to_string()));
        let hand_back = paused.then(|| {
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push(HAND_BACK.to_string()));
            div()
                .id("woven-thread-hand-back")
                .flex_none()
                .h(px(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(rgba(SITE_INK))
                .cursor_pointer()
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(0xFFFFFFFF))
                .child(HAND_BACK)
                .on_click(cx.listener(|view, _, _, cx| view.hand_back(cx)))
        });
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(ALL_TILES.to_string()));
        div()
            .flex_none()
            .h(px(STRIP))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(rgba(STRIP_BG))
            .border_b_1()
            .border_color(rgba(STRIP_LINE))
            .children(pills)
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(status_dot(dot, 6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(if paused || needs {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(ink))
                            .child(words),
                    )
                    .children(hand_back),
            )
            .child(
                div()
                    .id("woven-thread-overview")
                    .flex_none()
                    .h(px(26.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(8.))
                    .bg(rgba(STRIP_FILL))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(SITE_INK2))
                    .child(ALL_TILES)
                    .child(
                        div()
                            .opacity(0.6)
                            .font_family("Menlo")
                            .text_size(px(10.))
                            .child("Esc"),
                    )
                    .on_click(cx.listener(|view, _, _, cx| view.leave_focus(cx))),
            )
    }

    fn site(&self, area: Rect, tab: u64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tile = self.thread.tiles.iter().find(|tile| tile.tab == tab);
        let (host, title) = tile.map_or_else(Default::default, |tile| {
            (tile.host.to_string(), tile.title.to_string())
        });
        div()
            .absolute()
            .left(px(area.x))
            .top(px(area.y))
            .w(px(area.width))
            .h(px(area.height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(STAGE_RADIUS))
            .bg(rgba(SITE))
            .shadow(vec![line(0xFFFFFF26), cast(0x00000070, 22., 54.)])
            .child(self.strip(tab, cx))
            .child(
                div()
                    .id("woven-thread-site")
                    .flex_1()
                    .px(px(56.))
                    .py(px(40.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(SITE_INK3))
                            .child(SharedString::from(host.to_uppercase())),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(SITE_INK))
                            .child(SharedString::from(title)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, event: &MouseDownEvent, _, cx| {
                            let at = (f32::from(event.position.x), f32::from(event.position.y));
                            view.page_press(at, cx)
                        }),
                    )
                    .on_scroll(cx.listener(|view, _: &ScrollEvent, _, cx| view.page_input(cx))),
            )
    }
}

fn hair(theme: &Theme) -> Div {
    div().flex_none().w_full().h(px(0.5)).bg(rgba(theme.hair))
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

fn status_dot(color: u32, side: f32) -> Div {
    div()
        .flex_none()
        .size(px(side))
        .rounded_full()
        .bg(rgba(color))
}

fn kbd(theme: &Theme, key: &'static str, bg: u32, ink: u32, x: f32, y: f32) -> Div {
    let _ = theme;
    div()
        .flex_none()
        .px(px(x))
        .py(px(y))
        .rounded(px(4.))
        .bg(rgba(bg))
        .font_family("Menlo")
        .text_size(px(10.))
        .text_color(rgba(ink))
        .child(key)
}

fn square(
    id: &'static str,
    theme: &'static Theme,
    shape: Icon,
    label: &'static str,
) -> Stateful<Div> {
    #[cfg(test)]
    crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_string()));
    let probed = crate::probe::track_id(&id.into(), label);
    div()
        .id(id)
        .relative()
        .children(probed)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|button| button.bg(rgba(theme.fill2)))
        .child(icon(shape, 14., theme.ink3))
}

fn favicon(host: &str, side: f32) -> Div {
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(side * 0.27))
        .bg(rgba(favicon_ink(host)))
        .text_size(px(side * 0.62))
        .font_weight(FontWeight::BOLD)
        .text_color(rgba(0xFFFFFFFF))
        .child(SharedString::from(initial(host)))
}

fn badge(provider: &str, side: f32) -> Div {
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.5))
        .bg(rgba(provider_ink(provider)))
        .text_size(px(side * 0.6))
        .font_weight(FontWeight::BOLD)
        .text_color(rgba(0xFFFFFFFF))
        .child(SharedString::from(initial(provider)))
}

fn rich(theme: &Theme, text: &str) -> Div {
    let parts = words(text);
    if !parts.iter().any(|(_, chip)| *chip) {
        return div().child(SharedString::from(text.to_string()));
    }
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(4.))
        .gap_y(px(2.))
        .children(parts.into_iter().map(|(word, chip)| {
            match chip {
                true => div()
                    .flex_none()
                    .h(px(20.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(rgba(theme.fill2))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(theme.ink))
                    .child(SharedString::from(word)),
                false => div().child(SharedString::from(word)),
            }
        }))
}

fn step_row(theme: &Theme, shape: Option<Icon>, text: &str, live: bool) -> gpui::AnyElement {
    let ink = match live {
        true => theme.ink2,
        false => theme.ink3,
    };
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(12.))
        .text_color(rgba(ink))
        .map(|row| match shape {
            Some(shape) => row.child(icon(shape, 12., theme.ink3)),
            None => row.child(status_dot(theme.ink3, 5.5)),
        })
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(text.to_string())),
        )
        .into_any_element()
}

fn group(label: &str) -> gpui::AnyElement {
    div()
        .px(px(8.))
        .pt(px(6.))
        .pb(px(3.))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(POP_INK3))
        .child(SharedString::from(label.to_string()))
        .into_any_element()
}

fn pop_row(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .h(px(31.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(on, |row| row.bg(rgba(POP_ON)))
        .hover(|row| row.bg(rgba(POP_ON)))
        .text_size(px(12.))
        .font_weight(if on {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(if on { POP_INK } else { POP_INK2 }))
}

fn row_text(text: &str) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(SharedString::from(text.to_string()))
}

fn cue_text(text: &str, ink: u32) -> Div {
    div()
        .flex_none()
        .text_size(px(11.))
        .text_color(rgba(ink))
        .child(SharedString::from(text.to_string()))
}

fn tier_icon(tier: Tier) -> Icon {
    match tier {
        Tier::Look => Icon::Search,
        Tier::Work => Icon::Shield,
        Tier::Full => Icon::Ask,
    }
}

impl Focusable for ThreadWorkspace {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for ThreadWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme_of(window, cx);
        placeholder_ink(&self.input, theme, cx);
        let placeholder = self.placeholder();
        if self.hint != placeholder {
            self.hint = placeholder;
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder.into(), cx)
            });
        }
        let palette = palette(theme);
        let viewport = window.viewport_size();
        let (width, height): (f32, f32) = (viewport.width.into(), viewport.height.into());
        let root = div()
            .id("woven-thread")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(rgba(palette.canvas))
            .capture_key_down(cx.listener(Self::key_down));
        if let Some(tab) = self.focused {
            let (chat, site) = focus(width.max(docked_width() + MIN_SITE + INSET), height);
            return match self.docked {
                true => root.child(self.side_chat(theme, chat, cx)),
                false => root
                    .child(self.side_chat(theme, chat, cx))
                    .child(self.site(site, tab, cx)),
            };
        }
        let card = stage(width, height);
        let inner = Rect {
            x: 0.,
            y: 0.,
            ..card
        };
        let shown = self.tray_shown();
        let (chat, tray) = match shown {
            true => overview(inner.width, inner.height, self.tray),
            false => (inner, inner),
        };
        let stage_card = div()
            .absolute()
            .left(px(card.x))
            .top(px(card.y))
            .w(px(card.width))
            .h(px(card.height))
            .overflow_hidden()
            .rounded(px(STAGE_RADIUS))
            .bg(rgba(palette.stage))
            .shadow(vec![line(theme.hair), cast(0x00000038, 18., 46.)])
            .child(self.chat(theme, chat, cx))
            .when(shown, |stage_card| {
                stage_card
                    .child(self.tray_view(theme, tray, cx))
                    .child(self.splitter(theme, tray.x, tray.width, cx))
            });
        root.on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
            match (view.resizing, event.pressed_button) {
                (true, Some(MouseButton::Left)) => {
                    view.drag_tray(event.position.x.into(), width, cx)
                }
                (true, _) => {
                    view.resizing = false;
                    cx.notify();
                }
                _ => {}
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| {
                view.resizing = false;
                cx.notify();
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|view, _, _, cx| {
                view.resizing = false;
                cx.notify();
            }),
        )
        .child(stage_card)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::field::Composer;
    use crate::model::Handover;

    fn thread(state: AgentState) -> Thread {
        Thread {
            agent: AgentSummary {
                tab: Some(4),
                doing: "Comparing fares".into(),
                handover: (state == AgentState::Handoff).then(|| Handover {
                    tab: 5,
                    line: "Enter the code from your phone, then hand the tab back.".into(),
                }),
                ask: (state == AgentState::Waiting).then(|| Ask {
                    line: "Posting a comment on github.com. Sending a message as you isn't part \
                           of Guard."
                        .into(),
                    lift: Tier::Full,
                }),
                ..AgentSummary::new("task-1", "Claude", state)
            },
            title: "Trains to Oslo".into(),
            stamp: "Today 9:34 PM".into(),
            running: Some(14),
            took: Some(28),
            site: (state == AgentState::Waiting)
                .then_some("github.com")
                .unwrap_or_default()
                .into(),
            guard_at: None,
            allow_site: false,
            space: "Nordic Bank".into(),
            open_tabs: vec![OpenTab {
                tab: 9,
                title: "Core Ledger Spec".into(),
                cue: "Pinned".into(),
            }],
            messages: vec![
                Message {
                    from: Speaker::You,
                    text: "Find the cheapest train to Oslo on @rail.example".into(),
                },
                Message {
                    from: Speaker::Trace,
                    text: "Read 3 pages on rail.example".into(),
                },
                Message {
                    from: Speaker::Agent,
                    text: "Two options on the screen.".into(),
                },
            ],
            tiles: vec![
                Tile {
                    tab: 4,
                    title: "Fares".into(),
                    host: "rail.example".into(),
                },
                Tile {
                    tab: 5,
                    title: "Checkout".into(),
                    host: "pay.example".into(),
                },
                Tile {
                    tab: 6,
                    title: "Seats".into(),
                    host: "rail.example".into(),
                },
            ],
            saved_logins: false,
            document_bound_sign_in: true,
            speed: None,
        }
    }

    fn composer() -> ComposerState {
        ComposerState::new(
            vec![
                ModelChoice {
                    efforts: Effort::supported(["low", "medium", "high"]),
                    provider: "claude".into(),
                    id: "claude-opus-5-5".into(),
                    label: "Opus 5.5".into(),
                },
                ModelChoice {
                    efforts: Effort::supported(["low", "medium", "high"]),
                    provider: "codex".into(),
                    id: "gpt-5.3-codex".into(),
                    label: "GPT-5.3-Codex".into(),
                },
            ],
            Composer::default(),
        )
    }

    #[test]
    fn the_stage_is_an_inset_card_with_a_resizable_tray() {
        let card = stage(1136., 900.);
        assert_eq!(
            (card.x, card.y, card.width, card.height),
            (10., 10., 1116., 880.)
        );
        let (chat, tray) = overview(card.width, card.height, TRAY);
        assert_eq!(tray.width, 296.);
        assert_eq!(chat.right(), tray.x);
        assert_eq!(tray.right(), card.width);
        assert_eq!(overview(1400., 900., 900.).1.width, MAX_TRAY);
        assert_eq!(overview(1400., 900., 10.).1.width, MIN_TRAY);
        let (narrow, rest) = overview(800., 900., MAX_TRAY);
        assert_eq!(
            narrow.width,
            MIN_CONVERSATION + SPLITTER,
            "the chat never gives way"
        );
        assert_eq!(rest.width, 800. - MIN_CONVERSATION - SPLITTER);
        assert!(tile_height(MAX_TRAY) > tile_height(TRAY));
        assert_eq!(tile_height(TRAY), (296. - 28.) * 0.625, "tiles are 16:10");
    }

    #[test]
    fn focus_gives_a_356_px_side_chat_and_the_rest_to_the_site() {
        let (chat, site) = focus(1440., 900.);
        assert_eq!((chat.x, chat.width), (10., 356.));
        assert_eq!(site.x, chat.right() + INSET);
        assert_eq!(site.right(), 1430.);
        assert_eq!(chat.height, 880.);
        assert_eq!(docked_width(), 376.);
    }

    #[test]
    fn words_read_like_the_blueprint() {
        assert_eq!(live_tiles(1, 0), "1 live tile");
        assert_eq!(live_tiles(3, 0), "3 live tiles");
        assert_eq!(live_tiles(3, 1), "3 live tiles · 1 needs you");
        assert_eq!(short_time(14), "14s");
        assert_eq!(short_time(185), "3m");
        assert_eq!(short_time(7300), "2h");
        assert_eq!(working_for(14), "Working for 14s ⌄");
        assert_eq!(completed(Some(28), 3), "Completed in 28s · 3 sites ⌄");
        assert_eq!(completed(None, 1), "Completed · 1 site ⌄");
        assert_eq!(resize_hint(496.4), "Drag to resize · 496 px");
        assert_eq!(site_name("www.linear.app"), "Linear");
        assert_eq!(
            headline("Enter the code from your phone, then hand the tab back."),
            "Enter the code from your phone"
        );
        assert_eq!(headline("Sign in, then hand the tab back."), "Sign in");
        let (title, why) =
            asked("Posting a comment on github.com. Sending a message isn't part of Guard.");
        assert_eq!(title, "Posting a comment on github.com?");
        assert_eq!(why, "Sending a message isn't part of Guard.");
        assert_eq!(effort_label(Effort::Medium), "Medium");
        assert_eq!(provider_ink("claude"), CLAUDE);
        assert_eq!(provider_ink("codex"), OPENAI);
        assert_eq!(
            words("Compare @PR against @Core and update @"),
            [
                ("Compare".to_string(), false),
                ("@PR".to_string(), true),
                ("against".to_string(), false),
                ("@Core".to_string(), true),
                ("and update @".to_string(), false),
            ]
        );
        assert_eq!(mention("Compare @", "PR #4789"), "Compare @PR #4789 ");
        assert_eq!(mention("", "Spec"), "@Spec ");
        assert_eq!(
            sites(&thread(AgentState::Idle).tiles),
            [Arc::from("rail.example"), Arc::from("pay.example")]
        );
    }

    #[test]
    fn the_palette_follows_the_theme() {
        assert_eq!(palette(&DARK).stage, 0x111319FF);
        assert_eq!(palette(&crate::tokens::LIGHT).stage, 0xFFFFFFFF);
        assert_eq!(palette(&DARK).canvas, 0x0B0D12FF);
        assert_eq!(palette(&crate::tokens::LIGHT).canvas, 0xEEF1F6FF);
    }

    #[derive(Default)]
    struct Recorder {
        refuse: std::cell::Cell<bool>,
        actions: RefCell<Vec<ThreadAction>>,
    }

    impl ThreadHost for Recorder {
        fn submit(
            &self,
            agent: &str,
            send: ThreadAction,
            cx: &mut App,
        ) -> Result<(), &'static str> {
            if self.refuse.get() {
                return Err("Task changed");
            }
            self.thread(agent, send, cx);
            Ok(())
        }
        fn thread(&self, agent: &str, action: ThreadAction, _: &mut App) {
            assert_eq!(agent, "task-1");
            self.actions.borrow_mut().push(action);
        }
    }

    fn open(
        state: AgentState,
        cx: &mut TestAppContext,
    ) -> (
        Entity<ThreadWorkspace>,
        Rc<Recorder>,
        &mut VisualTestContext,
    ) {
        cx.update(woven_text_input::bind_keys);
        let host = Rc::new(Recorder::default());
        let thread_host: Rc<dyn ThreadHost> = host.clone();
        let (view, cx) = cx.add_window_view(|_, cx| {
            ThreadWorkspace::new(thread_host, thread(state), composer(), cx)
        });
        cx.update(|window, cx| {
            let focus = view.read(cx).input().focus_handle(cx);
            window.focus(&focus, cx)
        });
        cx.run_until_parked();
        (view, host, cx)
    }

    fn drawn(label: &str, view: &Entity<ThreadWorkspace>, cx: &mut VisualTestContext) -> bool {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT
            .take()
            .iter()
            .any(|built| built == label)
    }

    fn state(view: &Entity<ThreadWorkspace>, cx: &mut VisualTestContext) -> TileFocusState {
        view.read_with(cx, |view, _| view.focus_state())
    }

    #[gpui::test]
    fn the_header_names_the_task_and_the_composer_its_settings(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Working, cx);
        assert!(
            drawn("Trains to Oslo", &view, cx),
            "the header is the task title"
        );
        assert!(
            !drawn("Claude", &view, cx),
            "no agent monogram or name in the header"
        );
        assert!(drawn("Working for 14s ⌄", &view, cx));
        for label in ["Opus 5.5", "Medium", "Guard", "3 live tiles"] {
            assert!(drawn(label, &view, cx), "{label} is missing");
        }
        cx.simulate_input("take the earlier one");
        cx.simulate_keystrokes("enter");
        let Some(ThreadAction::Send { prompt, model, .. }) = host.actions.borrow().first().cloned()
        else {
            panic!("nothing was sent");
        };
        assert_eq!(
            (prompt.as_str(), model.label.as_ref()),
            ("take the earlier one", "Opus 5.5")
        );
        assert_eq!(
            view.read_with(cx, |view, cx| view.input().read(cx).text().to_string()),
            ""
        );
        cx.simulate_keystrokes("escape");
        assert_eq!(host.actions.borrow().last(), Some(&ThreadAction::Close));
    }

    #[gpui::test]
    fn changing_the_destination_or_raising_access_requires_the_same_draft(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Idle, cx);
        cx.simulate_input("Review my list");
        view.update(cx, |view, cx| view.choose(Pill::Model, 1, cx));
        cx.simulate_keystrokes("enter");
        assert!(host.actions.borrow().is_empty());
        assert!(drawn("Confirm and send", &view, cx));
        let approved = view.read_with(cx, |v, _| v.pending_send.clone().unwrap());
        cx.simulate_input(" tomorrow");
        view.update_in(cx, |v, w, cx| v.deliver(approved, w, cx));
        assert!(host.actions.borrow().is_empty());
        assert_eq!(
            view.read_with(cx, |v, cx| v.input().read(cx).text().to_string()),
            "Review my list tomorrow"
        );
        view.update(cx, |view, cx| {
            view.choose(Pill::Model, 0, cx);
            view.choose(Pill::Tier, 2, cx);
        });
        cx.simulate_keystrokes("enter");
        assert!(drawn("Confirm and send", &view, cx));
        cx.simulate_keystrokes("escape");
        assert!(host.actions.borrow().is_empty());
        assert!(!drawn("Confirm and send", &view, cx));
        cx.simulate_keystrokes("enter");
        view.update_in(cx, |v, w, cx| {
            v.deliver(v.pending_send.clone().unwrap(), w, cx)
        });
        assert!(matches!(host.actions.borrow().as_slice(),
            [ThreadAction::Send{prompt,tier:Tier::Full,..}] if prompt=="Review my list tomorrow"));
        assert!(view.read_with(cx, |v, cx| v.input().read(cx).text().is_empty()));
    }

    #[gpui::test]
    fn retired_models_and_a_refusal_keep_the_unsent_reply(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Idle, cx);
        cx.simulate_input("Do not lose this");
        view.update(cx, |v, cx| {
            let mut offered = composer();
            offered.models.remove(0);
            v.set_composer(offered, cx);
            assert!(v.composer.model().is_none());
        });
        cx.simulate_keystrokes("enter");
        assert!(host.actions.borrow().is_empty());
        host.refuse.set(true);
        view.update(cx, |v, cx| v.choose(Pill::Model, 0, cx));
        cx.simulate_keystrokes("enter");
        assert!(host.actions.borrow().is_empty());
        view.read_with(cx, |v, cx| {
            assert_eq!(v.notice, Some("Task changed"));
            assert_eq!(v.input().read(cx).text(), "Do not lose this");
        });
        host.refuse.set(false);
        cx.simulate_keystrokes("enter");
        assert_eq!(host.actions.borrow().len(), 1);
    }

    #[gpui::test]
    fn popovers_offer_access_modes_models_and_open_tabs(cx: &mut TestAppContext) {
        let (view, _, cx) = open(AgentState::Working, cx);
        view.update(cx, |view, cx| view.open_menu(Menu::Access, cx));
        for label in [
            "Read only",
            "Inspect only",
            "Guard",
            "Default",
            "Full access",
            "Autonomous",
        ] {
            assert!(drawn(label, &view, cx), "{label} is missing");
        }
        view.update(cx, |view, cx| view.choose(Pill::Tier, 2, cx));
        assert_eq!(view.read_with(cx, |view, _| view.menu()), None);
        assert!(drawn("Full access", &view, cx));
        cx.simulate_keystrokes("escape");
        view.update(cx, |view, cx| view.open_menu(Menu::Context, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.menu()),
            Some(Menu::Context)
        );
        cx.simulate_keystrokes("escape");
        assert_eq!(
            view.read_with(cx, |view, _| view.menu()),
            None,
            "escape closes the popover first"
        );
        cx.simulate_input("Compare @");
        view.update_in(cx, |view, window, cx| {
            view.mention("Core Ledger Spec", window, cx)
        });
        assert_eq!(
            view.read_with(cx, |view, cx| view.input().read(cx).text().to_string()),
            "Compare @Core Ledger Spec "
        );
    }

    #[gpui::test]
    fn a_finished_thread_folds_its_tiles_and_cites_its_sites(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Working, cx);
        assert!(view.read_with(cx, |view, _| view.tray_shown()));
        view.update(cx, |view, cx| {
            view.set_thread(thread(AgentState::Idle), SurfaceStyle::Glass, cx)
        });
        assert!(
            !view.read_with(cx, |view, _| view.tray_shown()),
            "the tray folds away"
        );
        assert!(drawn("Completed in 28s · 2 sites ⌄", &view, cx));
        assert!(drawn("rail.example", &view, cx), "a cite chip per site");
        assert!(
            drawn("Show live tiles", &view, cx),
            "the header can bring the tiles back"
        );
        assert!(!drawn("3 live tiles", &view, cx));
        view.update(cx, |view, cx| view.toggle_tray(cx));
        assert!(drawn("3 live tiles", &view, cx));
        assert!(
            !host.actions.borrow().contains(&ThreadAction::Close),
            "finishing never closes the thread"
        );
    }

    #[gpui::test]
    fn the_press_that_steps_in_is_kept_for_the_page_and_a_scroll_keeps_none(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = open(AgentState::Working, cx);
        view.update(cx, |view, cx| view.page_press((300., 200.), cx));
        assert_eq!(
            view.update(cx, |view, _| view.take_press()),
            None,
            "an unfocused tile has no page to press"
        );

        view.update(cx, |view, cx| view.focus_tile(4, cx));
        view.update(cx, |view, cx| view.page_input(cx));
        assert_eq!(view.update(cx, |view, _| view.take_press()), None);
        view.update(cx, |view, cx| view.hand_back(cx));

        view.update(cx, |view, cx| view.page_press((300., 200.), cx));
        assert_eq!(
            view.update(cx, |view, _| view.take_press()),
            Some((300., 200.))
        );
        assert_eq!(
            view.update(cx, |view, _| view.take_press()),
            None,
            "the press is handed on once"
        );
    }

    #[gpui::test]
    fn a_clicked_tile_focuses_live_pauses_on_touch_and_escape_returns(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Working, cx);
        assert_eq!(state(&view, cx), TileFocusState::Overview);
        assert!(!drawn(ALL_TILES, &view, cx));

        view.update(cx, |view, cx| view.focus_tile(4, cx));
        assert_eq!(state(&view, cx), TileFocusState::WatchingLive { tab_id: 4 });
        assert_eq!(
            *host.actions.borrow(),
            [ThreadAction::CollapseSidebar(true)],
            "focus asks the sidebar to fold away and leaves the agent working"
        );
        assert!(drawn(ALL_TILES, &view, cx));
        assert!(drawn(
            "Watching rail.example · Esc for all tiles",
            &view,
            cx
        ));
        assert!(drawn(
            "Agent working · Click anywhere on page to pause",
            &view,
            cx
        ));
        assert!(!drawn(HAND_BACK, &view, cx), "nothing to hand back yet");
        assert!(!drawn("3 live tiles", &view, cx), "the tray steps aside");

        view.update(cx, |view, cx| view.page_input(cx));
        assert_eq!(
            state(&view, cx),
            TileFocusState::InteractingPaused { tab_id: 4 }
        );
        assert_eq!(
            host.actions.borrow().last(),
            Some(&ThreadAction::Tile(4, Move::StepIn))
        );
        assert!(drawn(HAND_BACK, &view, cx));
        assert!(drawn("Agent paused on rail.example", &view, cx));
        view.update(cx, |view, cx| view.page_input(cx));
        assert_eq!(
            host.actions.borrow().len(),
            2,
            "a second touch pauses nothing new"
        );

        cx.simulate_keystrokes("enter");
        assert_eq!(state(&view, cx), TileFocusState::WatchingLive { tab_id: 4 });
        assert_eq!(
            host.actions.borrow().last(),
            Some(&ThreadAction::Tile(4, Move::HandBack))
        );

        view.update(cx, |view, cx| view.focus_tile(6, cx));
        assert_eq!(state(&view, cx), TileFocusState::WatchingLive { tab_id: 6 });
        assert_eq!(
            host.actions.borrow().len(),
            3,
            "switching tiles keeps the sidebar folded"
        );

        cx.simulate_keystrokes("escape");
        assert_eq!(state(&view, cx), TileFocusState::Overview);
        assert_eq!(
            host.actions.borrow().last(),
            Some(&ThreadAction::CollapseSidebar(false))
        );
        assert!(drawn("3 live tiles", &view, cx), "every tile is back");
        cx.simulate_keystrokes("escape");
        assert_eq!(host.actions.borrow().last(), Some(&ThreadAction::Close));
    }

    #[gpui::test]
    fn leaving_a_paused_tile_keeps_it_yours_and_a_vanished_tile_ends_focus(
        cx: &mut TestAppContext,
    ) {
        let (view, host, cx) = open(AgentState::Working, cx);
        view.update(cx, |view, cx| {
            view.focus_tile(6, cx);
            view.page_input(cx);
            view.leave_focus(cx);
        });
        assert_eq!(view.read_with(cx, |view, _| view.yours().to_vec()), [6]);
        view.update(cx, |view, cx| view.focus_tile(6, cx));
        assert_eq!(
            state(&view, cx),
            TileFocusState::InteractingPaused { tab_id: 6 },
            "a tile you hold opens paused"
        );
        let mut fewer = thread(AgentState::Working);
        fewer.tiles.retain(|tile| tile.tab != 6);
        view.update(cx, |view, cx| {
            view.set_thread(fewer, SurfaceStyle::Glass, cx)
        });
        assert_eq!(state(&view, cx), TileFocusState::Overview);
        assert_eq!(
            host.actions.borrow().last(),
            Some(&ThreadAction::CollapseSidebar(false))
        );
        view.update(cx, |view, cx| view.focus_tile(99, cx));
        assert_eq!(state(&view, cx), TileFocusState::Overview);
    }

    #[gpui::test]
    fn the_guard_dock_reads_left_to_right_and_answers_by_key(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Waiting, cx);
        for label in [
            "Posting a comment on github.com?",
            "Review access…",
            "Deny",
            "3 live tiles · 1 needs you",
        ] {
            assert!(drawn(label, &view, cx), "{label} is missing");
        }
        assert_eq!(view.read_with(cx, |view, _| view.placeholder()), INSTEAD);
        assert!(!drawn("Allow site…", &view, cx));
        cx.simulate_keystrokes("enter");
        assert!(host.actions.borrow().is_empty());
        view.update(cx, |view, cx| {
            view.act(Act::Review(Some(Verdict::Approve)), cx)
        });
        assert!(drawn("Allow Full access", &view, cx));
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("escape");
        assert!(host.actions.borrow().is_empty());
        view.update(cx, |view, cx| {
            view.act(Act::Review(Some(Verdict::Approve)), cx);
            view.verdict(Verdict::Approve, cx);
            view.verdict(Verdict::AlwaysOnSite, cx);
        });
        cx.simulate_keystrokes("escape");
        assert_eq!(
            *host.actions.borrow(),
            [
                ThreadAction::Verdict(Verdict::Approve, None),
                ThreadAction::Verdict(Verdict::Deny, None)
            ]
        );
        cx.simulate_input("only the first one");
        cx.simulate_keystrokes("enter");
        assert!(
            matches!(
                host.actions.borrow().last(),
                Some(ThreadAction::Send { .. })
            ),
            "typed words still send"
        );
        let working = thread(AgentState::Working);
        view.update(cx, |view, cx| {
            view.set_thread(working, SurfaceStyle::Glass, cx)
        });
        assert!(!drawn("Review access…", &view, cx));
        assert_eq!(view.read_with(cx, |view, _| view.placeholder()), REPLY);
        view.update(cx, |view, cx| view.verdict(Verdict::Approve, cx));
        assert_eq!(host.actions.borrow().len(), 3, "no ask, no verdict");
    }

    #[gpui::test]
    fn dragging_the_splitter_resizes_the_tray_within_bounds(cx: &mut TestAppContext) {
        let (view, _, cx) = open(AgentState::Working, cx);
        assert_eq!(view.read_with(cx, |view, _| view.tray()), TRAY);
        view.update(cx, |view, cx| view.drag_tray(1030., 1440., cx));
        assert_eq!(view.read_with(cx, |view, _| view.tray()), 400.);
        view.update(cx, |view, cx| view.drag_tray(100., 1440., cx));
        assert_eq!(view.read_with(cx, |view, _| view.tray()), MAX_TRAY);
        view.update(cx, |view, cx| {
            view.resizing = true;
            cx.notify()
        });
        assert!(drawn(&resize_hint(MAX_TRAY), &view, cx));
    }

    #[gpui::test]
    fn the_handoff_dock_takes_over_in_focus_and_hands_back(cx: &mut TestAppContext) {
        let (view, host, cx) = open(AgentState::Handoff, cx);
        let phase = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.handoff().map(|handoff| handoff.phase))
        };
        assert_eq!(phase(cx), Some(Phase::Asked));
        for label in [
            "Enter the code from your phone",
            "Take over Pay",
            "Hand back",
            "Stop",
        ] {
            assert!(drawn(label, &view, cx), "{label} is missing");
        }
        cx.simulate_keystrokes("enter");
        assert_eq!(phase(cx), Some(Phase::Yours));
        assert_eq!(view.read_with(cx, |view, _| view.yours().to_vec()), [5]);
        assert_eq!(
            state(&view, cx),
            TileFocusState::InteractingPaused { tab_id: 5 },
            "taking over opens the tile it asked about"
        );
        assert!(
            drawn(HAND_BACK, &view, cx),
            "the tile you hold offers a way back"
        );
        view.update(cx, |view, cx| view.set_docked(true, cx));
        assert!(
            drawn("Agent paused on pay.example", &view, cx),
            "the docked chat keeps the way back"
        );
        assert!(
            !drawn(ALL_TILES, &view, cx),
            "docked, the real page stands in for the strip"
        );
        view.update(cx, |view, cx| view.tile(5, Move::HandBack, cx));
        view.update(cx, |view, cx| view.tile(4, Move::StepIn, cx));
        view.update(cx, |view, cx| view.stop(cx));
        assert_eq!(
            *host.actions.borrow(),
            [
                ThreadAction::CollapseSidebar(true),
                ThreadAction::Tile(5, Move::StepIn),
                ThreadAction::Tile(5, Move::HandBack),
                ThreadAction::Tile(4, Move::StepIn),
                ThreadAction::Stop
            ]
        );
        assert!(
            view.read_with(cx, |view, _| view.yours().is_empty()),
            "stopping returns every tab"
        );
        let working = thread(AgentState::Working);
        view.update(cx, |view, cx| {
            view.set_thread(working, SurfaceStyle::Glass, cx)
        });
        assert_eq!(phase(cx), None, "the amber leaves with the handover");
    }

    #[gpui::test]
    fn handoff_dock_omits_duplicate_description_when_line_matches_headline(
        cx: &mut TestAppContext,
    ) {
        let mut handing = thread(AgentState::Handoff);
        handing.agent.handover = Some(crate::model::Handover {
            tab: 5,
            line: "Sign in to continue".into(),
        });
        let (view, _host, cx) = open(AgentState::Handoff, cx);
        view.update(cx, |view, cx| {
            view.set_thread(handing, SurfaceStyle::Glass, cx)
        });
        let dock = view
            .read_with(cx, |view, _| view.dock(false))
            .expect("handoff dock");
        assert_eq!(dock.title, "Sign in to continue");
        assert!(
            dock.desc.is_empty(),
            "identical headline and body should not duplicate: {:?}",
            dock.desc
        );
    }
}
