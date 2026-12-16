use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseMoveEvent, Render,
    ScrollDelta, ScrollEvent, SpringConfig, Subscription, Task, TouchPhase, Window, div,
    prelude::*,
};
use woven_primitives::foundation::drag::DragSession;
use woven_primitives::foundation::motion::{self as wp_motion, Spring};
use woven_primitives::foundation::popper::AnchorHandle;
use woven_primitives::foundation::window_ui::WindowUi;

use crate::agents_row::Answer;
use crate::chrome::{self, Chrome, Mode, RailFrame};
use crate::corridor::{HoverCorridor, Verdict};
use crate::drag::{Side, SplitDrag, Zone};
use crate::handoff::{Handoff, Move, Phase};
use crate::layout::{self, Pt, Rect};
use crate::model::{self, AgentState, AgentSummary, Snapshot};
use crate::rail::{self, Bloom, Util, WindowButton};
use crate::sheet::{self, Tray};
use crate::tokens::{Theme, motion};

pub const DRAG_SLOP: f32 = 4.;
pub const RAIL_SPRING: SpringConfig = SpringConfig::new(676., 43., 1.);
pub const RAIL_EPSILON: f32 = 0.25;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabOperation {
    RestoreAddress,
    SaveAddress,
    Mute(bool),
    NewGroup,
    PinSelection,
    CopySelection,
    CloseSelection,
    FolderSelection,
    RenameGroup,
    ToggleGroup,
    Ungroup,
    CloseGroup,
    Tidy,
    Rules,
    Clear,
    CloseBefore,
    CloseAfter,
    CloseOthers,
    Detach,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaOperation {
    Show,
    Play(bool),
    Previous,
    Next,
    Float,
    Mute(bool),
    Volume(u8),
    Dismiss,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskOperation {
    Pin(bool),
    Unread(bool),
    Rename,
    Move,
    Archive,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SheetAction {
    Choose {
        tab: u64,
        range: bool,
        add: bool,
    },
    DropOnRow {
        space: u64,
        from: u64,
        to: u64,
    },
    Operate(u64, TabOperation),
    PinTab(u64),
    CloseTab(u64),
    CloseSplit(u64),
    DuplicateTab(u64),
    CopyUrl(u64),
    RenameTab(u64),
    FavoriteTab(u64),
    MoveTab(u64, u64),
    MoveTabToWindow(u64, u64),
    SplitTab(u64),
    NewTab,
    AdjacentTab(u64),
    Task {
        space: u64,
        agent: Arc<str>,
        action: TaskOperation,
    },
    RenameSpace,
    Projects {
        space: u64,
        project: Option<Arc<str>>,
    },
    MarkTasksRead(u64),
    SetPinsOpen(bool),
    SearchTabs,
    NewSpace,
    NewAgent,
    SwitchSpace(u64),
    ToggleFolder(u64),
    OpenDownload(u64),
    Downloads,
    Reopen(u64),
    History,
    Media(u64, MediaOperation),
    MediaNotice(crate::model::MediaNotice, bool),
    Settings,
    FocusPage,
    DropZone(Option<Side>),
    Split(u64, Side),
    SaveSidebarWidth(f32),
    WindowButton(WindowButton),
}

pub trait Host {
    fn shortcut(&self, _action: &SheetAction, _cx: &App) -> Option<String> {
        None
    }
    fn profile_badge(
        &self,
        _space: u64,
        _theme: &Theme,
        _cx: &App,
    ) -> Option<(crate::icon::Icon, u32)> {
        None
    }
    fn preview_space(&self, _space: u64, _cx: &App) -> Option<Snapshot> {
        None
    }
    fn select(&self, tab: u64, cx: &mut App);
    fn place(&self, frame: RailFrame, cx: &mut App);
    fn preview_media(&self, _tab: u64, _frame: Option<gpui::Bounds<gpui::Pixels>>, _cx: &mut App) {}
    fn focus_agent(&self, agent: &str, tab: Option<u64>, cx: &mut App);
    fn workspace(&self, agent: Option<&str>, cx: &mut App);
    fn handoff(&self, agent: &str, tab: u64, step: Move, cx: &mut App);
    fn answer(&self, agent: &str, answer: Answer, cx: &mut App);
    fn stop(&self, agent: &str, cx: &mut App);
    fn sheet(&self, action: SheetAction, cx: &mut App);
}

pub fn theme_of(window: &Window, cx: &App) -> &'static Theme {
    Theme::of(crate::appearance::app_appearance(cx).is_dark(window.appearance()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenTray {
    pub tray: Tray,
    pub corridor: HoverCorridor,
    pub explicit: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Jump {
    pub query: String,
    pub at: usize,
}

impl Jump {
    pub fn matches<'a>(&self, snapshot: &'a Snapshot) -> Vec<&'a model::SpaceSummary> {
        let query = self.query.trim().to_lowercase();
        (snapshot.spaces.iter())
            .filter(|space| {
                query.is_empty()
                    || space.name.to_lowercase().contains(&query)
                    || space.profile.to_lowercase().contains(&query)
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuTarget {
    Tab(u64),
    Task(Arc<str>),
    Tasks,
    Pins,
    Space,
    Sidebar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabMenu {
    pub target: MenuTarget,
    pub at: Pt,
    pub spaces: bool,
    pub windows: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Morph {
    pub width: f32,
    pub height: f32,
    pub t: f32,
}

impl Morph {
    pub fn alpha(&self) -> f32 {
        rail::label_alpha(self.t)
    }

    pub fn rest(&self) -> f32 {
        rail::rest_alpha(self.t)
    }

    pub fn wide(&self) -> bool {
        rail::wide(self.t)
    }

    pub fn rect(&self) -> Rect {
        layout::rail(self.width, self.height).rect
    }
}

pub fn amber_agent(snapshot: &Snapshot) -> Option<&AgentSummary> {
    (snapshot.agents.iter()).find(|agent| {
        agent.state.amber() || (agent.state == AgentState::Waiting && agent.ask.is_some())
    })
}

pub fn amber_badge(agent: &AgentSummary) -> &'static str {
    match agent.state {
        AgentState::Handoff => "2FA",
        _ => "Ask",
    }
}

#[derive(Default)]
pub(crate) struct ListScroll {
    pub tabs: gpui::ScrollHandle,
    pub pins: gpui::ScrollHandle,
}

struct ListPosition {
    selected: u64,
    tabs: gpui::Point<gpui::Pixels>,
    pins: gpui::Point<gpui::Pixels>,
}

impl ListScroll {
    fn position(&self, selected: u64) -> ListPosition {
        ListPosition {
            selected,
            tabs: self.tabs.offset(),
            pins: self.pins.offset(),
        }
    }

    fn restore(&self, snapshot: &Snapshot, saved: Option<&ListPosition>) -> Option<u64> {
        if let Some(position) = saved {
            self.tabs.set_offset(position.tabs);
            self.pins.set_offset(position.pins);
            if position.selected == snapshot.selected {
                return snapshot.keyed;
            }
        }
        Some(snapshot.keyed.unwrap_or(snapshot.selected))
    }
}

pub(crate) struct Neighbour {
    pub snapshot: Snapshot,
    pub scroll: ListScroll,
    pub reveal: Option<u64>,
}

pub struct WovenShell {
    pub(crate) host: Rc<dyn Host>,
    snapshot: Snapshot,
    chrome: Chrome,
    spring: Spring,
    placed: f32,
    pub(crate) backing: RailFrame,
    workspace: Option<Arc<str>>,
    handoff: Option<Handoff>,
    tray: Option<OpenTray>,
    tray_held: bool,
    tray_close: Option<Task<()>>,
    pressed: Option<(u64, Pt)>,
    drag: Option<SplitDrag>,
    drag_dwell: Option<Task<()>>,
    viewport_height: f32,
    jump: Option<Jump>,
    pub(crate) jump_scroll: gpui::ScrollHandle,
    pub(crate) all_tasks: bool,
    space_scroll: std::collections::HashMap<u64, ListPosition>,
    pub(crate) tab_scroll: ListScroll,
    pub(crate) favorites_scroll: gpui::ScrollHandle,
    pub(crate) reveal: Option<u64>,
    menu: Option<TabMenu>,
    pub(super) media_controls: Option<u64>,
    pub(super) media_hover: Option<crate::media::Hover>,
    bloom: Option<Bloom>,
    bloom_held: bool,
    bloom_close: Option<Task<()>>,
    resize: Option<Entity<DragSession>>,
    resize_from: f32,
    wheel: f32,
    swipe: Option<rail::SpaceSwipe>,
    slide: Spring,
    pub(crate) offset: f32,
    pub(crate) beside: Option<Box<Neighbour>>,
    switching: Option<u64>,
    pub(crate) chip: AnchorHandle,
    pub(crate) tray_trigger: AnchorHandle,
    focus: Option<FocusHandle>,
    ui: Option<Entity<WindowUi>>,
    wants_key: bool,
    active: bool,
    activation: Option<Subscription>,
}

impl WovenShell {
    pub fn new(host: Rc<dyn Host>, snapshot: Snapshot) -> Self {
        let handoff = Handoff::follow(None, &snapshot.agents);
        Self {
            host,
            reveal: Some(snapshot.keyed.unwrap_or(snapshot.selected)),
            snapshot,
            chrome: Chrome::new(),
            spring: Spring::new(RAIL_SPRING, RAIL_EPSILON),
            placed: chrome::COLLAPSED,
            backing: RailFrame::at_rest(chrome::COLLAPSED),
            workspace: None,
            handoff,
            tray: None,
            tray_held: false,
            tray_close: None,
            pressed: None,
            drag: None,
            drag_dwell: None,
            viewport_height: 0.,
            jump: None,
            jump_scroll: gpui::ScrollHandle::new(),
            all_tasks: false,
            space_scroll: Default::default(),
            tab_scroll: ListScroll::default(),
            favorites_scroll: gpui::ScrollHandle::new(),
            menu: None,
            media_controls: None,
            media_hover: None,
            bloom: None,
            bloom_held: false,
            bloom_close: None,
            resize: None,
            resize_from: chrome::COLLAPSED,
            wheel: 0.,
            swipe: None,
            slide: Spring::new(wp_motion::SNAPPY, RAIL_EPSILON),
            offset: 0.,
            beside: None,
            switching: None,
            chip: AnchorHandle::new(),
            tray_trigger: AnchorHandle::new(),
            focus: None,
            ui: None,
            wants_key: false,
            active: false,
            activation: None,
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn workspace(&self) -> Option<&str> {
        self.workspace.as_deref()
    }

    pub fn handoff(&self) -> Option<&Handoff> {
        self.handoff.as_ref()
    }

    pub fn tray(&self) -> Option<Tray> {
        self.tray.map(|open| open.tray)
    }

    pub fn jump(&self) -> Option<&Jump> {
        self.jump.as_ref()
    }

    pub fn menu(&self) -> Option<TabMenu> {
        self.menu.clone()
    }

    pub fn bloom(&self) -> Option<&Bloom> {
        self.bloom.as_ref()
    }

    pub fn drop_zone(&self) -> Zone {
        self.drag.map_or(Zone::Hidden, |drag| drag.zone())
    }

    pub fn agent_pressed(&mut self, agent: &Arc<str>, cx: &mut Context<Self>) {
        let asked = (self.handoff.as_ref())
            .is_some_and(|handoff| handoff.agent == *agent && handoff.phase == Phase::Asked);
        if asked {
            return self.handoff_move(Move::StepIn, cx);
        }
        let tab = (self.snapshot.agent(agent)).and_then(|agent| agent.tab);
        self.workspace = Some(agent.clone());
        self.host.focus_agent(agent, tab, cx);
        cx.notify();
    }

    pub fn answer(&mut self, agent: &str, answer: Answer, cx: &mut Context<Self>) {
        let asks = (self.snapshot.agent(agent)).is_some_and(|agent| agent.ask.is_some());
        if asks {
            self.host.answer(agent, answer, cx);
        }
    }

    pub fn stop_agent(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.host.stop(agent, cx);
        if self.workspace.as_deref() == Some(agent) {
            self.set_workspace(None, cx);
        }
        cx.notify();
    }

    pub fn open_workspace(&mut self, agent: &str, cx: &mut Context<Self>) {
        if let Some(agent) = self.snapshot.agent(agent).map(|agent| agent.id.clone()) {
            self.set_workspace(Some(agent), cx);
        }
    }

    pub fn close_workspace(&mut self, cx: &mut Context<Self>) {
        self.set_workspace(None, cx);
    }

    fn set_workspace(&mut self, agent: Option<Arc<str>>, cx: &mut Context<Self>) {
        if agent == self.workspace {
            return;
        }
        self.workspace = agent;
        self.host.workspace(self.workspace.as_deref(), cx);
        cx.notify();
    }

    pub fn handoff_move(&mut self, step: Move, cx: &mut Context<Self>) {
        let Some(handoff) = self.handoff.clone() else {
            return;
        };
        if step == Move::StepIn {
            self.close_workspace(cx);
        }
        self.host.handoff(&handoff.agent, handoff.tab, step, cx);
        if step == Move::Stop {
            return self.stop_agent(&handoff.agent, cx);
        }
        self.handoff = Some(handoff.step(step));
        cx.notify();
    }

    pub fn act(&mut self, action: SheetAction, cx: &mut Context<Self>) {
        self.close_tray(cx);
        self.menu = None;
        self.host.sheet(action, cx);
        cx.notify();
    }

    pub fn mode(&self) -> Mode {
        self.chrome.mode()
    }

    pub fn expanded(&self) -> bool {
        self.chrome.expanded()
    }

    pub fn panel_width(&self) -> f32 {
        self.placed
    }

    pub fn target_width(&self) -> f32 {
        self.chrome.width()
    }

    pub fn saved_width(&self) -> f32 {
        self.chrome.saved()
    }

    pub fn progress(&self) -> f32 {
        chrome::progress(self.placed, chrome::MIN_EXPANDED)
    }

    pub fn set_saved_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.chrome.set_saved(width);
        cx.notify();
    }

    pub fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        let expanded = !self.chrome.expanded();
        self.set_expanded(expanded, cx);
    }

    fn clear_bloom(&mut self) -> bool {
        self.bloom_held = false;
        self.bloom_close = None;
        self.bloom.take().is_some()
    }

    pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.chrome.expanded() == expanded && !self.chrome.dragging() {
            return;
        }
        self.chrome.set_expanded(expanded);
        self.spring.set(
            self.chrome.width(),
            wp_motion::now(cx),
            wp_motion::still(cx),
        );
        self.tray = None;
        self.tray_close = None;
        self.clear_bloom();
        cx.notify();
    }

    pub fn drag_rail(&mut self, width: f32, cx: &mut Context<Self>) {
        if !self.chrome.dragging() {
            self.tray = None;
            self.clear_bloom();
        }
        self.chrome.drag(width);
        cx.notify();
    }

    pub fn release_rail(&mut self, cx: &mut Context<Self>) {
        if !self.chrome.dragging() {
            return;
        }
        if let Some(width) = self.chrome.release() {
            self.host.sheet(SheetAction::SaveSidebarWidth(width), cx);
        }
        cx.notify();
    }

    pub(crate) fn resize_session(&mut self, cx: &mut Context<Self>) -> Entity<DragSession> {
        self.resize
            .get_or_insert_with(|| cx.new(|_| DragSession::new()))
            .clone()
    }

    pub(crate) fn resize_started(&mut self) {
        self.resize_from = self.chrome.width();
    }

    pub(crate) fn resize_by(&mut self, dx: f32, cx: &mut Context<Self>) {
        self.resize_from += dx;
        self.drag_rail(self.resize_from, cx);
    }

    fn settle_space(&mut self, from: f32, cx: &mut Context<Self>) {
        let now = wp_motion::now(cx);
        self.slide.set(from, now, true);
        self.slide.set(0., now, wp_motion::still(cx));
        self.offset = self.slide.at(now);
        if self.offset == 0. {
            self.beside = None;
        }
        cx.notify();
    }

    fn follow_swipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if wp_motion::still(cx) {
            self.slide.jump(0.);
            self.beside = None;
        }
        self.offset = self.slide.at(wp_motion::now(cx));
        if self.slide.moving() {
            window.request_animation_frame();
        } else if self.offset == 0. {
            self.beside = None;
            self.switching = None;
        }
    }

    fn swipe_space(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        let blocked = self.jump.is_some()
            || self.menu.is_some()
            || self.drag.is_some()
            || self.chrome.dragging()
            || self.tray.is_some();
        if blocked || event.touch_phase == TouchPhase::Cancelled {
            if self.swipe.take().is_some() && self.offset != 0. {
                self.settle_space(self.offset, cx);
            }
            return;
        }
        let now = wp_motion::now(cx);
        match event.touch_phase {
            TouchPhase::Started => self.swipe = Some(rail::SpaceSwipe::new(now)),
            TouchPhase::Moved => {}
            TouchPhase::Cancelled => unreachable!(),
            TouchPhase::Ended => {
                let Some(swipe) = self.swipe.take() else {
                    return;
                };
                if swipe.distance().is_none() {
                    return;
                }
                self.settle_space(self.offset, cx);
                if let Some(step) = swipe.release(now) {
                    self.switching = self.next_space(step);
                    if let Some(id) = self.switching {
                        self.act(SheetAction::SwitchSpace(id), cx);
                    }
                }
                cx.stop_propagation();
                return;
            }
        }
        let Some(swipe) = self.swipe.as_mut() else {
            return;
        };
        swipe.moved(delta.x.into(), delta.y.into());
        let Some(x) = swipe.distance() else { return };
        cx.stop_propagation();
        if wp_motion::still(cx) {
            return;
        }
        let (before, after) = self.snapshot.neighbours();
        let target = if x < 0. { after } else { before }.map(|s| s.id);
        let width = self.placed;
        let distance = if target.is_some() {
            x.clamp(-width, width)
        } else {
            let limit = width * 0.16;
            x * limit / (limit + x.abs())
        };
        if target != self.beside.as_ref().map(|p| p.snapshot.space_id) {
            self.beside = target.and_then(|id| {
                let snapshot = self.host.preview_space(id, cx)?;
                let scroll = ListScroll::default();
                let reveal = scroll.restore(&snapshot, self.space_scroll.get(&id));
                Some(Box::new(Neighbour {
                    snapshot,
                    scroll,
                    reveal,
                }))
            });
        }
        self.slide.jump(distance);
        self.offset = distance;
        cx.notify();
    }

    pub(crate) fn wheel_space(&mut self, delta: f32) -> Option<crate::capsule::SpaceStep> {
        self.wheel += delta;
        let step = match self.wheel {
            wheel if wheel >= sheet::WHEEL_STEP => crate::capsule::SpaceStep::Previous,
            wheel if wheel <= -sheet::WHEEL_STEP => crate::capsule::SpaceStep::Next,
            _ => return None,
        };
        self.wheel = 0.;
        Some(step)
    }

    pub fn press_window_button(
        &mut self,
        button: WindowButton,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        if rail::wide(self.progress()) {
            return self.act(SheetAction::WindowButton(button), cx);
        }
        match &self.bloom {
            None => self.open_bloom(now, cx),
            Some(bloom) if bloom.armed(now) => {
                self.clear_bloom();
                self.act(SheetAction::WindowButton(button), cx);
            }
            Some(_) => {}
        }
    }

    pub fn open_bloom(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.bloom.is_some()
            || rail::wide(self.progress())
            || self.jump.is_some()
            || self.menu.is_some()
        {
            return;
        }
        self.bloom = Some(Bloom::open(now));
        self.bloom_held = false;
        self.bloom_close = None;
        cx.notify();
    }

    pub fn close_bloom(&mut self, cx: &mut Context<Self>) {
        if self.clear_bloom() {
            cx.notify();
        }
    }

    pub fn bloom_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.bloom_held = hovered;
        match hovered {
            true => self.bloom_close = None,
            false => self.close_bloom(cx),
        }
    }

    pub fn seed_left(&mut self, cx: &mut Context<Self>) {
        if self.bloom.is_some() && !self.bloom_held && !self.popup_elsewhere(cx) {
            self.close_bloom_later(cx);
        }
    }

    fn close_bloom_later(&mut self, cx: &mut Context<Self>) {
        if self.bloom.is_none() {
            return;
        }
        self.bloom_close = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(motion::CORRIDOR).await;
            shell
                .update(cx, |shell, cx| {
                    shell.bloom_close = None;
                    if !shell.bloom_held && shell.bloom.take().is_some() {
                        cx.notify();
                    }
                })
                .ok();
        }));
    }

    pub fn find_space(&mut self, cx: &mut Context<Self>) {
        if self.jump.is_some() {
            return self.close_jump(true, cx);
        }
        let at = (self.snapshot.spaces.iter())
            .position(|space| space.id == self.snapshot.space_id)
            .unwrap_or(0);
        self.jump_scroll.scroll_to_item(at);
        self.jump = Some(Jump {
            query: String::new(),
            at,
        });
        self.menu = None;
        self.tray = None;
        self.clear_bloom();
        self.wants_key = true;
        cx.notify();
    }

    pub fn close_jump(&mut self, give_back: bool, cx: &mut Context<Self>) {
        if self.jump.take().is_none() {
            return;
        }
        if give_back {
            self.host.sheet(SheetAction::FocusPage, cx);
        }
        cx.notify();
    }

    pub fn jump_key(&mut self, key: &str, typed: Option<&str>, cx: &mut Context<Self>) {
        let Some(mut jump) = self.jump.take() else {
            return;
        };
        let count = jump.matches(&self.snapshot).len();
        match key {
            "escape" => {
                self.jump = Some(jump);
                return self.close_jump(true, cx);
            }
            "enter" => {
                let picked = jump
                    .matches(&self.snapshot)
                    .get(jump.at)
                    .map(|space| space.id);
                self.jump = Some(jump);
                if let Some(id) = picked {
                    self.close_jump(true, cx);
                    self.act(SheetAction::SwitchSpace(id), cx);
                }
                return;
            }
            "home" => jump.at = 0,
            "end" => jump.at = count.saturating_sub(1),
            "pageup" => jump.at = jump.at.saturating_sub(sheet::JUMP_ROWS),
            "pagedown" => jump.at = (jump.at + sheet::JUMP_ROWS).min(count.saturating_sub(1)),
            "up" => jump.at = jump.at.saturating_sub(1),
            "down" => jump.at = (jump.at + 1).min(count.saturating_sub(1)),
            "backspace" => {
                if jump.query.pop().is_some() {
                    jump.at = 0;
                }
            }
            _ => {
                let typed: String = (typed.unwrap_or_default().chars())
                    .filter(|c| !c.is_control())
                    .collect();
                if !typed.is_empty() {
                    jump.query.push_str(&typed);
                    jump.at = 0;
                }
            }
        }
        self.jump_scroll.scroll_to_item(jump.at);
        self.jump = Some(jump);
        cx.notify();
    }

    pub(crate) fn handle_jump_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.jump.is_none() {
            return false;
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            if keystroke.modifiers.shift && keystroke.key == "s" {
                self.close_jump(true, cx);
                cx.stop_propagation();
                return true;
            }
            return false;
        }
        self.jump_key(&keystroke.key, keystroke.key_char.as_deref(), cx);
        cx.stop_propagation();
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.tray.is_some() && event.keystroke.key == "escape" {
            self.close_tray(cx);
            cx.stop_propagation();
            return;
        }
        if self.menu.is_some() && event.keystroke.key == "escape" {
            self.close_menu(cx);
            cx.stop_propagation();
            return;
        }
        if self.bloom.is_some() && event.keystroke.key == "escape" {
            self.close_bloom(cx);
            cx.stop_propagation();
            return;
        }
        if self.jump.is_none()
            && event.keystroke.key == "escape"
            && self.media_controls.take().is_some()
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        self.handle_jump_key(event, cx);
    }

    pub fn open_menu(&mut self, tab: u64, at: Pt, cx: &mut Context<Self>) {
        self.show_menu(MenuTarget::Tab(tab), at, cx)
    }

    pub(crate) fn show_menu(&mut self, target: MenuTarget, at: Pt, cx: &mut Context<Self>) {
        self.menu = Some(TabMenu {
            target,
            at,
            spaces: false,
            windows: false,
        });
        self.tray = None;
        self.clear_bloom();
        self.wants_key = true;
        cx.notify();
    }

    pub fn menu_spaces(&mut self, spaces: bool, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut() {
            menu.spaces = spaces;
            cx.notify();
        }
    }

    pub fn menu_windows(&mut self, windows: bool, cx: &mut Context<Self>) {
        if let Some(menu) = self.menu.as_mut() {
            menu.windows = windows;
            cx.notify();
        }
    }

    fn popup_elsewhere(&self, cx: &App) -> bool {
        (self.ui.as_ref()).is_some_and(|ui| !ui.read(cx).adopted().is_empty())
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn reveal_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        self.set_expanded(true, cx);
        self.reveal = Some(tab);
        cx.notify();
    }

    pub fn set_snapshot(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) -> bool {
        if snapshot == self.snapshot {
            return false;
        }
        if self.media_hover.as_ref().is_some_and(|hover| {
            snapshot.space_id != self.snapshot.space_id
                || snapshot.selected != self.snapshot.selected
                || !snapshot
                    .media
                    .iter()
                    .any(|source| source.tab == hover.tab && source.video)
        }) {
            self.clear_media_hover(cx);
        }
        self.media_controls = self.media_controls.filter(|tab| {
            snapshot.space_id == self.snapshot.space_id
                && snapshot.media.iter().any(|source| source.tab == *tab)
        });
        if snapshot.personal_profile != self.snapshot.personal_profile {
            self.favorites_scroll = gpui::ScrollHandle::new();
            self.all_tasks = false;
            self.menu = None;
        }
        let switched = snapshot.space_id != self.snapshot.space_id;
        let mut outgoing = None;
        if switched {
            self.menu = None;
            self.swipe = None;
            let old = std::mem::take(&mut self.tab_scroll);
            self.space_scroll
                .insert(self.snapshot.space_id, old.position(self.snapshot.selected));
            if self.switching.take() == Some(snapshot.space_id)
                && self.offset != 0.
                && !wp_motion::still(cx)
            {
                outgoing = Some(old);
            } else {
                self.slide.jump(0.);
                self.offset = 0.;
                self.beside = None;
            }
            self.space_scroll
                .retain(|id, _| snapshot.spaces.iter().any(|space| space.id == *id));
            let saved = self.space_scroll.remove(&snapshot.space_id);
            self.reveal = self.tab_scroll.restore(&snapshot, saved.as_ref());
        } else if snapshot.selected != self.snapshot.selected
            || snapshot.keyed != self.snapshot.keyed
        {
            self.reveal = Some(snapshot.keyed.unwrap_or(snapshot.selected));
        }
        let old = std::mem::replace(&mut self.snapshot, snapshot);
        if let Some(scroll) = outgoing {
            self.beside = Some(Box::new(Neighbour {
                snapshot: old,
                scroll,
                reveal: None,
            }));
            self.settle_space(self.offset - self.offset.signum() * self.placed, cx);
        }
        self.handoff = Handoff::follow(self.handoff.take(), &self.snapshot.agents);
        let gone =
            (self.workspace.as_deref()).is_some_and(|agent| self.snapshot.agent(agent).is_none());
        if gone {
            self.set_workspace(None, cx);
        }
        if self.menu.as_ref().is_some_and(|menu| match &menu.target {
            MenuTarget::Tab(id) => {
                *id != model::NEW_TAB
                    && !self.snapshot.tabs.iter().any(|tab| tab.id == *id)
                    && !self.snapshot.folders.iter().any(|folder| folder.id == *id)
            }
            MenuTarget::Task(id) => self.snapshot.hide_tasks || self.snapshot.agent(id).is_none(),
            MenuTarget::Tasks => self.snapshot.hide_tasks || self.snapshot.agents.is_empty(),
            MenuTarget::Pins => self.snapshot.hide_pins,
            _ => false,
        }) {
            self.menu = None;
        }
        cx.notify();
        true
    }

    pub(crate) fn morph(&self) -> Morph {
        Morph {
            width: self.placed,
            height: self.viewport_height,
            t: self.progress(),
        }
    }

    pub(crate) fn sheet_rect(&self) -> Rect {
        self.morph().rect()
    }

    pub fn foot_rect(&self, tray: Tray) -> Rect {
        let morph = self.morph();
        let util = match tray {
            Tray::Downloads => Util::Downloads,
            Tray::History => Util::History,
        };
        rail::utility_rect(util, morph.width, morph.height, morph.t)
    }

    pub fn tray_rect(&self, tray: Tray) -> Rect {
        let rows = sheet::tray_rows(&self.snapshot, tray);
        let morph = self.morph();
        match morph.wide() {
            true => sheet::tray_rect(morph.rect(), rows, morph.t),
            false => rail::popover(self.foot_rect(tray), sheet::tray_card(rows)),
        }
    }

    pub fn close_tray(&mut self, cx: &mut Context<Self>) {
        self.tray_close = None;
        self.tray_held = false;
        if self.tray.take().is_some() {
            cx.notify();
        }
    }

    pub fn open_tray(&mut self, tray: Tray, cx: &mut Context<Self>) {
        let icon = self.foot_rect(tray);
        let at = Pt::new(icon.x + icon.width / 2., icon.y + icon.height / 2.);
        self.show_tray(tray, at, Instant::now(), true, cx);
    }

    fn show_tray(
        &mut self,
        tray: Tray,
        at: Pt,
        now: Instant,
        explicit: bool,
        cx: &mut Context<Self>,
    ) {
        let target = self.tray_rect(tray);
        self.tray = Some(OpenTray {
            tray,
            corridor: HoverCorridor::new(at, target, now),
            explicit,
        });
        self.tray_held = false;
        self.tray_close = None;
        self.clear_bloom();
        cx.notify();
    }

    pub fn toggle_tray(&mut self, tray: Tray, at: Pt, now: Instant, cx: &mut Context<Self>) {
        if self
            .tray
            .is_some_and(|open| open.tray == tray && open.explicit)
        {
            self.tray = None;
            cx.notify();
            return;
        }
        self.show_tray(tray, at, now, true, cx);
    }

    pub fn foot_hovered(&mut self, tray: Tray, at: Pt, now: Instant, cx: &mut Context<Self>) {
        if self.jump.is_some() || self.menu.is_some() {
            return;
        }
        self.tray_close = None;
        if let Some(open) = self.tray {
            if open.explicit || open.tray == tray {
                return;
            }
            if open.corridor.holds(at, now) {
                return;
            }
        }
        self.show_tray(tray, at, now, false, cx);
    }

    pub fn pointer_moved(&mut self, at: Pt, now: Instant, cx: &mut Context<Self>) {
        if self.bloom.is_some() && !self.bloom_held && !rail::bloom(rail::OS).contains(at) {
            self.close_bloom(cx);
        }
        let Some(mut open) = self.tray.filter(|open| !open.explicit) else {
            return;
        };
        let over_own = self.foot_rect(open.tray).contains(at);
        match (open.corridor.track(at, now), over_own) {
            (Verdict::Left, false) => {
                self.tray = None;
                cx.notify();
            }
            (Verdict::Left, true) => {
                open.corridor = HoverCorridor::new(at, open.corridor.target(), now);
                self.tray = Some(open);
            }
            _ => self.tray = Some(open),
        }
    }

    pub fn tray_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.tray_held = hovered;
        match hovered {
            true => self.tray_close = None,
            false => self.close_tray_later(cx),
        }
    }

    pub(crate) fn rail_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let popover = self.tray.is_some();
        if !hovered && popover && !self.tray_held {
            self.close_tray_later(cx);
        }
        if !hovered && self.bloom.is_some() && !self.bloom_held && !self.popup_elsewhere(cx) {
            self.close_bloom_later(cx);
        }
    }

    fn close_tray_later(&mut self, cx: &mut Context<Self>) {
        if !self.tray.is_some_and(|open| !open.explicit) {
            return;
        }
        self.tray_close = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(motion::CORRIDOR).await;
            shell
                .update(cx, |shell, cx| {
                    shell.tray_close = None;
                    if !shell.tray_held && shell.tray.take().is_some() {
                        cx.notify();
                    }
                })
                .ok();
        }));
    }

    pub fn press(&mut self, tab: u64, at: Pt) {
        self.pressed = Some((tab, at));
    }

    pub fn drag_to(&mut self, at: Pt, now: Instant, cx: &mut Context<Self>) {
        let Some((tab, from)) = self.pressed else {
            return;
        };
        if self.drag.is_none() {
            if (at.x - from.x).abs().max((at.y - from.y).abs()) < DRAG_SLOP {
                return;
            }
            if !self.snapshot.can_split(tab) {
                return;
            }
            let width = match self.snapshot.window_width > 0. {
                true => self.snapshot.window_width,
                false => f32::INFINITY,
            };
            self.drag = Some(SplitDrag::start(tab, self.sheet_rect(), width));
        }
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let before = drag.zone();
        let zone = drag.moved(at, now);
        if let Zone::Pending(_, wait) = zone {
            self.drag_dwell = Some(cx.spawn(async move |shell, cx| {
                cx.background_executor().timer(wait).await;
                shell
                    .update(cx, |shell, cx| shell.drag_dwelt(Instant::now(), cx))
                    .ok();
            }));
        }
        self.tell_zone(before, zone, cx);
    }

    pub fn drag_dwelt(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let before = drag.zone();
        let zone = drag.dwell_elapsed(now);
        self.tell_zone(before, zone, cx);
    }

    fn tell_zone(&mut self, before: Zone, zone: Zone, cx: &mut Context<Self>) {
        let shown = |zone: Zone| match zone {
            Zone::Shown(side) => Some(side),
            Zone::Hidden | Zone::Pending(..) => None,
        };
        if shown(before) != shown(zone) {
            self.host.sheet(SheetAction::DropZone(shown(zone)), cx);
            cx.notify();
        }
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        self.pressed = None;
        self.drag_dwell = None;
        let Some(drag) = self.drag.take() else {
            return;
        };
        if let Some((tab, side)) = drag.drop() {
            self.host.sheet(SheetAction::DropZone(None), cx);
            self.host.sheet(SheetAction::Split(tab, side), cx);
        }
        cx.notify();
    }

    pub(crate) fn select(
        &self,
        tab: u64,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let host = self.host.clone();
        move |event, _, cx| {
            let mods = event.modifiers();
            if mods.platform || mods.shift {
                host.sheet(
                    SheetAction::Choose {
                        tab,
                        range: mods.shift,
                        add: mods.platform,
                    },
                    cx,
                );
            } else {
                host.select(tab, cx)
            }
        }
    }

    fn follow_width(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = wp_motion::now(cx);
        let still = wp_motion::still(cx) || self.chrome.dragging();
        let target = self.chrome.width();
        self.spring.set(target, now, still);
        let width = self.spring.at(now);
        let width = width.clamp(chrome::COLLAPSED, chrome::MAX_EXPANDED);
        let reached = if self.placed < target {
            width >= target
        } else {
            width <= target
        };
        let width = if reached {
            self.spring.jump(target);
            target
        } else {
            width
        };
        let animation_width = self.spring.moving().then(|| {
            window.request_animation_frame();
            self.chrome.saved().max(self.placed).max(width)
        });
        let backing = RailFrame {
            width: if cfg!(target_os = "macos") && animation_width.is_some() {
                width.min(self.placed)
            } else {
                width
            },
            animation_width,
        };
        self.placed = width;
        if backing != self.backing {
            self.backing = backing;
            self.host.place(backing, cx);
        }
    }
}

impl Render for WovenShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = if self.snapshot.private {
            Theme::of(true)
        } else {
            theme_of(window, cx)
        };
        self.viewport_height = window.viewport_size().height.into();
        self.follow_width(window, cx);
        self.follow_swipe(window, cx);
        if self.media_hover.is_some()
            && (!self.expanded()
                || self.viewport_height < 480.
                || self.menu.is_some()
                || self.swipe.is_some()
                || self.jump.is_some()
                || self.drag.is_some())
        {
            self.clear_media_hover(cx);
        }
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        if self.activation.is_none() {
            self.activation = Some(cx.observe_window_activation(window, |shell, window, cx| {
                shell.active = window.is_window_active();
                if !shell.active {
                    shell.clear_media_hover(cx);
                }
                if !shell.active && !shell.popup_elsewhere(cx) {
                    shell.close_jump(false, cx);
                    shell.close_menu(cx);
                    shell.close_bloom(cx);
                }
            }));
        }
        self.ui.get_or_insert_with(|| WindowUi::of(window, cx));
        if std::mem::take(&mut self.wants_key) {
            let shell = cx.entity().downgrade();
            let focus = focus.clone();
            window.defer(cx, move |window, cx| {
                let here = shell.read_with(cx, |shell, cx| !shell.popup_elsewhere(cx));
                if here.unwrap_or(false) {
                    window.activate_window();
                    if shell
                        .read_with(cx, |shell, _| shell.jump.is_some())
                        .unwrap_or(false)
                    {
                        window.focus(&focus, cx);
                    }
                }
            });
        }
        let morph = self.morph();
        let session = self.resize_session(cx);
        let rail = self.rail(theme, morph, session, cx);
        let owner = cx.weak_entity();
        let drag = gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let rail = owner.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        _ = rail.update(cx, |shell, cx| shell.swipe_space(event, cx));
                    }
                });
                let moved = owner.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture
                        && event.pressed_button == Some(MouseButton::Left)
                    {
                        let at = Pt::new(event.position.x.into(), event.position.y.into());
                        _ = moved.update(cx, |me, cx| me.drag_to(at, Instant::now(), cx));
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Capture && event.button == MouseButton::Left {
                        _ = owner.update(cx, |me, cx| me.release(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0();
        div()
            .id("woven-shell")
            .key_context("Browser")
            .children(crate::probe::frame())
            .track_focus(&focus)
            .size_full()
            .relative()
            .on_key_down(cx.listener(Self::key_down))
            .on_hover(cx.listener(|shell, hovered: &bool, _, cx| shell.rail_hovered(*hovered, cx)))
            .on_mouse_move(cx.listener(|shell, event: &MouseMoveEvent, _, cx| {
                let at = Pt::new(event.position.x.into(), event.position.y.into());
                if event.pressed_button.is_none() {
                    shell.pointer_moved(at, Instant::now(), cx);
                }
            }))
            .child(drag)
            .child(rail)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use gpui::{
        Bounds, Modifiers, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext, point,
        px, size,
    };

    use super::*;
    use crate::glass::{self, Plate};
    use crate::model::{
        AgentState, AgentSummary as Agent, Ask, Handover, SurfaceStyle, TabInfo, Tier,
    };
    use woven_primitives as wp;
    use wp::foundation::overlay::{
        InWindowHost, OverlayFrame, OverlayHost, OverlaySpec, OverlaySurface,
    };
    use wp::test_support::keys;

    #[derive(Default)]
    struct Recorder {
        placed: RefCell<Vec<RailFrame>>,
        selected: RefCell<Vec<u64>>,
        focused: RefCell<Vec<(String, Option<u64>)>>,
        workspaces: RefCell<Vec<Option<String>>>,
        handoffs: RefCell<Vec<(String, u64, Move)>>,
        answers: RefCell<Vec<(String, Answer)>>,
        stops: RefCell<Vec<String>>,
        sheet: RefCell<Vec<SheetAction>>,
    }

    impl Host for Recorder {
        fn select(&self, tab: u64, _: &mut App) {
            self.selected.borrow_mut().push(tab);
        }

        fn place(&self, frame: RailFrame, _: &mut App) {
            self.placed.borrow_mut().push(frame);
        }

        fn focus_agent(&self, agent: &str, tab: Option<u64>, _: &mut App) {
            self.focused.borrow_mut().push((agent.into(), tab));
        }

        fn workspace(&self, agent: Option<&str>, _: &mut App) {
            self.workspaces.borrow_mut().push(agent.map(Into::into));
        }

        fn handoff(&self, agent: &str, tab: u64, step: Move, _: &mut App) {
            self.handoffs.borrow_mut().push((agent.into(), tab, step));
        }

        fn answer(&self, agent: &str, answer: Answer, _: &mut App) {
            self.answers.borrow_mut().push((agent.into(), answer));
        }

        fn stop(&self, agent: &str, _: &mut App) {
            self.stops.borrow_mut().push(agent.into());
        }

        fn sheet(&self, action: SheetAction, _: &mut App) {
            self.sheet.borrow_mut().push(action);
        }
    }

    thread_local! {
        static PLATES: RefCell<Vec<Plate>> = RefCell::default();
    }

    fn record(_: &Window, plate: Plate) -> bool {
        PLATES.with_borrow_mut(|plates| plates.push(plate));
        true
    }

    fn tab(id: u64, title: &str, url: &str, pinned: bool) -> TabInfo {
        TabInfo {
            id,
            title: title.into(),
            url: url.into(),
            pinned,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            space: "Nordic Bank".into(),
            tabs: vec![
                tab(1, "Docs", "https://docs.example", false),
                tab(2, "Mail", "https://mail.example", false),
                tab(3, "News", "", false),
            ],
            selected: 1,
            ..Default::default()
        }
    }

    fn open(
        cx: &mut TestAppContext,
        snapshot: Snapshot,
    ) -> (
        gpui::Entity<WovenShell>,
        Rc<Recorder>,
        &mut VisualTestContext,
    ) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let host = Rc::new(Recorder::default());
        let shell_host: Rc<dyn Host> = host.clone();
        let (shell, cx) = cx.add_window_view(|_, _| WovenShell::new(shell_host, snapshot));
        cx.run_until_parked();
        (shell, host, cx)
    }

    fn frame(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) {
        shell.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    fn width(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) -> f32 {
        shell.read_with(cx, |shell, _| shell.panel_width())
    }

    fn mode(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) -> Mode {
        shell.read_with(cx, |shell, _| shell.mode())
    }

    fn expand(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) {
        shell.update(cx, |shell, cx| shell.set_expanded(true, cx));
        frame(shell, cx);
        assert_eq!(width(shell, cx), chrome::EXPANDED);
    }

    fn center(id: &str) -> gpui::Point<gpui::Pixels> {
        let mark = crate::probe::find(id).unwrap_or_else(|| panic!("no {id} drawn"));
        let (x, y) = mark.center();
        point(px(x), px(y))
    }

    pub(crate) fn drawn<V: 'static>(
        label: &str,
        view: &gpui::Entity<V>,
        cx: &mut VisualTestContext,
    ) -> bool {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT
            .take()
            .iter()
            .any(|built| built == label)
    }

    #[gpui::test]
    fn the_rail_rests_at_48_and_the_toggle_widens_it_in_place(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (shell, host, cx) = open(cx, snapshot());
        assert_eq!(mode(&shell, cx), Mode::Collapsed);
        assert_eq!(width(&shell, cx), chrome::COLLAPSED);
        assert!(drawn("Expand Sidebar", &shell, cx));
        cx.simulate_click(center("woven-sheet-pin"), Modifiers::none());
        frame(&shell, cx);
        assert_eq!(mode(&shell, cx), Mode::Expanded);
        assert_eq!(width(&shell, cx), chrome::EXPANDED);
        assert!(drawn("Collapse Sidebar", &shell, cx));
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        frame(&shell, cx);
        assert_eq!(width(&shell, cx), chrome::COLLAPSED);
        assert_eq!(
            *host.placed.borrow(),
            [
                RailFrame::at_rest(chrome::EXPANDED),
                RailFrame::at_rest(chrome::COLLAPSED)
            ],
            "the host hears each width once"
        );
    }

    #[gpui::test]
    fn the_morph_springs_over_frames_without_idle_frames(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, snapshot());
        cx.update(|_, cx| cx.set_reduce_motion(false));
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(70));
        frame(&shell, cx);
        let mid = width(&shell, cx);
        assert!(
            mid > chrome::COLLAPSED && mid < chrome::EXPANDED,
            "mid-morph the rail is between its widths, not {mid}"
        );
        for _ in 0..30 {
            cx.executor().advance_clock(Duration::from_millis(16));
            frame(&shell, cx);
        }
        assert_eq!(width(&shell, cx), chrome::EXPANDED);
        let placed = host.placed.borrow().len();
        cx.executor().advance_clock(Duration::from_secs(2));
        frame(&shell, cx);
        assert_eq!(
            host.placed.borrow().len(),
            placed,
            "a resting rail places nothing"
        );
        assert!(
            host.placed
                .borrow()
                .windows(2)
                .all(|pair| pair[0].width <= pair[1].width),
            "the rail never overshoots: {:?}",
            host.placed.borrow()
        );
    }

    #[gpui::test]
    fn the_rail_tracks_each_frame_and_reverses_without_resizing_its_mac_window(
        cx: &mut TestAppContext,
    ) {
        let (shell, host, cx) = open(cx, snapshot());
        cx.update(|_, cx| cx.set_reduce_motion(false));
        let tick = |cx: &mut VisualTestContext| {
            cx.executor().advance_clock(Duration::from_millis(16));
            frame(&shell, cx);
            width(&shell, cx)
        };
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        let mut previous = chrome::COLLAPSED;
        for _ in 0..4 {
            let current = tick(cx);
            assert!(current > previous && current - previous < 42.);
            let backing = *host.placed.borrow().last().unwrap();
            assert_eq!(backing.animation_width, Some(chrome::EXPANDED));
            if cfg!(target_os = "macos") {
                assert_eq!(backing.window_width(), chrome::EXPANDED);
                assert_eq!(
                    backing.width, previous,
                    "the glass stays under the painted rail"
                );
            }
            previous = current;
        }
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        for _ in 0..13 {
            let current = tick(cx);
            assert!((chrome::COLLAPSED..chrome::EXPANDED).contains(&current));
            assert!((current - previous).abs() < 42.);
            previous = current;
        }
        assert_eq!(previous, chrome::COLLAPSED);
        let frames = host.placed.borrow();
        assert_eq!(frames.last(), Some(&RailFrame::at_rest(chrome::COLLAPSED)));
        assert!(
            frames[..frames.len() - 1]
                .iter()
                .all(|f| f.animation_width == Some(chrome::EXPANDED))
        );
    }

    #[gpui::test]
    fn reduce_motion_finishes_a_moving_rail_on_the_next_draw(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, snapshot());
        cx.update(|_, cx| cx.set_reduce_motion(false));
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        cx.executor().advance_clock(Duration::from_millis(40));
        frame(&shell, cx);
        assert!(width(&shell, cx) < chrome::EXPANDED);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        frame(&shell, cx);
        assert_eq!(width(&shell, cx), chrome::EXPANDED);
        assert_eq!(
            host.placed.borrow().last(),
            Some(&RailFrame::at_rest(chrome::EXPANDED))
        );
    }

    #[gpui::test]
    fn a_drag_resizes_live_and_snaps_on_release(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, snapshot());
        expand(&shell, cx);
        shell.update(cx, |shell, cx| {
            shell.resize_started();
            shell.resize_by(-60., cx);
            shell.resize_by(-40., cx);
        });
        frame(&shell, cx);
        assert_eq!(width(&shell, cx), 160., "the column follows the pointer");
        shell.update(cx, |shell, cx| shell.resize_by(-30., cx));
        shell.update(cx, |shell, cx| shell.release_rail(cx));
        frame(&shell, cx);
        assert_eq!(mode(&shell, cx), Mode::Collapsed, "under 140 px folds it");
        assert_eq!(width(&shell, cx), chrome::COLLAPSED);
        assert!(host.sheet.borrow().is_empty(), "folding saves no width");
        expand(&shell, cx);
        shell.update(cx, |shell, cx| {
            shell.resize_started();
            shell.resize_by(30., cx);
            shell.resize_by(20., cx);
            shell.release_rail(cx);
        });
        frame(&shell, cx);
        assert_eq!(width(&shell, cx), 310.);
        assert_eq!(*host.sheet.borrow(), [SheetAction::SaveSidebarWidth(310.)]);
        shell.update(cx, |shell, cx| {
            shell.resize_started();
            shell.resize_by(-160., cx);
            shell.release_rail(cx);
        });
        frame(&shell, cx);
        assert_eq!(width(&shell, cx), chrome::MIN_EXPANDED, "150 px clamps up");
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        shell.update(cx, |shell, cx| shell.toggle_rail(cx));
        frame(&shell, cx);
        assert_eq!(
            width(&shell, cx),
            chrome::MIN_EXPANDED,
            "the toggle reopens to it"
        );
    }

    fn controls() -> Snapshot {
        Snapshot {
            window_buttons: true,
            ..snapshot()
        }
    }

    #[gpui::test]
    fn the_corner_bloom_arms_before_a_click_can_close_the_window(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (shell, host, cx) = open(cx, controls());
        let seed = center("woven-window-controls");
        cx.simulate_mouse_move(point(px(600.), px(600.)), None, Modifiers::none());
        shell.update(cx, |shell, cx| shell.close_bloom(cx));
        frame(&shell, cx);
        assert!(
            crate::probe::find("woven-corner-bloom").is_none(),
            "closed, it draws nothing"
        );
        cx.simulate_mouse_move(seed, None, Modifiers::none());
        frame(&shell, cx);
        assert!(
            shell.read_with(cx, |shell, _| shell.bloom().is_some()),
            "hovering the seed blooms it"
        );
        shell.update(cx, |shell, cx| shell.close_bloom(cx));
        cx.simulate_mouse_move(point(px(600.), px(600.)), None, Modifiers::none());
        frame(&shell, cx);
        let start = Instant::now();
        let press = |at: Duration, cx: &mut VisualTestContext| {
            shell.update(cx, |shell, cx| {
                shell.press_window_button(WindowButton::Close, start + at, cx)
            });
            frame(&shell, cx);
        };
        press(Duration::ZERO, cx);
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_some()));
        assert!(
            host.sheet.borrow().is_empty(),
            "the first press only blooms"
        );
        assert!(
            crate::probe::find("woven-corner-bloom").is_some(),
            "the bloom draws its lozenge"
        );
        press(Duration::from_millis(60), cx);
        assert!(
            host.sheet.borrow().is_empty(),
            "a reflexive second click inside the arming window does nothing"
        );
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_some()));
        press(rail::ARMING + Duration::from_millis(1), cx);
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::WindowButton(WindowButton::Close)]
        );
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_none()));
        assert!(crate::probe::find("woven-corner-bloom").is_none());
        expand(&shell, cx);
        shell.update(cx, |shell, cx| {
            shell.press_window_button(WindowButton::Minimize, start, cx)
        });
        assert_eq!(
            host.sheet.borrow().last(),
            Some(&SheetAction::WindowButton(WindowButton::Minimize)),
            "open, the controls are permanent and act at once"
        );
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_none()));
    }

    #[gpui::test]
    fn the_corner_bloom_ignores_outer_margins_and_closes_after_leaving_the_seed(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        let (shell, _, cx) = open(cx, controls());
        let seed = center("woven-window-controls");
        cx.simulate_mouse_move(point(px(600.), px(600.)), None, Modifiers::none());
        shell.update(cx, |shell, cx| shell.close_bloom(cx));
        frame(&shell, cx);
        cx.simulate_mouse_move(point(px(4.), px(4.)), None, Modifiers::none());
        frame(&shell, cx);
        assert!(
            shell.read_with(cx, |shell, _| shell.bloom().is_none()),
            "crossing the outer head margin must not stick the bloom open"
        );
        cx.simulate_mouse_move(seed, None, Modifiers::none());
        frame(&shell, cx);
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_some()));
        cx.simulate_mouse_move(point(px(600.), px(600.)), None, Modifiers::none());
        frame(&shell, cx);
        cx.executor()
            .advance_clock(motion::CORRIDOR + Duration::from_millis(20));
        cx.run_until_parked();
        frame(&shell, cx);
        assert!(
            shell.read_with(cx, |shell, _| shell.bloom().is_none()),
            "leaving the seed without entering the lozenge closes the bloom"
        );
    }

    #[gpui::test]
    fn hover_never_evicts_an_open_jump_list_or_tab_menu(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, controls());
        let now = Instant::now();
        shell.update(cx, |shell, cx| {
            shell.find_space(cx);
            shell.open_bloom(now, cx);
            shell.foot_hovered(Tray::Downloads, Pt::new(24., 700.), now, cx);
        });
        assert!(shell.read_with(cx, |shell, _| shell.jump().is_some()));
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_none()));
        assert!(shell.read_with(cx, |shell, _| shell.tray().is_none()));
        shell.update(cx, |shell, cx| {
            shell.close_jump(false, cx);
            shell.open_menu(1, Pt::new(24., 100.), cx);
            shell.open_bloom(now, cx);
            shell.foot_hovered(Tray::History, Pt::new(24., 700.), now, cx);
        });
        assert!(shell.read_with(cx, |shell, _| shell.menu().is_some()));
        assert!(shell.read_with(cx, |shell, _| shell.bloom().is_none()));
        assert!(shell.read_with(cx, |shell, _| shell.tray().is_none()));
    }

    #[gpui::test]
    fn releasing_a_drag_at_min_expanded_does_not_jump_progress(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, snapshot());
        shell.update(cx, |shell, cx| {
            shell.set_saved_width(chrome::MAX_EXPANDED, cx);
            shell.drag_rail(chrome::MIN_EXPANDED, cx);
        });
        frame(&shell, cx);
        let before = shell.read_with(cx, |shell, _| shell.progress());
        shell.update(cx, |shell, cx| shell.release_rail(cx));
        frame(&shell, cx);
        let after = shell.read_with(cx, |shell, _| shell.progress());
        assert_eq!((before, after), (1., 1.));
    }

    #[gpui::test]
    fn without_window_buttons_the_corner_stays_empty(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (shell, host, cx) = open(cx, snapshot());
        frame(&shell, cx);
        assert!(crate::probe::find("woven-window-controls").is_none());
        shell.update(cx, |shell, cx| {
            shell.press_window_button(WindowButton::Close, Instant::now(), cx)
        });
        frame(&shell, cx);
        assert!(crate::probe::find("woven-corner-bloom").is_none());
        assert!(host.sheet.borrow().is_empty());
    }

    fn favorites() -> Snapshot {
        Snapshot {
            favorites: vec![1, 2],
            ..snapshot()
        }
    }

    #[gpui::test]
    fn bare_favorites_at_48_px_select_and_open_their_menu(cx: &mut TestAppContext) {
        cx.update(crate::skin::init);
        crate::probe::enable();
        let (shell, host, cx) = open(cx, favorites());
        frame(&shell, cx);
        let mark = crate::probe::find("woven-favorite-2").expect("favorites draw at 48 px");
        assert!(
            f32::from(mark.bounds.right()) <= chrome::COLLAPSED,
            "the bare grid fits the collapsed column"
        );
        assert_eq!(f32::from(mark.bounds.size.width), rail::QUADRANT);
        cx.simulate_click(center("woven-favorite-2"), Modifiers::none());
        assert_eq!(*host.selected.borrow(), [2]);
        let at = center("woven-favorite-1");
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Right,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Right,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
        });
        cx.run_until_parked();
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.menu().map(|menu| menu.target)),
            Some(MenuTarget::Tab(1))
        );
        assert!(drawn("Close Tab", &shell, cx));
        assert!(crate::probe::find("woven-menu-0").is_some());
    }

    #[gpui::test]
    fn a_resting_rail_creates_no_overlay_state(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, spaced());
        frame(&shell, cx);
        let before = wp::foundation::bind::keyed_creations();
        for _ in 0..3 {
            frame(&shell, cx);
        }
        expand(&shell, cx);
        frame(&shell, cx);
        assert_eq!(
            wp::foundation::bind::keyed_creations(),
            before,
            "closed tooltips, popovers, the bloom and the menu hold nothing"
        );
    }

    #[gpui::test]
    fn the_rail_draws_its_sections(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with(vec![handing(9)]));
        for label in [
            "Expand Sidebar",
            "New Tab",
            "Downloads",
            "History",
            "Settings",
        ] {
            assert!(drawn(label, &shell, cx), "no {label} at 48 px");
        }
        assert!(!drawn("Stage Overview", &shell, cx));
        assert!(!drawn("Tasks", &shell, cx), "labels wait for the open rail");
        expand(&shell, cx);
        for label in ["Collapse Sidebar", "Tasks", "Search Tabs", "Needs you"] {
            assert!(drawn(label, &shell, cx), "no {label} open");
        }
        assert!(
            !drawn("Step In", &shell, cx),
            "the handoff waits in the thread"
        );
        shell.update(cx, |shell, cx| shell.act(SheetAction::NewTab, cx));
        assert_eq!(*host.sheet.borrow(), [SheetAction::NewTab]);
    }

    #[gpui::test]
    fn the_glass_plate_is_square_and_flush(cx: &mut TestAppContext) {
        glass::set_host(record);
        let (shell, _, cx) = open(cx, snapshot());
        frame(&shell, cx);
        let height: f32 = cx.update(|window, _| window.viewport_size().height.into());
        let plates = PLATES.take();
        assert_eq!(
            plates.last(),
            Some(&Plate {
                bounds: Bounds::new(
                    point(px(0.), px(0.)),
                    size(px(chrome::COLLAPSED), px(height))
                ),
                radius: 0.,
                dark: false
            })
        );
        let solid = Snapshot {
            surface: SurfaceStyle::Solid,
            selected: 2,
            ..snapshot()
        };
        shell.update(cx, |shell, cx| shell.set_snapshot(solid, cx));
        cx.run_until_parked();
        PLATES.take();
        frame(&shell, cx);
        assert_eq!(PLATES.take(), [], "a solid surface asks for no glass");
    }

    fn working(tab: u64) -> Agent {
        Agent {
            tab: Some(tab),
            doing: "Checking fares".into(),
            ..Agent::new("task-1", "Claude", AgentState::Working)
        }
    }

    fn asking() -> Agent {
        Agent {
            state: AgentState::Waiting,
            ask: Some(Ask {
                line: "Sending a message as you isn't part of Work on pages.".into(),
                lift: Tier::Full,
            }),
            ..working(4)
        }
    }

    fn handing(tab: u64) -> Agent {
        Agent {
            state: AgentState::Handoff,
            handover: Some(Handover {
                tab,
                line: "Enter the code from your phone, then hand the tab back.".into(),
            }),
            ..working(4)
        }
    }

    fn with(agents: Vec<Agent>) -> Snapshot {
        Snapshot {
            agents,
            ..snapshot()
        }
    }

    #[gpui::test]
    fn an_agent_row_opens_its_thread_and_a_finished_one_keeps_it(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with(vec![working(4)]));
        expand(&shell, cx);
        assert!(drawn("Claude", &shell, cx), "the row names the thread");
        assert!(
            !drawn("Open Thread", &shell, cx),
            "no drawer sits in the sidebar"
        );
        shell.update(cx, |shell, cx| shell.agent_pressed(&"task-1".into(), cx));
        assert_eq!(*host.focused.borrow(), [("task-1".to_string(), Some(4))]);
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.workspace().map(str::to_string)),
            Some("task-1".into())
        );
        let idle = with(vec![Agent::new("task-1", "Claude", AgentState::Idle)]);
        shell.update(cx, |shell, cx| shell.set_snapshot(idle, cx));
        assert!(
            drawn("Claude", &shell, cx),
            "a finished thread stays listed"
        );
        assert!(!drawn("Done", &shell, cx), "one status glyph suffices");
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.workspace().map(str::to_string)),
            Some("task-1".into()),
            "finishing keeps the thread open"
        );
        shell.update(cx, |shell, cx| shell.set_snapshot(with(Vec::new()), cx));
        assert_eq!(
            host.workspaces.borrow().last(),
            Some(&None),
            "a vanished thread closes"
        );
    }

    #[gpui::test]
    fn a_guard_ask_reads_needs_you_and_answers_only_while_it_asks(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with(vec![asking()]));
        expand(&shell, cx);
        assert!(drawn("Needs you", &shell, cx));
        assert!(
            !drawn("This task", &shell, cx),
            "approvals live in the thread"
        );
        shell.update(cx, |shell, cx| {
            shell.answer("task-1", Answer::Task(Tier::Full), cx)
        });
        assert_eq!(
            *host.answers.borrow(),
            [("task-1".to_string(), Answer::Task(Tier::Full))]
        );
        shell.update(cx, |shell, cx| {
            shell.set_snapshot(with(vec![working(4)]), cx)
        });
        shell.update(cx, |shell, cx| shell.answer("task-1", Answer::Deny, cx));
        assert_eq!(
            host.answers.borrow().len(),
            1,
            "an answer went out with no ask"
        );
    }

    #[gpui::test]
    fn a_handoff_steps_in_to_the_page_hands_back_and_stops(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with(vec![handing(9)]));
        shell.update(cx, |shell, cx| shell.open_workspace("task-1", cx));
        let phase = |cx: &mut VisualTestContext| {
            shell.read_with(cx, |shell, _| shell.handoff().map(|handoff| handoff.phase))
        };
        assert_eq!(phase(cx), Some(Phase::Asked));
        shell.update(cx, |shell, cx| shell.handoff_move(Move::StepIn, cx));
        assert_eq!(phase(cx), Some(Phase::Yours));
        assert_eq!(
            *host.workspaces.borrow(),
            [Some("task-1".to_string()), None],
            "stepping in leaves the thread so nothing covers the page"
        );
        shell.update(cx, |shell, cx| shell.handoff_move(Move::HandBack, cx));
        shell.update(cx, |shell, cx| {
            shell.set_snapshot(with(vec![working(4)]), cx)
        });
        assert_eq!(phase(cx), None, "the amber stayed after the tab went back");
        shell.update(cx, |shell, cx| shell.stop_agent("task-1", cx));
        assert_eq!(*host.stops.borrow(), ["task-1"]);
        assert_eq!(host.workspaces.borrow().last(), Some(&None));
        assert_eq!(
            *host.handoffs.borrow(),
            [
                ("task-1".to_string(), 9, Move::StepIn),
                ("task-1".to_string(), 9, Move::HandBack)
            ]
        );
    }

    #[test]
    fn the_collapsed_orb_badges_what_the_agent_waits_for() {
        assert_eq!(amber_badge(&handing(9)), "2FA");
        assert_eq!(amber_badge(&asking()), "Ask");
        assert_eq!(amber_agent(&with(vec![working(4)])), None);
        assert!(amber_agent(&with(vec![working(4), handing(9)])).is_some());
    }

    fn with_archive() -> Snapshot {
        Snapshot {
            archive: (1..=3)
                .map(|tab| crate::model::Archived {
                    tab: 100 + tab,
                    space: 1,
                    at: 0,
                    title: format!("Closed {tab}"),
                    url: "https://closed.example".into(),
                    closed: 0,
                })
                .collect(),
            downloads: vec![crate::model::Download {
                id: 7,
                name: "statement.pdf".into(),
                progress: Some(0.5),
                ..Default::default()
            }],
            ..snapshot()
        }
    }

    fn tray_survives_a_diagonal(
        shell: &gpui::Entity<WovenShell>,
        host: &Recorder,
        cx: &mut VisualTestContext,
    ) {
        let history = shell.read_with(cx, |shell, _| shell.foot_rect(Tray::History));
        let start = Instant::now();
        let apex = Pt::new(history.x + history.width / 2., history.y + 4.);
        shell.update(cx, |shell, cx| {
            shell.foot_hovered(Tray::History, apex, start, cx)
        });
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.tray()),
            Some(Tray::History)
        );
        let tray = shell.read_with(cx, |shell, _| shell.tray_rect(Tray::History));
        let goal = Pt::new(tray.right() - 6., tray.y + 6.);
        for step in 1..=10u64 {
            let t = step as f32 / 10.;
            let at = Pt::new(
                apex.x + (goal.x - apex.x) * t,
                apex.y + (goal.y - apex.y) * t,
            );
            shell.update(cx, |shell, cx| {
                shell.pointer_moved(at, start + Duration::from_millis(step * 15), cx)
            });
            assert_eq!(
                shell.read_with(cx, |shell, _| shell.tray()),
                Some(Tray::History),
                "the tray dropped at step {step}"
            );
        }
        assert!(
            drawn("Closed 1", &shell, cx),
            "the tray lists recently closed tabs"
        );
        shell.update(cx, |shell, cx| shell.act(SheetAction::Reopen(101), cx));
        let away = Pt::new(history.right() + 400., history.bottom() + 40.);
        shell.update(cx, |shell, cx| {
            shell.pointer_moved(away, start + Duration::from_millis(400), cx)
        });
        assert_eq!(shell.read_with(cx, |shell, _| shell.tray()), None);
        assert_eq!(*host.sheet.borrow(), [SheetAction::Reopen(101)]);
    }

    #[gpui::test]
    fn the_open_history_tray_survives_a_diagonal_toward_its_far_corner(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with_archive());
        expand(&shell, cx);
        tray_survives_a_diagonal(&shell, &host, cx);
    }

    #[gpui::test]
    fn the_48_px_history_popover_survives_a_diagonal_past_the_hairline(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, with_archive());
        let tray = shell.read_with(cx, |shell, _| shell.tray_rect(Tray::History));
        assert_eq!((tray.x, tray.width), (rail::POP_X, rail::POP_W));
        tray_survives_a_diagonal(&shell, &host, cx);
    }

    #[gpui::test]
    fn leaving_the_48_px_popover_closes_it_after_a_grace(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, with_archive());
        let icon = shell.read_with(cx, |shell, _| shell.foot_rect(Tray::Downloads));
        shell.update(cx, |shell, cx| {
            let at = Pt::new(icon.x + 4., icon.y + 4.);
            shell.foot_hovered(Tray::Downloads, at, Instant::now(), cx)
        });
        shell.update(cx, |shell, cx| shell.tray_hovered(true, cx));
        shell.update(cx, |shell, cx| shell.rail_hovered(false, cx));
        cx.executor().advance_clock(motion::CORRIDOR * 2);
        cx.run_until_parked();
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.tray()),
            Some(Tray::Downloads),
            "the pointer resting on the popover keeps it"
        );
        shell.update(cx, |shell, cx| shell.tray_hovered(false, cx));
        cx.executor().advance_clock(motion::CORRIDOR);
        cx.run_until_parked();
        assert_eq!(shell.read_with(cx, |shell, _| shell.tray()), None);
    }

    #[gpui::test]
    fn passing_over_the_downloads_icon_inside_the_corridor_keeps_history_open(
        cx: &mut TestAppContext,
    ) {
        let (shell, _, cx) = open(cx, with_archive());
        expand(&shell, cx);
        let history = shell.read_with(cx, |shell, _| shell.foot_rect(Tray::History));
        let start = Instant::now();
        let apex = Pt::new(history.x + 2., history.y + 2.);
        shell.update(cx, |shell, cx| {
            shell.foot_hovered(Tray::History, apex, start, cx)
        });
        let tray = shell.read_with(cx, |shell, _| shell.tray_rect(Tray::History));
        let inside = Pt::new(tray.x + 4., tray.bottom() - 2.);
        shell.update(cx, |shell, cx| {
            shell.foot_hovered(
                Tray::Downloads,
                inside,
                start + Duration::from_millis(30),
                cx,
            )
        });
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.tray()),
            Some(Tray::History)
        );
        let later = start + Duration::from_secs(2);
        let elsewhere = shell.read_with(cx, |shell, _| shell.foot_rect(Tray::Downloads));
        let on = Pt::new(elsewhere.x + 4., elsewhere.bottom() - 2.);
        shell.update(cx, |shell, cx| {
            shell.foot_hovered(Tray::Downloads, on, later, cx)
        });
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.tray()),
            Some(Tray::Downloads),
            "a deliberate move to the other icon still switches"
        );
    }

    #[gpui::test]
    fn dragging_a_tab_inside_the_rail_never_offers_a_split(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, snapshot());
        expand(&shell, cx);
        let start = Instant::now();
        shell.update(cx, |shell, cx| {
            shell.press(2, Pt::new(60., 200.));
            for step in 1..=10u64 {
                let at = Pt::new(60. + step as f32, 200. + step as f32 * 20.);
                shell.drag_to(at, start + Duration::from_millis(step * 40), cx);
            }
            shell.release(cx);
        });
        assert!(host.sheet.borrow().is_empty(), "{:?}", host.sheet.borrow());
    }

    #[gpui::test]
    fn dragging_past_the_rail_onto_the_edge_splits_after_the_dwell(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, snapshot());
        expand(&shell, cx);
        let rail = shell.read_with(cx, |shell, _| shell.sheet_rect());
        let start = Instant::now();
        let edge = Pt::new(rail.right() + 30., 300.);
        shell.update(cx, |shell, cx| {
            shell.press(2, Pt::new(60., 300.));
            shell.drag_to(edge, start, cx);
        });
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.drop_zone()),
            Zone::Pending(Side::Left, motion::SPLIT_DWELL)
        );
        assert!(
            host.sheet.borrow().is_empty(),
            "the zone showed before the dwell"
        );
        shell.update(cx, |shell, cx| {
            shell.drag_dwelt(start + motion::SPLIT_DWELL, cx)
        });
        shell.update(cx, |shell, cx| shell.release(cx));
        assert_eq!(
            *host.sheet.borrow(),
            [
                SheetAction::DropZone(Some(Side::Left)),
                SheetAction::DropZone(None),
                SheetAction::Split(2, Side::Left)
            ]
        );
    }

    fn spaced() -> Snapshot {
        Snapshot {
            space_id: 2,
            spaces: vec![
                model::SpaceSummary::named(1, "Acme Cloud"),
                model::SpaceSummary::named(2, "Nordic Bank"),
                model::SpaceSummary::named(3, "Meridian Health"),
            ],
            ..snapshot()
        }
    }

    #[gpui::test]
    fn the_current_space_gets_the_whole_header_beside_the_toggle(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (shell, _, cx) = open(cx, spaced());
        expand(&shell, cx);
        for width in [chrome::MIN_EXPANDED, chrome::EXPANDED, chrome::MAX_EXPANDED] {
            shell.update(cx, |shell, cx| shell.set_saved_width(width, cx));
            frame(&shell, cx);
            let chip = crate::probe::find("woven-space-chip").unwrap();
            assert_eq!(chip.label, "Nordic Bank");
            assert_eq!(chip.bounds.left(), px(rail::HEADER_X));
            let search = crate::probe::find("woven-search-tabs").unwrap();
            assert!(crate::probe::find("woven-compose-task").is_none());
            assert!(chip.bounds.size.width >= px(124.));
            assert!(
                chip.bounds.right() <= search.bounds.left()
                    || chip.bounds.top() >= search.bounds.bottom()
            );
            assert!(search.bounds.right() <= px(width));
        }
        cx.simulate_click(center("woven-space-chip"), Modifiers::none());
        assert!(shell.read_with(cx, |shell, _| shell.jump().is_some()));
    }

    fn scroll(cx: &mut VisualTestContext, id: &str, phase: TouchPhase, x: f32, y: f32) {
        cx.simulate_event(ScrollEvent {
            position: center(id),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            touch_phase: phase,
            ..Default::default()
        });
    }

    #[gpui::test]
    fn swiping_across_the_rail_switches_once_on_release_even_over_a_long_list(
        cx: &mut TestAppContext,
    ) {
        use TouchPhase::*;
        crate::probe::enable();
        let mut data = spaced();
        data.tabs = (1..=60)
            .map(|id| tab(id, "Page", "https://example.org", false))
            .collect();
        let (shell, host, cx) = open(cx, data);
        frame(&shell, cx);
        scroll(cx, "woven-space-chip", Started, 1., 0.);
        scroll(cx, "woven-space-chip", Moved, 55., 2.);
        scroll(cx, "woven-space-chip", Ended, 0., 0.);
        assert_eq!(*host.sheet.borrow(), [SheetAction::SwitchSpace(1)]);
        expand(&shell, cx);
        let row = "woven-sheet-tab-1";
        let tabs = shell.read_with(cx, |shell, _| shell.tab_scroll.tabs.clone());
        scroll(cx, row, Started, -7., 1.);
        scroll(cx, row, Moved, -650., -8.);
        assert_eq!(host.sheet.borrow().len(), 1);
        scroll(cx, row, Ended, 0., 0.);
        scroll(cx, row, Moved, -250., 0.);
        scroll(cx, row, Ended, 0., 0.);
        assert_eq!(tabs.offset().y, px(0.));
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::SwitchSpace(1), SheetAction::SwitchSpace(3)]
        );
        scroll(cx, row, Started, 1., -15.);
        scroll(cx, row, Moved, -140., -12.);
        scroll(cx, row, Ended, 0., 0.);
        assert!(tabs.offset().y < px(0.));
        assert_eq!(host.sheet.borrow().len(), 2);
    }

    #[gpui::test]
    fn short_slow_cancelled_and_outward_swipes_leave_the_space_in_place(cx: &mut TestAppContext) {
        use TouchPhase::*;
        crate::probe::enable();
        let mut data = spaced();
        data.space_id = 1;
        let (shell, host, cx) = open(cx, data);
        expand(&shell, cx);
        let chip = "woven-space-chip";
        for (x, duration, end) in [
            (-18., 20, Ended),
            (-80., 300, Ended),
            (-160., 20, Cancelled),
            (180., 20, Ended),
        ] {
            scroll(cx, chip, Started, 0., 0.);
            scroll(cx, chip, Moved, x, 0.);
            cx.executor().advance_clock(Duration::from_millis(duration));
            scroll(cx, chip, end, 0., 0.);
        }
        assert!(host.sheet.borrow().is_empty());
        scroll(cx, chip, Started, -160., 0.);
        cx.executor().advance_clock(Duration::from_millis(300));
        scroll(cx, chip, Ended, 0., 0.);
        assert_eq!(*host.sheet.borrow(), [SheetAction::SwitchSpace(2)]);
    }

    #[gpui::test]
    fn new_space_is_available_directly_from_the_sidebar_picker(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (shell, host, cx) = open(cx, spaced());
        frame(&shell, cx);
        cx.simulate_click(center("woven-space-chip"), Modifiers::none());
        frame(&shell, cx);
        cx.simulate_click(center("woven-jump-new"), Modifiers::none());
        frame(&shell, cx);
        assert!(shell.read_with(cx, |shell, _| shell.jump().is_none()));
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::FocusPage, SheetAction::NewSpace]
        );
    }

    #[gpui::test]
    fn space_picker_scrolls_to_late_matches_and_keeps_empty_searches_open(cx: &mut TestAppContext) {
        let mut data = spaced();
        data.spaces = (1..=20)
            .map(|id| model::SpaceSummary::named(id, &format!("Space {id}")))
            .collect();
        let (shell, host, cx) = open(cx, data);
        shell.update(cx, |shell, cx| shell.find_space(cx));
        frame(&shell, cx);
        shell.update(cx, |shell, cx| shell.jump_key("end", None, cx));
        frame(&shell, cx);
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.jump().unwrap().at, 19);
            assert!(shell.jump_scroll.offset().y < gpui::px(0.));
        });
        shell.update(cx, |shell, cx| {
            shell.jump_key("x", Some("x"), cx);
            shell.jump_key("enter", None, cx);
            assert!(shell.jump().is_some());
            shell.jump_key("backspace", None, cx);
            shell.jump_key("pagedown", None, cx);
            shell.jump_key("enter", None, cx);
        });
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::FocusPage, SheetAction::SwitchSpace(9)]
        );
    }

    #[gpui::test]
    fn leading_pins_hold_their_place_and_both_lists_remember_each_space(cx: &mut TestAppContext) {
        crate::probe::enable();
        let mut data = spaced();
        data.tabs = (1..=96)
            .map(|id| tab(id, "Page", "https://example.org", id <= 32))
            .collect();
        data.selected = 33;
        let (shell, _, cx) = open(cx, data.clone());
        expand(&shell, cx);
        let offsets = |cx: &mut VisualTestContext| {
            shell.read_with(cx, |s, _| {
                (s.tab_scroll.tabs.offset().y, s.tab_scroll.pins.offset().y)
            })
        };
        let row = center("woven-sheet-tab-1");
        let go = |data: &Snapshot, cx: &mut VisualTestContext| {
            shell.update(cx, |s, cx| s.set_snapshot(data.clone(), cx));
            frame(&shell, cx);
        };
        data.selected = 96;
        go(&data, cx);
        let (tabs, pins) = offsets(cx);
        assert!(tabs < px(0.));
        assert_eq!(pins, px(0.));
        assert_eq!(center("woven-sheet-tab-1"), row);
        data.selected = 32;
        go(&data, cx);
        let saved = offsets(cx);
        assert_eq!(saved.0, tabs);
        assert!(saved.1 < px(0.));
        let other = Snapshot {
            space_id: 3,
            ..spaced()
        };
        go(&other, cx);
        assert_eq!(offsets(cx), (px(0.), px(0.)));
        go(&data, cx);
        assert_eq!(offsets(cx), saved);
    }

    #[gpui::test]
    fn pins_follow_the_chosen_order_and_never_starve_tabs_below_many_favorites(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        let mut data = spaced();
        data.tabs = (1..=68)
            .map(|id| tab(id, "Page", "https://example.org", id <= 67))
            .collect();
        data.favorites = (1..=66).collect();
        data.selected = 68;
        let (shell, _, cx) = open(cx, data.clone());
        expand(&shell, cx);
        assert!(center("woven-sheet-tab-67").y < center("woven-sheet-tab-68").y);
        let favorites = shell.read_with(cx, |s, _| s.favorites_scroll.clone());
        assert_eq!(favorites.offset().y, px(0.));
        data.selected = 66;
        shell.update(cx, |s, cx| s.set_snapshot(data.clone(), cx));
        frame(&shell, cx);
        assert!(favorites.offset().y < px(0.));
        assert!(center("woven-favorite-66").y < center("woven-sheet-tab-67").y);
        data.selected = 1;
        shell.update(cx, |s, cx| s.set_snapshot(data.clone(), cx));
        frame(&shell, cx);
        assert_eq!(favorites.offset().y, px(0.));
        data.sections = crate::settings::SectionOrder::TabsFirst;
        shell.update(cx, |s, cx| s.set_snapshot(data, cx));
        frame(&shell, cx);
        assert!(center("woven-sheet-tab-68").y < center("woven-sheet-tab-67").y);
    }

    #[gpui::test]
    fn selecting_offscreen_tabs_scrolls_once_and_reveal_repeats_it(cx: &mut TestAppContext) {
        let mut data = snapshot();
        data.tabs = (1..=60)
            .map(|id| tab(id, "Page", "https://example.org", false))
            .collect();
        let (shell, _, cx) = open(cx, data.clone());
        data.selected = 60;
        shell.update(cx, |shell, cx| shell.set_snapshot(data.clone(), cx));
        frame(&shell, cx);
        let scroll = shell.read_with(cx, |shell, _| shell.tab_scroll.tabs.clone());
        assert!(scroll.offset().y < gpui::px(0.));
        scroll.set_offset(gpui::Point::default());
        data.tabs[0].title = "Title changed".into();
        shell.update(cx, |shell, cx| shell.set_snapshot(data, cx));
        frame(&shell, cx);
        assert_eq!(scroll.offset().y, gpui::px(0.));
        shell.update(cx, |shell, cx| shell.reveal_tab(60, cx));
        frame(&shell, cx);
        assert!(scroll.offset().y < gpui::px(0.));
    }

    #[gpui::test]
    fn clicking_a_hovered_tray_keeps_it_open_until_dismissed(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, with_archive());
        expand(&shell, cx);
        shell.update(cx, |shell, cx| {
            let at = Pt::new(10., 700.);
            let now = Instant::now();
            shell.foot_hovered(Tray::Downloads, at, now, cx);
            shell.toggle_tray(Tray::Downloads, at, now, cx);
            shell.pointer_moved(Pt::new(0., 0.), now + Duration::from_secs(1), cx);
            assert_eq!(shell.tray(), Some(Tray::Downloads));
            shell.toggle_tray(Tray::Downloads, at, now, cx);
            assert_eq!(shell.tray(), None);
            shell.open_tray(Tray::History, cx);
            shell.act(SheetAction::Reopen(101), cx);
            assert_eq!(shell.tray(), None);
        });
    }

    #[gpui::test]
    fn the_space_monogram_opens_a_jump_list_that_filters_and_switches(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, spaced());
        shell.update(cx, |shell, cx| shell.find_space(cx));
        assert_eq!(
            mode(&shell, cx),
            Mode::Collapsed,
            "the jump list floats beside the rail"
        );
        assert!(drawn("Jump to Space", &shell, cx));
        assert!(drawn("+ New Space", &shell, cx));
        let at = |cx: &mut VisualTestContext| {
            shell.read_with(cx, |shell, _| shell.jump().map(|jump| jump.at))
        };
        assert_eq!(at(cx), Some(1), "it opens on the current Space");
        shell.update(cx, |shell, cx| shell.jump_key("m", Some("mer"), cx));
        assert!(drawn("Meridian Health", &shell, cx));
        assert!(!drawn("Acme Cloud", &shell, cx), "the filter kept Acme");
        assert_eq!(at(cx), Some(0));
        shell.update(cx, |shell, cx| shell.jump_key("enter", None, cx));
        assert!(shell.read_with(cx, |shell, _| shell.jump().is_none()));
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::FocusPage, SheetAction::SwitchSpace(3)]
        );
        shell.update(cx, |shell, cx| shell.find_space(cx));
        shell.update(cx, |shell, cx| shell.jump_key("escape", None, cx));
        assert!(shell.read_with(cx, |shell, _| shell.jump().is_none()));
    }

    #[gpui::test]
    fn the_wheel_over_the_monogram_steps_spaces_once_per_notch(cx: &mut TestAppContext) {
        let (shell, _, cx) = open(cx, spaced());
        let step = |delta: f32, cx: &mut VisualTestContext| {
            shell.update(cx, |shell, _| shell.wheel_space(delta))
        };
        assert_eq!(step(10., cx), None);
        assert_eq!(step(10., cx), None);
        assert_eq!(step(25., cx), Some(crate::capsule::SpaceStep::Previous));
        assert_eq!(step(-39., cx), None);
        assert_eq!(step(-1., cx), Some(crate::capsule::SpaceStep::Next));
    }

    #[gpui::test]
    fn a_right_click_on_a_tab_opens_its_menu_and_acts_on_that_tab(cx: &mut TestAppContext) {
        let (shell, host, cx) = open(cx, spaced());
        shell.update(cx, |shell, cx| shell.open_menu(2, Pt::new(30., 200.), cx));
        for label in [
            "Pin Tab",
            "Add to Favorites",
            "Move to Space ›",
            "Split Right",
            "Split Below",
            "Duplicate Tab",
            "Copy URL",
            "Rename…",
            "Close Tab",
        ] {
            assert!(drawn(label, &shell, cx), "no {label}");
        }
        shell.update(cx, |shell, cx| shell.menu_spaces(true, cx));
        assert!(drawn("Acme Cloud", &shell, cx));
        shell.update(cx, |shell, cx| shell.act(SheetAction::MoveTab(2, 1), cx));
        assert_eq!(shell.read_with(cx, |shell, _| shell.menu()), None);
        assert_eq!(*host.sheet.borrow(), [SheetAction::MoveTab(2, 1)]);
        shell.update(cx, |shell, cx| shell.open_menu(2, Pt::new(30., 200.), cx));
        assert!(drawn("Pin Tab", &shell, cx));
        cx.simulate_keystrokes("escape");
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.menu()),
            None,
            "escape closes the open tab menu"
        );
        shell.update(cx, |shell, cx| shell.open_menu(2, Pt::new(30., 200.), cx));
        shell.update(cx, |shell, cx| shell.rail_hovered(false, cx));
        assert!(
            shell.read_with(cx, |shell, _| shell.menu()).is_some(),
            "hover exit must not dismiss an open tab menu"
        );
    }

    fn menu_ready(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<WovenShell>,
        Rc<Recorder>,
        &mut VisualTestContext,
    ) {
        cx.update(crate::skin::init);
        crate::probe::enable();
        wp::foundation::probe::enable();
        open(cx, spaced())
    }

    fn open_tab_menu(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) {
        shell.update(cx, |shell, cx| shell.open_menu(2, Pt::new(30., 200.), cx));
        cx.run_until_parked();
    }

    fn menu_now(shell: &gpui::Entity<WovenShell>, cx: &mut VisualTestContext) -> Option<TabMenu> {
        shell.read_with(cx, |shell, _| shell.menu())
    }

    fn roles_drawn(role: &str) -> bool {
        (wp::foundation::probe::marks().iter()).any(|mark| mark.label == role)
    }

    #[gpui::test]
    fn the_tab_menu_is_a_keyboard_menu_that_acts_and_closes(cx: &mut TestAppContext) {
        let (shell, host, cx) = menu_ready(cx);
        open_tab_menu(&shell, cx);
        assert!(roles_drawn("Menu"), "the tab menu exposes a menu");
        assert!(roles_drawn("MenuItem"), "its rows are menu items");
        let pin = crate::probe::find("woven-menu-0").expect("the first row keeps its probe id");
        assert_eq!(pin.label.as_ref(), "Pin Tab");
        assert!(drawn("Close Tab", &shell, cx));
        keys(cx, "down down up enter");
        assert_eq!(*host.sheet.borrow(), [SheetAction::PinTab(2)]);
        assert_eq!(menu_now(&shell, cx), None, "choosing a row closes the menu");
        open_tab_menu(&shell, cx);
        keys(cx, "down down down enter");
        assert!(
            menu_now(&shell, cx).is_some_and(|menu| menu.spaces),
            "Move to Space swaps the menu to its Spaces in place"
        );
        assert!(crate::probe::find("woven-menu-back").is_some());
        assert!(crate::probe::find("woven-menu-space-1").is_some());
        keys(cx, "down down enter");
        assert_eq!(
            *host.sheet.borrow(),
            [SheetAction::PinTab(2), SheetAction::MoveTab(2, 1)]
        );
        assert_eq!(menu_now(&shell, cx), None);
        open_tab_menu(&shell, cx);
        keys(cx, "escape");
        assert_eq!(menu_now(&shell, cx), None, "escape closes the tab menu");
        assert!(crate::probe::find("woven-menu-0").is_none());
        assert_eq!(
            mode(&shell, cx),
            Mode::Collapsed,
            "escape leaves the rail as it was"
        );
    }

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct Elsewhere(gpui::WindowId);

    struct Leased(Box<dyn OverlaySurface>, gpui::WindowId);

    impl OverlaySurface for Leased {
        fn frame(
            &mut self,
            frame: OverlayFrame<'_>,
            owner: &mut Window,
            cx: &mut App,
        ) -> Option<gpui::AnyElement> {
            self.0.frame(frame, owner, cx)
        }

        fn close(self: Box<Self>, owner: &mut Window, cx: &mut App) {
            WindowUi::release(self.1, cx);
            self.0.close(owner, cx);
        }
    }

    impl OverlayHost for Elsewhere {
        fn open(
            &self,
            spec: &OverlaySpec,
            owner: &mut Window,
            cx: &mut App,
        ) -> Box<dyn OverlaySurface> {
            let ui = WindowUi::of(owner, cx);
            WindowUi::adopt(self.0, &ui, cx);
            Box::new(Leased(InWindowHost.open(spec, owner, cx), self.0))
        }
    }

    #[gpui::test]
    fn a_menu_in_its_own_window_survives_its_window_taking_key(cx: &mut TestAppContext) {
        let other = cx.add_window(|_, _| Blank);
        let other_id = other.window_id();
        let (shell, host, cx) = menu_ready(cx);
        cx.update(|window, cx| {
            let ui = WindowUi::of(window, cx);
            ui.update(cx, |ui, _| ui.set_host(Rc::new(Elsewhere(other_id))));
        });
        open_tab_menu(&shell, cx);
        let adopted = cx.update(|window, cx| WindowUi::of(window, cx).read(cx).adopted().to_vec());
        assert_eq!(
            adopted,
            [other_id],
            "the menu is leased to the other window"
        );
        assert!(drawn("Pin Tab", &shell, cx), "rows still note their labels");
        let pin = crate::probe::find("woven-menu-0").expect("rows still carry probe marks");
        assert_eq!(pin.label.as_ref(), "Pin Tab");
        shell.update(cx, |shell, cx| shell.rail_hovered(false, cx));
        cx.run_until_parked();
        assert!(menu_now(&shell, cx).is_some());
        cx.update(|window, _| window.activate_window());
        other
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        assert!(
            menu_now(&shell, cx).is_some(),
            "the menu's window taking key doesn't close the menu"
        );
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        keys(cx, "escape");
        assert_eq!(menu_now(&shell, cx), None, "escape closes the leased menu");
        let adopted = cx.update(|window, cx| WindowUi::of(window, cx).read(cx).adopted().len());
        assert_eq!(adopted, 0, "closing hands the window back");
        assert!(host.sheet.borrow().is_empty());
    }
}
