use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Font, FontWeight, Hsla, KeyDownEvent,
    MouseButton, NavigationDirection, PathBuilder, Render, SharedString, TextRun, Window, canvas,
    div, point, prelude::*, px, rgba,
};
use woven_primitives::foundation::focus::keep_focus;
use woven_text_input::TextInput;

use crate::button::{Weight, button};
use crate::cell::monogram;
use crate::glass;
use crate::icon::{Icon, icon};
use crate::layout::Rect;
use crate::model::{self, Matches, PageState, SecurityVerdict, SiteValue, SurfaceStyle};
use crate::tokens::{Theme, motion, radius, size, space, text};
use crate::view::theme_of;

pub const MAX_WIDTH: f32 = 560.;
pub const POPOVER_WIDTH: f32 = 300.;
pub const EXTENSIONS_WIDTH: f32 = 280.;
pub const NOT_SECURE: &str = "Not Secure";
pub const WHISPER: f32 = 22.;
pub const WHISPER_PAD: f32 = 12.;
pub const WHISPER_MIN: f32 = 48.;
pub const WHISPER_MAX: f32 = 240.;
pub const WHISPER_TEXT: f32 = 11.;
pub const WHISPER_GLYPH: f32 = 6.2;
pub const PAD: f32 = 10.;
pub const BUTTON: f32 = 22.;
pub const GLYPH: f32 = 13.;
pub const HAIRLINE: f32 = 0.5;
pub const HAIRLINE_HEIGHT: f32 = 14.;
pub const PILL_TEXT: f32 = 12.5;
pub const CHIP: f32 = 24.;
pub const CHIP_PAD: f32 = 9.;
pub const CHIP_TEXT: f32 = 11.5;
pub const CHIP_CHEVRON: f32 = 10.;
pub const FIND_PAD: f32 = 14.;
pub const FIND_GAP: f32 = 10.;
pub const FIND_MIN: f32 = 140.;
pub const CALL_WIDTH: f32 = 340.;
pub const ZOOM_WIDTH: f32 = 300.;
pub const PRIVATE: &str = "PRIVATE";
pub const PRIVATE_LINE: &str = "New Private Tab";
pub const PRIVATE_HEIGHT: f32 = 30.;
pub const PRIVATE_TOP: f32 = 6.;
pub const PRIVATE_PAD: f32 = 12.;
pub const PRIVATE_BADGE_PAD: f32 = 6.;
pub const POPOVER_PAD: f32 = 8.;
pub const POPOVER_RADIUS: f32 = 16.;
pub const ROW: f32 = 30.;
pub const ROW_PAD: f32 = 10.;
pub const ROW_RADIUS: f32 = 8.;
pub const ROW_GAP: f32 = 2.;
pub const SITE_HEADER: f32 = 44.;
pub const EXTENSIONS_HEADER: f32 = 24.;
pub const SEPARATOR: f32 = 8.5;
pub const MANAGE_EXTENSIONS: &str = "Manage Extensions…";
pub const CLEAR_SITE_DATA: &str = "Clear site data…";
const PILL_MORPH: Duration = Duration::from_millis(180);
pub const NOTCH_WIDTH: f32 = 56.;
pub const NOTCH_HEIGHT: f32 = 4.;
pub const NOTCH_TOP: f32 = 3.;
pub const HEADER_MIN: f32 = 36.;
pub const HEADER_MAX: f32 = 68.;
pub const REST_TOP: f32 = 10.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TopBarProbe {
    pub top_center_occupied: bool,
    pub header_height_px: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestPreference {
    #[default]
    Smart,
    Minimal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Notch,
    Private,
    Whisper { top: f32 },
    Pill { top: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceStep {
    Previous,
    Next,
}

pub fn header_band(header_height_px: f32) -> bool {
    (HEADER_MIN..=HEADER_MAX).contains(&header_height_px)
}

pub fn whisper_top(header_height_px: f32) -> f32 {
    match header_band(header_height_px) {
        true => (header_height_px / 2. - WHISPER / 2.).clamp(8., 22.),
        false => REST_TOP,
    }
}

pub fn pill_top(header_height_px: f32) -> f32 {
    let centre = whisper_top(header_height_px) + WHISPER / 2.;
    (centre - size::PILL / 2.).clamp(6., 14.)
}

pub fn rest(probe: TopBarProbe, preference: RestPreference) -> Shape {
    match (preference, probe.top_center_occupied) {
        (RestPreference::Minimal, _) | (RestPreference::Smart, true) => Shape::Notch,
        (RestPreference::Smart, false) => Shape::Whisper {
            top: whisper_top(probe.header_height_px),
        },
    }
}

pub fn space_step(button: MouseButton) -> Option<SpaceStep> {
    match button {
        MouseButton::Navigate(NavigationDirection::Back) => Some(SpaceStep::Previous),
        MouseButton::Navigate(NavigationDirection::Forward) => Some(SpaceStep::Next),
        _ => None,
    }
}

pub fn whisper_width(text_width: f32) -> f32 {
    (text_width + 2. * WHISPER_PAD).clamp(WHISPER_MIN, WHISPER_MAX)
}

pub fn estimate(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * WHISPER_GLYPH / WHISPER_TEXT
}

pub fn measure(window: &Window, text: &str, size: f32, weight: FontWeight) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..window.text_style().font()
        },
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = (window.text_system()).shape_line(text.to_string().into(), px(size), &[run], None);
    f32::from(line.width).ceil()
}

pub fn row_width(widths: &[f32], pad: f32, gap: f32) -> f32 {
    let gaps = widths.len().saturating_sub(1) as f32 * gap;
    widths.iter().sum::<f32>() + gaps + 2. * pad
}

pub fn popover_width(popover: Popover) -> f32 {
    match popover {
        Popover::SiteControls => POPOVER_WIDTH,
        Popover::Extensions => EXTENSIONS_WIDTH,
    }
}

pub const MARK: f32 = 12.;
pub const NOTIFICATIONS_ASKING: &str = "Wants to ask · Allow";
pub const POPUPS_BLOCKED: &str = "Blocked · Allow";
pub const EMBARGOED: &str = "Blocked · Allow";
pub const ZOOM_MARK_PAD: f32 = 6.;

pub fn marks(page: &PageState) -> Vec<(&'static str, Icon, &'static str)> {
    let notifications = page.asking_quietly.then_some((
        "woven-capsule-mark-notifications",
        Icon::Bell,
        "Notification request",
    ));
    let popups = (page.blocked_popups > 0).then_some((
        "woven-capsule-mark-popups",
        Icon::ExternalLink,
        "Pop-up blocked",
    ));
    notifications.into_iter().chain(popups).collect()
}

pub fn zoom_mark(page: &PageState) -> Option<String> {
    (page.zoom != 100 && page.zoom != 0).then(|| format!("{}%", page.zoom))
}

pub const ZOOM_MARK: &str = "Zoom";

pub fn popups_row(page: &PageState) -> bool {
    page.blocked_popups > 0 || page.popups == SiteValue::Allowed
}

pub fn site_extra_rows(page: &PageState) -> usize {
    usize::from(popups_row(page))
        + usize::from(page.blocking.is_some())
        + usize::from(page.auto_picture_in_picture.is_some())
        + usize::from(page.picture_in_picture.is_some())
        + usize::from(page.system_engine.is_some())
}

pub fn popover_height(popover: Popover, count: usize) -> f32 {
    let (head, rows, separators) = match popover {
        Popover::SiteControls => (SITE_HEADER, 5 + count, 1),
        Popover::Extensions => (EXTENSIONS_HEADER, count + 1, 1),
    };
    let children = 1 + rows + separators;
    2. * POPOVER_PAD
        + head
        + rows as f32 * ROW
        + separators as f32 * SEPARATOR
        + (children - 1) as f32 * ROW_GAP
}

pub fn private_width(badge: f32, line: f32) -> f32 {
    row_width(
        &[badge + 2. * PRIVATE_BADGE_PAD, line],
        PRIVATE_PAD,
        space::PILL_GAP,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Morph {
    Page,
    Find,
    Call,
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popover {
    SiteControls,
    Extensions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindStep {
    Next,
    Previous,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomStep {
    Out,
    In,
    Reset,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CapsuleAction {
    OpenField,
    Back,
    Forward,
    Spaces,
    StepSpace(SpaceStep),
    Find(String),
    FindStep(FindStep),
    Mute(bool),
    Zoom(ZoomStep),
    ShowSecurity,
    BlockAgents(bool),
    BlockAds(bool),
    MarkSensitive(bool),
    SitePermission(SitePermission, SiteValue),
    PictureInPicture(bool),
    SystemEngine(bool),
    ClearSiteData,
    Extension(Arc<str>),
    ManageExtensions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SitePermission {
    Camera,
    Notifications,
    Popups,
    AutoPictureInPicture,
}

pub trait CapsuleHost {
    fn capsule(&self, action: CapsuleAction, cx: &mut App);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capsule {
    finding: bool,
    zooming: bool,
    hovered: bool,
    private: bool,
    popover: Option<Popover>,
}

impl Capsule {
    pub fn morph(&self, page: &PageState) -> Morph {
        match (self.finding, page.call.is_some(), self.zooming) {
            (true, ..) => Morph::Find,
            (false, true, _) => Morph::Call,
            (false, false, true) => Morph::Zoom,
            (false, false, false) => Morph::Page,
        }
    }

    pub fn popover(&self) -> Option<Popover> {
        self.popover
    }

    pub fn shape(&self, page: &PageState, probe: TopBarProbe, preference: RestPreference) -> Shape {
        let open = self.hovered || self.popover.is_some() || self.morph(page) != Morph::Page;
        match (open, page.host.is_empty(), self.private) {
            (true, ..) => Shape::Pill {
                top: pill_top(probe.header_height_px),
            },
            (false, true, true) => Shape::Private,
            (false, true, false) => Shape::Notch,
            (false, false, _) => rest(probe, preference),
        }
    }

    pub fn set_private(&mut self, private: bool) {
        self.private = private;
    }

    pub fn hover(&mut self, hovered: bool) -> bool {
        let changed = self.hovered != hovered;
        self.hovered = hovered;
        changed
    }

    pub fn find(&mut self) {
        self.finding = true;
        self.popover = None;
    }

    pub fn stop_find(&mut self) {
        self.finding = false;
    }

    pub fn zoomed(&mut self, page: &PageState) {
        self.zooming = page.zoom != 100;
    }

    pub fn open_zoom(&mut self, page: &PageState) {
        if zoom_mark(page).is_some() {
            self.zooming = true;
            self.popover = None;
        }
    }

    pub fn toggle(&mut self, popover: Popover) {
        self.popover = match self.popover == Some(popover) {
            true => None,
            false => Some(popover),
        };
    }

    pub fn dismiss(&mut self) -> bool {
        let shown = self.popover.is_some() || self.zooming;
        self.popover = None;
        self.zooming = false;
        shown
    }

    pub fn follow(&mut self, before: &PageState, after: &PageState) {
        if before.host != after.host {
            *self = Capsule {
                finding: self.finding,
                private: self.private,
                ..Capsule::default()
            };
        }
        if after.zoom == 100 {
            self.zooming = false;
        }
    }
}

pub fn badge(verdict: SecurityVerdict) -> Option<&'static str> {
    match verdict {
        SecurityVerdict::NotSecure => Some(NOT_SECURE),
        SecurityVerdict::Secure | SecurityVerdict::Internal => None,
    }
}

pub const AGENTS_ROW: &str = "Agents on this site";

pub const SENSITIVE_ROW: &str = "Sensitive site";

pub fn sensitive_value(on: bool) -> &'static str {
    match on {
        true => "On",
        false => "Off",
    }
}

pub fn agents_value(blocked: bool) -> &'static str {
    match blocked {
        true => "Blocked",
        false => "Allowed",
    }
}

pub fn security_link(verdict: SecurityVerdict) -> Option<&'static str> {
    match verdict {
        SecurityVerdict::Secure => Some("Secure"),
        SecurityVerdict::NotSecure => Some("Not private"),
        SecurityVerdict::Internal => None,
    }
}

pub fn count(matches: Option<Matches>) -> String {
    match matches {
        None => String::new(),
        Some(Matches { of: 0, .. }) => "No matches".into(),
        Some(Matches { at, of }) => format!("{} of {of}", at.min(of).max(1)),
    }
}

pub fn frame(viewport_width: f32, page_left: f32, shape: Shape, width: f32) -> Rect {
    let page = (viewport_width - page_left).max(0.);
    let (y, width, height) = match shape {
        Shape::Notch => (NOTCH_TOP, NOTCH_WIDTH, NOTCH_HEIGHT),
        Shape::Private => (PRIVATE_TOP, width.min(page), PRIVATE_HEIGHT),
        Shape::Whisper { top } => (top, width.min(page), WHISPER),
        Shape::Pill { top } => (
            top,
            width.min(MAX_WIDTH).min((page - 2. * space::TOP).max(0.)),
            size::PILL,
        ),
    };
    Rect {
        x: page_left + (page - width) / 2.,
        y,
        width,
        height,
    }
}

fn chevron(back: bool, color: u32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let k = f32::from(bounds.size.width) / 16.;
            let at = |x: f32, y: f32| {
                let x = match back {
                    true => 16. - x,
                    false => x,
                };
                point(bounds.origin.x + px(x * k), bounds.origin.y + px(y * k))
            };
            let mut builder = PathBuilder::stroke(px(1.5 * k));
            builder.add_polygon(&[at(6., 3.5), at(10.5, 8.), at(6., 12.5)], false);
            if let Ok(path) = builder.build() {
                window.paint_path(path, rgba(color));
            }
        },
    )
    .flex_none()
    .size(px(GLYPH))
}

fn hairline(theme: &Theme) -> gpui::AnyElement {
    div()
        .flex_none()
        .w(px(HAIRLINE))
        .h(px(HAIRLINE_HEIGHT))
        .bg(rgba(theme.hair))
        .into_any_element()
}

fn glyph_button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    shape: Icon,
    side: f32,
    color: u32,
    label: &'static str,
) -> gpui::Stateful<gpui::Div> {
    #[cfg(test)]
    crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_string()));
    let id = id.into();
    let probed = crate::probe::track_id(&id, label);
    div()
        .id(id)
        .relative()
        .children(probed)
        .flex_none()
        .size(px(BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(BUTTON / 2.))
        .hover(|button| button.bg(rgba(theme.fill)))
        .child(icon(shape, side, color))
}

#[derive(Clone, Copy, Debug)]
struct MorphAnim {
    from: f32,
    to: f32,
    started: Instant,
}

impl MorphAnim {
    fn value(self, now: Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        let total = PILL_MORPH.as_secs_f32();
        if elapsed >= total {
            return (self.to, false);
        }
        let eased = motion::ease(elapsed / total);
        (self.from + (self.to - self.from) * eased, true)
    }
}

pub struct CapsuleView {
    host: Rc<dyn CapsuleHost>,
    page: PageState,
    title: Arc<str>,
    space: Arc<str>,
    probe: TopBarProbe,
    preference: RestPreference,
    in_toolbar: bool,
    surface: SurfaceStyle,
    capsule: Capsule,
    anim: Option<MorphAnim>,
    open_at: f32,
    query: String,
    find_input: Entity<TextInput>,
    focus_handle: FocusHandle,
}

impl CapsuleView {
    pub fn new(
        host: Rc<dyn CapsuleHost>,
        space: Arc<str>,
        page: PageState,
        cx: &mut Context<Self>,
    ) -> Self {
        let find_input = cx.new(|cx| TextInput::new("Find on page", cx));
        cx.observe(&find_input, |view: &mut Self, input, cx| {
            let typed = input.read(cx).text().to_string();
            if view.capsule.morph(&view.page) == Morph::Find && typed != view.query {
                view.query = typed.clone();
                view.host.capsule(CapsuleAction::Find(typed), cx);
                cx.notify();
            }
        })
        .detach();
        Self {
            host,
            page,
            title: "".into(),
            space,
            probe: TopBarProbe::default(),
            preference: RestPreference::default(),
            in_toolbar: false,
            surface: SurfaceStyle::default(),
            capsule: Capsule::default(),
            anim: None,
            open_at: 0.,
            query: String::new(),
            find_input,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn in_toolbar(mut self) -> Self {
        self.in_toolbar = true;
        self
    }

    pub fn capsule(&self) -> Capsule {
        self.capsule
    }

    pub fn morph(&self) -> Morph {
        self.capsule.morph(&self.page)
    }

    pub fn shape(&self) -> Shape {
        self.capsule.shape(&self.page, self.probe, self.preference)
    }

    pub fn animating(&self) -> bool {
        self.anim.is_some()
    }

    fn sync_morph(&mut self, was_open: bool) {
        let open = matches!(self.shape(), Shape::Pill { .. });
        if open == was_open {
            return;
        }
        let now = Instant::now();
        let from = match self.anim {
            Some(anim) => anim.value(now).0,
            None => self.open_at,
        };
        let to = match open {
            true => 1.,
            false => 0.,
        };
        self.open_at = from;
        self.anim = Some(MorphAnim {
            from,
            to,
            started: now,
        });
    }

    pub fn set_private(&mut self, private: bool, cx: &mut Context<Self>) {
        self.capsule.set_private(private);
        cx.notify();
    }

    pub fn set_title(&mut self, title: Arc<str>, cx: &mut Context<Self>) {
        if self.title == title {
            return;
        }
        self.title = title;
        cx.notify();
    }

    pub fn set_probe(
        &mut self,
        probe: TopBarProbe,
        preference: RestPreference,
        cx: &mut Context<Self>,
    ) {
        if self.probe == probe && self.preference == preference {
            return;
        }
        self.probe = probe;
        self.preference = preference;
        cx.notify();
    }

    pub fn hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !hovered && self.anim.is_some() && matches!(self.shape(), Shape::Pill { .. }) {
            return;
        }
        let was = matches!(self.shape(), Shape::Pill { .. });
        if self.capsule.hover(hovered) {
            self.sync_morph(was);
            cx.notify();
        }
    }

    pub fn side_button(&mut self, button: MouseButton, cx: &mut Context<Self>) -> bool {
        let Some(step) = space_step(button) else {
            return false;
        };
        self.host.capsule(CapsuleAction::StepSpace(step), cx);
        true
    }

    pub fn set_page(
        &mut self,
        space: Arc<str>,
        page: PageState,
        surface: SurfaceStyle,
        cx: &mut Context<Self>,
    ) {
        if self.space == space && self.page == page && self.surface == surface {
            return;
        }
        let was = matches!(self.shape(), Shape::Pill { .. });
        self.capsule.follow(&self.page, &page);
        self.space = space;
        self.page = page;
        self.surface = surface;
        self.sync_morph(was);
        cx.notify();
    }

    pub fn find_selection(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.start_find(window, cx);
        self.find_input
            .update(cx, |input, cx| input.reset(text.into(), window, cx));
    }

    pub fn start_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = matches!(self.shape(), Shape::Pill { .. });
        self.capsule.find();
        self.sync_morph(was);
        let focus = self.find_input.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub fn zoomed(&mut self, cx: &mut Context<Self>) {
        let was = matches!(self.shape(), Shape::Pill { .. });
        self.capsule.zoomed(&self.page);
        self.sync_morph(was);
        cx.notify();
    }

    pub fn open_zoom(&mut self, cx: &mut Context<Self>) {
        let was = matches!(self.shape(), Shape::Pill { .. });
        self.capsule.open_zoom(&self.page);
        self.sync_morph(was);
        cx.notify();
    }

    pub fn act(&mut self, action: CapsuleAction, window: &mut Window, cx: &mut Context<Self>) {
        let was = matches!(self.shape(), Shape::Pill { .. });
        match &action {
            CapsuleAction::FindStep(FindStep::Close) => {
                self.capsule.stop_find();
                self.query.clear();
                self.find_input
                    .update(cx, |input, cx| input.reset("".into(), window, cx));
            }
            CapsuleAction::Zoom(ZoomStep::Reset) => self.capsule.dismiss_zoom(),
            CapsuleAction::ClearSiteData => _ = self.capsule.dismiss(),
            _ => {}
        }
        self.sync_morph(was);
        self.host.capsule(action, cx);
        cx.notify();
    }

    pub fn toggle(&mut self, popover: Popover, window: &mut Window, cx: &mut Context<Self>) {
        let was = matches!(self.shape(), Shape::Pill { .. });
        self.capsule.toggle(popover);
        if self.capsule.popover().is_some() {
            window.focus(&self.focus_handle, cx);
        }
        self.sync_morph(was);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let step = match (keys.key.as_str(), keys.modifiers.shift) {
            ("escape", _) if self.morph() == Morph::Find => FindStep::Close,
            ("enter", false) if self.morph() == Morph::Find => FindStep::Next,
            ("enter", true) if self.morph() == Morph::Find => FindStep::Previous,
            ("escape", _) => {
                let was = matches!(self.shape(), Shape::Pill { .. });
                if self.capsule.dismiss() {
                    self.sync_morph(was);
                    cx.stop_propagation();
                    cx.notify();
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.act(CapsuleAction::FindStep(step), window, cx);
    }

    fn on(
        &self,
        action: CapsuleAction,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |view, _, window, cx| view.act(action.clone(), window, cx))
    }

    fn space_pill(
        &self,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("woven-capsule-space")
            .relative()
            .children(crate::probe::track("woven-capsule-space", "Switch Space"))
            .flex_none()
            .h(px(CHIP))
            .px(px(CHIP_PAD))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(CHIP / 2.))
            .bg(rgba(theme.fill))
            .hover(|pill| pill.bg(rgba(theme.fill2)))
            .text_size(px(CHIP_TEXT))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(theme.ink2))
            .whitespace_nowrap()
            .child(SharedString::from(self.space.to_string()))
            .child(icon(Icon::ChevronDown, CHIP_CHEVRON, theme.ink3))
            .on_click(self.on(CapsuleAction::Spaces, cx))
            .on_mouse_down(Self::BACK, self.step_on(Self::BACK, cx))
            .on_mouse_down(Self::FORWARD, self.step_on(Self::FORWARD, cx))
    }

    const BACK: MouseButton = MouseButton::Navigate(NavigationDirection::Back);
    const FORWARD: MouseButton = MouseButton::Navigate(NavigationDirection::Forward);

    fn step_on(
        &self,
        button: MouseButton,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |view, _, _, cx| {
            if view.side_button(button, cx) {
                cx.stop_propagation();
            }
        })
    }

    pub fn width(&self, shape: Shape, window: &Window) -> f32 {
        match shape {
            Shape::Notch => NOTCH_WIDTH,
            Shape::Private => private_width(
                measure(window, PRIVATE, text::BADGE + 0.5, FontWeight::BOLD),
                measure(window, PRIVATE_LINE, CHIP_TEXT, FontWeight::NORMAL),
            ),
            Shape::Whisper { .. } => {
                whisper_width(measure(
                    window,
                    &self.page.address(),
                    WHISPER_TEXT,
                    FontWeight::MEDIUM,
                )) + marks(&self.page).len() as f32 * (MARK + space::PILL_GAP)
                    + zoom_mark(&self.page).map_or(0., |words| {
                        measure(window, &words, WHISPER_TEXT, FontWeight::MEDIUM) + space::PILL_GAP
                    })
            }
            Shape::Pill { .. } => self.open_width(window).min(MAX_WIDTH),
        }
    }

    pub fn open_width(&self, window: &Window) -> f32 {
        let text =
            |words: &str, size: f32, weight: FontWeight| measure(window, words, size, weight);
        match self.morph() {
            Morph::Page => {
                let mut widths = vec![BUTTON, BUTTON, HAIRLINE];
                match badge(self.page.security) {
                    Some(words) => {
                        widths.push(text(words, PILL_TEXT, FontWeight::SEMIBOLD));
                        widths.push(text("·", PILL_TEXT, FontWeight::NORMAL));
                    }
                    None => widths.push(BUTTON),
                }
                if !self.page.host.is_empty() {
                    widths.push(text(&self.page.address(), PILL_TEXT, FontWeight::MEDIUM) + 1.);
                }
                if !self.title.is_empty() {
                    widths.push(text(&self.title, PILL_TEXT, FontWeight::NORMAL) + 1.);
                }
                widths.extend(marks(&self.page).iter().map(|_| BUTTON));
                if let Some(words) = zoom_mark(&self.page) {
                    widths.push(text(&words, CHIP_TEXT, FontWeight::MEDIUM) + 2. * ZOOM_MARK_PAD);
                }
                if !self.page.extensions.is_empty() {
                    widths.push(BUTTON);
                }
                widths.push(HAIRLINE);
                let chip = text(&self.space, CHIP_TEXT, FontWeight::MEDIUM);
                widths.push(chip + 2. * CHIP_PAD + 4. + CHIP_CHEVRON + 1.);
                row_width(&widths, PAD, space::PILL_GAP)
            }
            Morph::Find => {
                let typed = text(&self.query, text::LABEL, FontWeight::NORMAL).max(FIND_MIN);
                let counted = text(&count(self.page.matches), CHIP_TEXT, FontWeight::NORMAL);
                let widths = [GLYPH, typed, counted, HAIRLINE, BUTTON, BUTTON, BUTTON];
                row_width(&widths, PAD, FIND_GAP) + FIND_PAD - PAD
            }
            Morph::Call => CALL_WIDTH,
            Morph::Zoom => ZOOM_WIDTH,
        }
    }

    fn whisper(
        &self,
        theme: &'static Theme,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        glass::pill_pane(theme, self.surface, radius::PILL)
            .id("woven-capsule-whisper")
            .relative()
            .children(crate::probe::track(
                "woven-capsule-whisper",
                self.page.address().to_string(),
            ))
            .cursor_pointer()
            .h(px(WHISPER))
            .w(px(width))
            .px(px(WHISPER_PAD))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(WHISPER_TEXT))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(theme.ink2))
            .whitespace_nowrap()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.page.address().to_string())),
            )
            .children(marks(&self.page).into_iter().map(|(id, shape, label)| {
                #[cfg(test)]
                crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_string()));
                let probed = crate::probe::track_id(&id.into(), label);
                div()
                    .id(id)
                    .relative()
                    .children(probed)
                    .flex_none()
                    .ml(px(space::PILL_GAP))
                    .size(px(MARK))
                    .child(icon(shape, MARK, theme.signal))
                    .on_click(cx.listener(|view, _, window, cx| {
                        cx.stop_propagation();
                        view.toggle(Popover::SiteControls, window, cx)
                    }))
            }))
            .children(zoom_mark(&self.page).map(|words| {
                self.zoom_mark_view(words, cx)
                    .ml(px(space::PILL_GAP))
                    .text_color(rgba(theme.ink3))
            }))
            .on_click(self.on(CapsuleAction::OpenField, cx))
    }

    fn zoom_mark_view(&self, words: String, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(words.clone()));
        let id: gpui::ElementId = "woven-capsule-zoom-mark".into();
        let probed = crate::probe::track_id(&id, ZOOM_MARK);
        div()
            .id(id)
            .relative()
            .children(probed)
            .flex_none()
            .flex()
            .items_center()
            .font_weight(FontWeight::MEDIUM)
            .child(words)
            .on_click(cx.listener(|view, _, _, cx| {
                cx.stop_propagation();
                view.open_zoom(cx)
            }))
    }

    fn notch(&self, theme: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rim = match glass::dark(theme) {
            true => 0xFFFFFF55,
            false => 0x0F172A55,
        };
        div()
            .id("woven-capsule-notch")
            .relative()
            .children(crate::probe::track("woven-capsule-notch", "Top Pill"))
            .w(px(NOTCH_WIDTH + 24.))
            .h(px(18.))
            .flex()
            .items_start()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|view, _, _, cx| view.hover(true, cx)))
            .child(
                div()
                    .w(px(NOTCH_WIDTH))
                    .h(px(NOTCH_HEIGHT))
                    .rounded(px(NOTCH_HEIGHT / 2.))
                    .bg(rgba(theme.notch))
                    .border(px(0.5))
                    .border_color(rgba(rim)),
            )
    }

    fn private_pill(&self, theme: &'static Theme, width: f32) -> impl IntoElement + use<> {
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(PRIVATE.into()));
        glass::pill_pane(theme, self.surface, PRIVATE_HEIGHT / 2.)
            .h(px(PRIVATE_HEIGHT))
            .w(px(width))
            .px(px(PRIVATE_PAD))
            .flex()
            .items_center()
            .gap(px(space::PILL_GAP))
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .px(px(PRIVATE_BADGE_PAD))
                    .py(px(2.))
                    .rounded(px(radius::KEYCAP))
                    .bg(rgba(theme.fill2))
                    .text_size(px(text::BADGE + 0.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(theme.ink))
                    .child(PRIVATE),
            )
            .child(
                div()
                    .text_size(px(CHIP_TEXT))
                    .text_color(rgba(theme.ink3))
                    .child(PRIVATE_LINE),
            )
    }

    fn travel(
        &self,
        theme: &'static Theme,
        id: &'static str,
        back: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        #[cfg(test)]
        crate::button::BUILT.with_borrow_mut(|built| built.push(id.into()));
        let (action, enabled) = match back {
            true => (CapsuleAction::Back, self.page.can_back),
            false => (CapsuleAction::Forward, self.page.can_forward),
        };
        let color = match enabled {
            true => theme.ink3,
            false => theme.ink4,
        };
        div()
            .id(id)
            .flex_none()
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(BUTTON / 2.))
            .when(enabled, |button| {
                button
                    .hover(|button| button.bg(rgba(theme.fill)))
                    .on_click(self.on(action, cx))
            })
            .child(chevron(back, color))
            .into_any_element()
    }

    fn page_row(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let controls =
            |view: &mut Self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                view.toggle(Popover::SiteControls, window, cx)
            };
        let mut row = vec![
            self.travel(theme, "woven-capsule-back", true, cx),
            self.travel(theme, "woven-capsule-forward", false, cx),
            hairline(theme),
        ];
        match badge(self.page.security) {
            Some(words) => {
                row.push(
                    div()
                        .id("woven-capsule-not-secure")
                        .flex_none()
                        .text_size(px(PILL_TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(theme.signal))
                        .child(words)
                        .on_click(cx.listener(controls))
                        .into_any_element(),
                );
                row.push(
                    div()
                        .flex_none()
                        .text_size(px(PILL_TEXT))
                        .text_color(rgba(theme.ink4))
                        .child("·")
                        .into_any_element(),
                );
            }
            None => row.push(
                glyph_button(
                    "woven-capsule-tune",
                    theme,
                    Icon::Tune,
                    GLYPH,
                    theme.ink3,
                    "Site Controls",
                )
                .on_click(cx.listener(controls))
                .into_any_element(),
            ),
        }
        let title = (!self.title.is_empty()).then(|| {
            div()
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
                .text_color(rgba(theme.ink3))
                .child(SharedString::from(self.title.to_string()))
        });
        row.push(
            div()
                .id("woven-capsule-host")
                .relative()
                .children(crate::probe::track(
                    "woven-capsule-host",
                    self.page.address().to_string(),
                ))
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .gap(px(space::PILL_GAP))
                .text_size(px(PILL_TEXT))
                .text_color(rgba(theme.ink))
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_none()
                        .max_w_full()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(SharedString::from(self.page.address().to_string())),
                )
                .children(title)
                .on_click(self.on(CapsuleAction::OpenField, cx))
                .into_any_element(),
        );
        for (id, shape, label) in marks(&self.page) {
            row.push(
                glyph_button(id, theme, shape, GLYPH, theme.signal, label)
                    .on_click(cx.listener(controls))
                    .into_any_element(),
            );
        }
        if let Some(words) = zoom_mark(&self.page) {
            row.push(
                self.zoom_mark_view(words, cx)
                    .px(px(ZOOM_MARK_PAD))
                    .h(px(BUTTON))
                    .rounded(px(BUTTON / 2.))
                    .text_size(px(CHIP_TEXT))
                    .text_color(rgba(theme.ink2))
                    .hover(|mark| mark.bg(rgba(theme.fill)))
                    .into_any_element(),
            );
        }
        if !self.page.extensions.is_empty() {
            row.push(
                glyph_button(
                    "woven-capsule-extensions",
                    theme,
                    Icon::Puzzle,
                    GLYPH,
                    theme.ink,
                    "Extensions",
                )
                .on_click(
                    cx.listener(|view, _, window, cx| view.toggle(Popover::Extensions, window, cx)),
                )
                .into_any_element(),
            );
        }
        row.push(hairline(theme));
        row.push(self.space_pill(theme, cx).into_any_element());
        row
    }

    fn find_row(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        vec![
            div()
                .w(px(FIND_PAD - PAD - FIND_GAP).max(px(0.)))
                .into_any_element(),
            icon(Icon::Search, GLYPH, theme.ink3).into_any_element(),
            div()
                .flex_1()
                .min_w(px(FIND_MIN))
                .text_size(px(text::LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(theme.ink))
                .child(self.find_input.clone())
                .into_any_element(),
            div()
                .flex_none()
                .text_size(px(CHIP_TEXT))
                .text_color(rgba(theme.ink3))
                .child(count(self.page.matches))
                .into_any_element(),
            hairline(theme),
            glyph_button(
                "woven-find-up",
                theme,
                Icon::ChevronUp,
                12.,
                theme.ink2,
                "Previous",
            )
            .map(keep_focus)
            .on_click(self.on(CapsuleAction::FindStep(FindStep::Previous), cx))
            .into_any_element(),
            glyph_button(
                "woven-find-down",
                theme,
                Icon::ChevronDown,
                12.,
                theme.ink2,
                "Next",
            )
            .map(keep_focus)
            .on_click(self.on(CapsuleAction::FindStep(FindStep::Next), cx))
            .into_any_element(),
            glyph_button(
                "woven-find-close",
                theme,
                Icon::Close,
                11.,
                theme.ink3,
                "Close Find",
            )
            .on_click(self.on(CapsuleAction::FindStep(FindStep::Close), cx))
            .into_any_element(),
        ]
    }

    fn call_row(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let call = self.page.call.unwrap_or_default();
        let (shape, words) = match (call.camera, call.muted) {
            (true, _) => (Icon::Camera, "On a call"),
            (false, true) => (Icon::MicOff, "Muted"),
            (false, false) => (Icon::Mic, "Microphone on"),
        };
        let label = match call.muted {
            true => "Unmute",
            false => "Mute",
        };
        vec![
            icon(shape, GLYPH, theme.ink2).into_any_element(),
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(PILL_TEXT))
                .text_color(rgba(theme.ink2))
                .child(format!("{words} · {}", self.page.host))
                .into_any_element(),
            button("woven-call-mute", theme, label, Weight::Quiet)
                .on_press(self.on(CapsuleAction::Mute(!call.muted), cx))
                .into_any_element(),
        ]
    }

    fn zoom_row(&self, theme: &'static Theme, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        vec![
            icon(Icon::Zoom, GLYPH, theme.ink2).into_any_element(),
            div()
                .flex_1()
                .text_size(px(PILL_TEXT))
                .text_color(rgba(theme.ink))
                .child(format!("{}%", self.page.zoom))
                .into_any_element(),
            button("woven-zoom-out", theme, "−", Weight::Plain)
                .on_press(self.on(CapsuleAction::Zoom(ZoomStep::Out), cx))
                .into_any_element(),
            button("woven-zoom-in", theme, "+", Weight::Plain)
                .on_press(self.on(CapsuleAction::Zoom(ZoomStep::In), cx))
                .into_any_element(),
            button("woven-zoom-reset", theme, "Reset", Weight::Quiet)
                .on_press(self.on(CapsuleAction::Zoom(ZoomStep::Reset), cx))
                .into_any_element(),
        ]
    }

    fn popover_rows(
        &self,
        theme: &'static Theme,
        popover: Popover,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let row = |id: gpui::ElementId, label: &str| {
            #[cfg(test)]
            if !label.is_empty() {
                crate::button::BUILT.with_borrow_mut(|built| built.push(label.to_string()));
            }
            let label = label.to_string();
            let probed = crate::probe::track_id(&id, label.clone());
            div()
                .id(id)
                .relative()
                .children(probed)
                .flex_none()
                .h(px(ROW))
                .px(px(ROW_PAD))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::PILL_GAP))
                .rounded(px(ROW_RADIUS))
                .hover(|row| row.bg(rgba(theme.lift)).shadow(glass::lifted(theme)))
                .text_size(px(PILL_TEXT))
                .text_color(rgba(theme.ink2))
                .whitespace_nowrap()
                .when(!label.is_empty(), |row| {
                    row.child(div().min_w_0().truncate().child(label))
                })
        };
        let value = |words: &str, color: u32| {
            #[cfg(test)]
            crate::button::BUILT.with_borrow_mut(|built| built.push(words.to_string()));
            div()
                .flex_none()
                .text_size(px(CHIP_TEXT))
                .text_color(rgba(color))
                .child(words.to_string())
        };
        let separator = || {
            div()
                .flex_none()
                .h(px(HAIRLINE))
                .mx(px(6.))
                .my(px((SEPARATOR - HAIRLINE) / 2.))
                .bg(rgba(theme.hair))
                .into_any_element()
        };
        match popover {
            Popover::SiteControls => {
                let page = &self.page;
                let blocked = page.agents_blocked;
                let sensitive = page.agents_sensitive;
                let link = security_link(page.security).map(|words| {
                    let color = match page.security {
                        SecurityVerdict::NotSecure => theme.signal,
                        _ => theme.ink3,
                    };
                    div()
                        .id("woven-site-security")
                        .relative()
                        .children(crate::probe::track("woven-site-security", words))
                        .text_size(px(WHISPER_TEXT))
                        .text_color(rgba(color))
                        .child(format!("{words} ›"))
                        .on_click(self.on(CapsuleAction::ShowSecurity, cx))
                });
                let cookies = page.cookies.map(|cookies| {
                    div()
                        .flex_none()
                        .text_size(px(WHISPER_TEXT))
                        .text_color(rgba(theme.ink3))
                        .child(format!("Cookies · {cookies}"))
                });
                let mut rows = vec![
                    div()
                        .flex_none()
                        .h(px(SITE_HEADER))
                        .px(px(ROW_PAD))
                        .pt(px(6.))
                        .pb(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b(px(HAIRLINE))
                        .border_color(rgba(theme.hair))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(text::LABEL))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgba(theme.ink))
                                        .child(page.host.to_string()),
                                )
                                .children(link),
                        )
                        .children(cookies)
                        .into_any_element(),
                    match page.camera_embargoed {
                        true => row("woven-site-camera".into(), "Camera & Microphone")
                            .child(value(EMBARGOED, theme.signal))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(
                                    SitePermission::Camera,
                                    SiteValue::Allowed,
                                ),
                                cx,
                            ))
                            .into_any_element(),
                        false => row("woven-site-camera".into(), "Camera & Microphone")
                            .child(value(page.camera.label(), theme.ink3))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(
                                    SitePermission::Camera,
                                    page.camera.toggled(),
                                ),
                                cx,
                            ))
                            .into_any_element(),
                    },
                    match page.asking_quietly || page.notifications_embargoed {
                        true => row("woven-site-notifications".into(), "Notifications")
                            .child(value(
                                match page.asking_quietly {
                                    true => NOTIFICATIONS_ASKING,
                                    false => EMBARGOED,
                                },
                                theme.signal,
                            ))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(
                                    SitePermission::Notifications,
                                    SiteValue::Allowed,
                                ),
                                cx,
                            ))
                            .into_any_element(),
                        false => row("woven-site-notifications".into(), "Notifications")
                            .child(value(page.notifications.label(), theme.ink3))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(
                                    SitePermission::Notifications,
                                    page.notifications.toggled(),
                                ),
                                cx,
                            ))
                            .into_any_element(),
                    },
                    separator(),
                    row("woven-site-agents".into(), AGENTS_ROW)
                        .child(value(agents_value(blocked), theme.ink2))
                        .on_click(self.on(CapsuleAction::BlockAgents(!blocked), cx))
                        .into_any_element(),
                    row("woven-site-sensitive".into(), SENSITIVE_ROW)
                        .child(value(sensitive_value(sensitive), theme.ink2))
                        .on_click(self.on(CapsuleAction::MarkSensitive(!sensitive), cx))
                        .into_any_element(),
                    row("woven-site-clear".into(), CLEAR_SITE_DATA)
                        .on_click(self.on(CapsuleAction::ClearSiteData, cx))
                        .into_any_element(),
                ];
                if let Some((on, count)) = &page.blocking {
                    let state = match (*on, count.is_empty()) {
                        (false, _) => "Off".to_string(),
                        (true, true) => "On".to_string(),
                        (true, false) => format!("On · {count} blocked"),
                    };
                    rows.insert(
                        3,
                        row("woven-site-blocker".into(), "Block ads on this site")
                            .child(value(&state, theme.ink2))
                            .on_click(self.on(CapsuleAction::BlockAds(!*on), cx))
                            .into_any_element(),
                    );
                }
                if let Some(on) = page.system_engine {
                    let label = if on {
                        "Reload in Woven’s engine"
                    } else {
                        "Reload in Safari’s engine"
                    };
                    rows.insert(
                        3,
                        row("woven-site-engine".into(), label)
                            .on_click(self.on(CapsuleAction::SystemEngine(!on), cx))
                            .into_any_element(),
                    );
                }
                if let Some(state) = page.auto_picture_in_picture {
                    let to = match state {
                        SiteValue::Allowed => SiteValue::Blocked,
                        _ => SiteValue::Allowed,
                    };
                    rows.insert(
                        3,
                        row("woven-site-auto-pip".into(), "Automatic Picture in Picture")
                            .child(value(state.label(), theme.ink3))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(
                                    SitePermission::AutoPictureInPicture,
                                    to,
                                ),
                                cx,
                            ))
                            .into_any_element(),
                    );
                }
                if let Some(floating) = page.picture_in_picture {
                    let label = if floating {
                        "Return video to tab"
                    } else {
                        "Enter Picture in Picture"
                    };
                    rows.insert(
                        3,
                        row("woven-site-pip".into(), label)
                            .on_click(self.on(CapsuleAction::PictureInPicture(!floating), cx))
                            .into_any_element(),
                    );
                }
                if popups_row(page) {
                    let (words, color, to) = match page.blocked_popups {
                        0 => (
                            page.popups.label().to_string(),
                            theme.ink3,
                            SiteValue::Blocked,
                        ),
                        blocked => (
                            format!("{POPUPS_BLOCKED} · {blocked}"),
                            theme.signal,
                            SiteValue::Allowed,
                        ),
                    };
                    rows.insert(
                        3,
                        row("woven-site-popups".into(), "Pop-ups")
                            .child(value(&words, color))
                            .on_click(self.on(
                                CapsuleAction::SitePermission(SitePermission::Popups, to),
                                cx,
                            ))
                            .into_any_element(),
                    );
                }
                rows
            }
            Popover::Extensions => {
                let mut rows = vec![
                    div()
                        .flex_none()
                        .h(px(EXTENSIONS_HEADER))
                        .px(px(ROW_PAD))
                        .pt(px(4.))
                        .pb(px(6.))
                        .text_size(px(WHISPER_TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(theme.ink3))
                        .child("EXTENSIONS")
                        .into_any_element(),
                ];
                rows.extend(self.page.extensions.iter().enumerate().map(|(at, name)| {
                    let pinned = self.page.pinned_extensions.contains(name);
                    let cue = match pinned {
                        true => "Pinned",
                        false => "On click",
                    };
                    #[cfg(test)]
                    crate::button::BUILT.with_borrow_mut(|built| built.push(name.to_string()));
                    row(("woven-extension", at).into(), "")
                        .text_color(rgba(theme.ink))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(space::PILL_GAP))
                                .child(monogram(theme, size::ICON, model::monogram(name)))
                                .child(div().min_w_0().truncate().child(name.to_string())),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(text::MONO)
                                .text_size(px(WHISPER_TEXT))
                                .text_color(rgba(theme.ink3))
                                .child(cue),
                        )
                        .on_click(self.on(CapsuleAction::Extension(name.clone()), cx))
                        .into_any_element()
                }));
                rows.push(separator());
                rows.push(
                    row("woven-extensions-manage".into(), MANAGE_EXTENSIONS)
                        .child(icon(Icon::ChevronRight, 11., theme.ink3))
                        .on_click(self.on(CapsuleAction::ManageExtensions, cx))
                        .into_any_element(),
                );
                rows
            }
        }
    }
}

impl CapsuleView {
    pub fn space(&self) -> &str {
        &self.space
    }
}

impl Capsule {
    fn dismiss_zoom(&mut self) {
        self.zooming = false;
    }
}

impl Focusable for CapsuleView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CapsuleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = if self.capsule.private {
            Theme::of(true)
        } else {
            theme_of(window, cx)
        };
        let standalone = self.in_toolbar && self.capsule.popover().is_some();
        let shape = self.shape();
        let target_open = matches!(shape, Shape::Pill { .. });
        let (t, moving) = match self.anim {
            Some(anim) => {
                let (value, active) = anim.value(Instant::now());
                self.open_at = value;
                if active {
                    window.request_animation_frame();
                } else {
                    self.anim = None;
                    let entity = cx.entity().downgrade();
                    cx.defer(move |cx| _ = entity.update(cx, |_, cx| cx.notify()));
                }
                (value, active)
            }
            None => {
                let resting = match target_open {
                    true => 1.,
                    false => 0.,
                };
                self.open_at = resting;
                (resting, false)
            }
        };
        let rest_shape = self.capsule.shape(&self.page, self.probe, self.preference);
        let rest_shape = match rest_shape {
            Shape::Pill { .. } => rest(self.probe, self.preference),
            other => other,
        };
        let open_w = self.width(
            Shape::Pill {
                top: pill_top(self.probe.header_height_px),
            },
            window,
        );
        let rest_w = self.width(rest_shape, window);
        let (rest_h, rest_top) = match rest_shape {
            Shape::Notch => (NOTCH_HEIGHT, NOTCH_TOP),
            Shape::Private => (PRIVATE_HEIGHT, PRIVATE_TOP),
            Shape::Whisper { top } => (WHISPER, top),
            Shape::Pill { top } => (size::PILL, top),
        };
        let open_top = pill_top(self.probe.header_height_px);
        let top = match moving {
            true => rest_top + (open_top - rest_top) * t,
            false => match shape {
                Shape::Notch => NOTCH_TOP,
                Shape::Private => PRIVATE_TOP,
                Shape::Whisper { top } | Shape::Pill { top } => top,
            },
        };
        let row = |view: &mut Self, cx: &mut Context<Self>| match view.morph() {
            Morph::Page => view.page_row(theme, cx),
            Morph::Find => view.find_row(theme, cx),
            Morph::Call => view.call_row(theme, cx),
            Morph::Zoom => view.zoom_row(theme, cx),
        };
        let gap = match self.morph() {
            Morph::Find => FIND_GAP,
            _ => space::PILL_GAP,
        };
        let pill = match (moving, shape) {
            (false, Shape::Notch) => self.notch(theme, cx).into_any_element(),
            (false, Shape::Private) => self.private_pill(theme, rest_w).into_any_element(),
            (false, Shape::Whisper { .. }) => self.whisper(theme, rest_w, cx).into_any_element(),
            (false, Shape::Pill { .. }) => glass::pill_pane(theme, self.surface, radius::PILL)
                .h(px(size::PILL))
                .w(px(open_w))
                .max_w_full()
                .px(px(PAD))
                .flex()
                .items_center()
                .gap(px(gap))
                .whitespace_nowrap()
                .children(row(self, cx))
                .into_any_element(),
            (true, _) => {
                let width = rest_w + (open_w - rest_w) * t;
                let height = rest_h + (size::PILL - rest_h) * t;
                let controls = ((t - 0.25) / 0.75).clamp(0., 1.);
                let body = match target_open || t >= 0.4 {
                    true => div()
                        .w(px(open_w - 2. * PAD))
                        .flex_none()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(gap))
                        .whitespace_nowrap()
                        .opacity(controls)
                        .children(row(self, cx))
                        .into_any_element(),
                    false => div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(WHISPER_TEXT))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(theme.ink2))
                        .whitespace_nowrap()
                        .opacity(1. - controls)
                        .child(SharedString::from(self.page.address().to_string()))
                        .into_any_element(),
                };
                glass::pill_pane(theme, self.surface, radius::PILL)
                    .h(px(height))
                    .w(px(width))
                    .px(px(PAD + (WHISPER_PAD - PAD) * (1. - t)))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(body)
                    .into_any_element()
            }
        };
        let pill = div()
            .id("woven-capsule-pill")
            .pt(px(top))
            .flex()
            .justify_center()
            .on_hover(cx.listener(|view, hovered: &bool, _, cx| view.hover(*hovered, cx)))
            .child(pill);
        let popover = self.capsule.popover().map(|popover| {
            div()
                .mt(px(space::DETACHED))
                .w(px(popover_width(popover)))
                .p(px(POPOVER_PAD))
                .flex()
                .flex_col()
                .gap(px(ROW_GAP))
                .rounded(px(POPOVER_RADIUS))
                .bg(if standalone {
                    rgba(theme.page).into()
                } else {
                    glass::tint(theme)
                })
                .shadow(glass::shadows(theme))
                .children(self.popover_rows(theme, popover, cx))
        });
        div()
            .id("woven-capsule")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .capture_key_down(cx.listener(Self::key_down))
            .when(!standalone, |view| view.child(pill))
            .children(popover)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::model::Call;

    fn secure() -> PageState {
        PageState {
            host: "nordicbank.example".into(),
            security: SecurityVerdict::Secure,
            ..PageState::default()
        }
    }

    #[test]
    fn only_the_engines_verdict_can_raise_the_amber_badge() {
        assert_eq!(badge(SecurityVerdict::NotSecure), Some(NOT_SECURE));
        assert_eq!(badge(SecurityVerdict::Secure), None);
        assert_eq!(badge(SecurityVerdict::Internal), None);
        let plain_http = PageState {
            host: "http://old.example".into(),
            ..PageState::default()
        };
        assert_eq!(
            badge(plain_http.security),
            None,
            "a scheme in the host string is never a verdict"
        );
    }

    #[test]
    fn find_outranks_a_call_which_outranks_zoom() {
        let mut capsule = Capsule::default();
        let mut page = secure();
        assert_eq!(capsule.morph(&page), Morph::Page);
        page.zoom = 125;
        capsule.zoomed(&page);
        assert_eq!(capsule.morph(&page), Morph::Zoom);
        page.call = Some(Call {
            microphone: true,
            ..Call::default()
        });
        assert_eq!(capsule.morph(&page), Morph::Call);
        capsule.find();
        assert_eq!(capsule.morph(&page), Morph::Find);
        capsule.stop_find();
        assert_eq!(capsule.morph(&page), Morph::Call);
        page.call = None;
        assert_eq!(capsule.morph(&page), Morph::Zoom);
        assert!(capsule.dismiss());
        assert_eq!(capsule.morph(&page), Morph::Page);
    }

    #[test]
    fn a_new_site_closes_popovers_and_a_reset_zoom_ends_the_zoom_pill() {
        let mut capsule = Capsule::default();
        let mut page = secure();
        capsule.toggle(Popover::SiteControls);
        assert_eq!(capsule.popover(), Some(Popover::SiteControls));
        capsule.toggle(Popover::SiteControls);
        assert_eq!(capsule.popover(), None, "the same icon closes it");
        capsule.toggle(Popover::Extensions);
        let elsewhere = PageState {
            host: "meridian.example".into(),
            ..secure()
        };
        capsule.follow(&page, &elsewhere);
        assert_eq!(capsule.popover(), None);
        page.zoom = 90;
        capsule.zoomed(&page);
        let reset = PageState {
            zoom: 100,
            ..page.clone()
        };
        capsule.follow(&page, &reset);
        assert_eq!(capsule.morph(&reset), Morph::Page);
    }

    #[test]
    fn the_match_count_reads_naturally() {
        assert_eq!(count(None), "");
        assert_eq!(count(Some(Matches { at: 2, of: 3 })), "2 of 3");
        assert_eq!(count(Some(Matches { at: 0, of: 0 })), "No matches");
        assert_eq!(count(Some(Matches { at: 0, of: 4 })), "1 of 4");
    }

    #[test]
    fn the_pill_hugs_its_row_centres_over_the_page_and_never_outgrows_it() {
        let shape = Shape::Pill { top: pill_top(0.) };
        for left in [56., 20., 0.] {
            let rect = frame(1400., left, shape, 380.);
            assert_eq!(rect.width, 380., "the pill hugs its content");
            assert!(((rect.x - left) - (1400. - rect.right())).abs() < 0.01);
        }
        assert_eq!(frame(1400., 0., shape, 900.).width, MAX_WIDTH);
        let narrow = frame(420., 56., shape, 500.);
        assert!(narrow.right() <= 420. - space::TOP + 0.01);
        let row = row_width(&[BUTTON, BUTTON, HAIRLINE, 80.], PAD, space::PILL_GAP);
        assert_eq!(
            row,
            2. * PAD + 2. * BUTTON + HAIRLINE + 80. + 3. * space::PILL_GAP
        );
    }

    #[test]
    fn popovers_keep_their_blueprint_widths_and_grow_with_extensions() {
        assert_eq!(popover_width(Popover::SiteControls), 300.);
        assert_eq!(popover_width(Popover::Extensions), 280.);
        let two = popover_height(Popover::Extensions, 2);
        let three = popover_height(Popover::Extensions, 3);
        assert_eq!(three - two, ROW + ROW_GAP);
        let site = popover_height(Popover::SiteControls, 0);
        assert_eq!(
            site,
            2. * POPOVER_PAD + SITE_HEADER + 5. * ROW + SEPARATOR + 6. * ROW_GAP
        );
    }

    #[test]
    fn the_whisper_sits_in_the_middle_of_the_sites_header_and_hover_grows_around_it() {
        assert_eq!(whisper_top(48.), 13.);
        assert_eq!(pill_top(48.), 6.);
        assert_eq!(whisper_top(60.), 19.);
        assert_eq!(pill_top(60.), 12.);
        assert_eq!(whisper_top(36.), 8.);
        assert_eq!(whisper_top(68.), 22.);
        assert_eq!(pill_top(68.), 14.);
        for hero in [69., 120., 400.] {
            assert_eq!(whisper_top(hero), REST_TOP, "a hero is not a header bar");
        }
        assert_eq!(whisper_top(0.), REST_TOP, "no header found");
        assert_eq!(whisper_top(30.), REST_TOP);
        let probe = TopBarProbe {
            top_center_occupied: false,
            header_height_px: 48.,
        };
        let whisper = frame(1400., 56., rest(probe, RestPreference::Smart), 90.);
        let pill = frame(1400., 56., Shape::Pill { top: pill_top(48.) }, 400.);
        assert_eq!((whisper.y, whisper.height), (13., WHISPER));
        assert_eq!((pill.y, pill.height), (6., size::PILL));
        let centre = |rect: Rect| (rect.x + rect.width / 2., rect.y + rect.height / 2.);
        assert_eq!(centre(whisper), centre(pill), "hover grows symmetrically");
    }

    #[test]
    fn a_crowded_header_or_the_minimal_preference_tucks_into_a_notch() {
        let crowded = TopBarProbe {
            top_center_occupied: true,
            header_height_px: 48.,
        };
        assert_eq!(rest(crowded, RestPreference::Smart), Shape::Notch);
        let open = TopBarProbe {
            top_center_occupied: false,
            ..crowded
        };
        assert_eq!(rest(open, RestPreference::Minimal), Shape::Notch);
        assert_eq!(
            rest(open, RestPreference::Smart),
            Shape::Whisper { top: 13. }
        );
        let notch = frame(1400., 56., Shape::Notch, 90.);
        assert_eq!(
            (notch.y, notch.width, notch.height),
            (NOTCH_TOP, NOTCH_WIDTH, NOTCH_HEIGHT)
        );
        assert!(((notch.x - 56.) - (1400. - notch.right())).abs() < 0.01);
    }

    #[test]
    fn hover_find_and_popovers_open_the_full_pill_and_leaving_rests_it_again() {
        let page = secure();
        let probe = TopBarProbe {
            top_center_occupied: true,
            header_height_px: 48.,
        };
        let mut capsule = Capsule::default();
        assert_eq!(
            capsule.shape(&page, probe, RestPreference::Smart),
            Shape::Notch
        );
        assert!(capsule.hover(true));
        assert!(!capsule.hover(true), "no redraw for the same hover");
        assert_eq!(
            capsule.shape(&page, probe, RestPreference::Smart),
            Shape::Pill { top: 6. }
        );
        capsule.hover(false);
        capsule.find();
        assert_eq!(
            capsule.shape(&page, probe, RestPreference::Minimal),
            Shape::Pill { top: 6. },
            "find morphs the pill in place"
        );
        capsule.stop_find();
        capsule.toggle(Popover::SiteControls);
        assert!(matches!(
            capsule.shape(&page, probe, RestPreference::Smart),
            Shape::Pill { .. }
        ));
        capsule.dismiss();
        assert_eq!(
            capsule.shape(&page, probe, RestPreference::Smart),
            Shape::Notch
        );
    }

    #[test]
    fn mouse_side_buttons_step_spaces_and_other_buttons_do_not() {
        assert_eq!(
            space_step(MouseButton::Navigate(NavigationDirection::Back)),
            Some(SpaceStep::Previous)
        );
        assert_eq!(
            space_step(MouseButton::Navigate(NavigationDirection::Forward)),
            Some(SpaceStep::Next)
        );
        for other in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            assert_eq!(space_step(other), None);
        }
    }

    #[test]
    fn the_whisper_fits_its_measured_domain_within_bounds() {
        assert_eq!(whisper_width(0.), WHISPER_MIN);
        assert_eq!(whisper_width(60.), 60. + 2. * WHISPER_PAD);
        assert!(whisper_width(estimate("github.com", WHISPER_TEXT)) < 100.);
        assert_eq!(whisper_width(1000.), WHISPER_MAX);
    }

    #[test]
    fn an_empty_space_rests_as_a_notch_and_a_private_one_as_the_private_pill() {
        let blank = PageState::default();
        let probe = TopBarProbe::default();
        let mut capsule = Capsule::default();
        assert_eq!(
            capsule.shape(&blank, probe, RestPreference::Smart),
            Shape::Notch
        );
        capsule.set_private(true);
        assert_eq!(
            capsule.shape(&blank, probe, RestPreference::Smart),
            Shape::Private
        );
        assert!(matches!(
            capsule.shape(&secure(), probe, RestPreference::Smart),
            Shape::Whisper { .. }
        ));
        let private = frame(1400., 0., Shape::Private, 180.);
        assert_eq!(
            (private.y, private.height, private.width),
            (PRIVATE_TOP, PRIVATE_HEIGHT, 180.)
        );
    }

    #[derive(Default)]
    struct Recorder {
        actions: RefCell<Vec<CapsuleAction>>,
    }

    impl CapsuleHost for Recorder {
        fn capsule(&self, action: CapsuleAction, _: &mut App) {
            self.actions.borrow_mut().push(action);
        }
    }

    fn open(
        page: PageState,
        cx: &mut TestAppContext,
    ) -> (Entity<CapsuleView>, Rc<Recorder>, &mut VisualTestContext) {
        cx.update(woven_text_input::bind_keys);
        let host = Rc::new(Recorder::default());
        let capsule_host: Rc<dyn CapsuleHost> = host.clone();
        let (view, cx) = cx.add_window_view(|_, cx| {
            CapsuleView::new(capsule_host, "Nordic Bank".into(), page, cx)
        });
        cx.run_until_parked();
        (view, host, cx)
    }

    fn drawn(label: &str, view: &Entity<CapsuleView>, cx: &mut VisualTestContext) -> bool {
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        crate::button::BUILT
            .take()
            .iter()
            .any(|built| built == label)
    }

    #[gpui::test]
    fn find_selection_starts_one_search_and_is_ready_to_replace(cx: &mut TestAppContext) {
        let (view, host, cx) = open(secure(), cx);
        view.update_in(cx, |view, window, cx| {
            view.find_selection("sample 一".into(), window, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            &*host.actions.borrow(),
            &[CapsuleAction::Find("sample 一".into())]
        );
        cx.simulate_input("new");
        assert_eq!(
            host.actions.borrow().last(),
            Some(&CapsuleAction::Find("new".into()))
        );
        cx.simulate_keystrokes("escape");
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Page);
    }

    #[gpui::test]
    fn find_morphs_in_place_types_steps_and_closes(cx: &mut TestAppContext) {
        let (view, host, cx) = open(secure(), cx);
        assert!(
            !drawn("Site Controls", &view, cx),
            "the whisper rests quiet"
        );
        view.update(cx, |view, cx| view.hover(true, cx));
        assert!(
            drawn("Site Controls", &view, cx),
            "a secure page shows the calm tune icon"
        );
        view.update_in(cx, |view, window, cx| view.start_find(window, cx));
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Find);
        assert!(drawn("Next", &view, cx) && drawn("Close Find", &view, cx));
        cx.simulate_input("fee");
        cx.simulate_keystrokes("enter");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_keystrokes("escape");
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Page);
        let actions = host.actions.borrow();
        assert_eq!(
            actions.last(),
            Some(&CapsuleAction::FindStep(FindStep::Close))
        );
        assert!(actions.contains(&CapsuleAction::Find("fee".into())));
        assert!(actions.contains(&CapsuleAction::FindStep(FindStep::Next)));
        assert!(actions.contains(&CapsuleAction::FindStep(FindStep::Previous)));
    }

    #[gpui::test]
    fn site_controls_offer_blocking_agents_and_the_not_secure_badge_replaces_the_tune_icon(
        cx: &mut TestAppContext,
    ) {
        let page = PageState {
            security: SecurityVerdict::NotSecure,
            ..secure()
        };
        let (view, host, cx) = open(page, cx);
        view.update(cx, |view, cx| view.hover(true, cx));
        assert!(!drawn("Site Controls", &view, cx));
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn(AGENTS_ROW, &view, cx));
        view.update_in(cx, |view, window, cx| {
            view.act(CapsuleAction::BlockAgents(true), window, cx)
        });
        cx.simulate_keystrokes("escape");
        assert_eq!(view.read_with(cx, |view, _| view.capsule().popover()), None);
        assert_eq!(*host.actions.borrow(), [CapsuleAction::BlockAgents(true)]);
    }

    #[gpui::test]
    fn site_controls_offer_the_sensitive_check_beside_off_limits(cx: &mut TestAppContext) {
        let page = PageState {
            agents_sensitive: true,
            ..secure()
        };
        let (view, host, cx) = open(page, cx);
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn(AGENTS_ROW, &view, cx) && drawn(SENSITIVE_ROW, &view, cx));
        view.update_in(cx, |view, window, cx| {
            view.act(CapsuleAction::MarkSensitive(false), window, cx)
        });
        assert_eq!(
            *host.actions.borrow(),
            [CapsuleAction::MarkSensitive(false)]
        );
    }

    #[gpui::test]
    fn clearing_site_data_asks_the_host_and_closes_site_controls(cx: &mut TestAppContext) {
        let (view, host, cx) = open(secure(), cx);
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn(CLEAR_SITE_DATA, &view, cx));
        view.update_in(cx, |view, window, cx| {
            view.act(CapsuleAction::ClearSiteData, window, cx);
            view.act(
                CapsuleAction::SitePermission(SitePermission::Camera, SiteValue::Allowed),
                window,
                cx,
            );
        });
        assert_eq!(view.read_with(cx, |view, _| view.capsule().popover()), None);
        assert_eq!(
            *host.actions.borrow(),
            [
                CapsuleAction::ClearSiteData,
                CapsuleAction::SitePermission(SitePermission::Camera, SiteValue::Allowed)
            ]
        );
        assert_eq!(SiteValue::Ask.toggled(), SiteValue::Allowed);
        assert_eq!(SiteValue::Allowed.toggled(), SiteValue::Blocked);
        assert_eq!(SiteValue::Blocked.toggled(), SiteValue::Ask);
    }

    fn hovered(view: &Entity<CapsuleView>, cx: &mut VisualTestContext) {
        view.update(cx, |view, cx| view.hover(true, cx));
        std::thread::sleep(PILL_MORPH * 2);
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }

    fn click_mark(id: &str, cx: &mut VisualTestContext) {
        let mark = crate::probe::find(id).unwrap_or_else(|| panic!("no probe mark {id:?}"));
        let (x, y) = mark.center();
        cx.simulate_click(gpui::point(px(x), px(y)), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn clicking_find_arrows_keeps_the_query_editable(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (view, host, cx) = open(secure(), cx);
        hovered(&view, cx);
        view.update_in(cx, |view, window, cx| view.start_find(window, cx));
        cx.run_until_parked();
        cx.simulate_input("fe");
        for (id, step, letter, query) in [
            ("woven-find-down", FindStep::Next, "e", "fee"),
            ("woven-find-up", FindStep::Previous, "d", "feed"),
        ] {
            click_mark(id, cx);
            assert_eq!(
                host.actions.borrow().last(),
                Some(&CapsuleAction::FindStep(step))
            );
            cx.simulate_input(letter);
            assert_eq!(
                host.actions.borrow().last(),
                Some(&CapsuleAction::Find(query.into()))
            );
        }
    }

    #[gpui::test]
    fn the_space_chip_requests_the_space_picker(cx: &mut TestAppContext) {
        crate::probe::enable();
        let (view, host, cx) = open(secure(), cx);
        hovered(&view, cx);
        click_mark("woven-capsule-space", cx);
        assert_eq!(*host.actions.borrow(), [CapsuleAction::Spaces]);
    }

    #[gpui::test]
    fn a_zoomed_page_shows_its_percent_at_the_address_which_opens_zoom_with_reset(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        assert_eq!(zoom_mark(&secure()), None, "the default zoom has no mark");
        let page = PageState {
            zoom: 125,
            ..secure()
        };
        assert_eq!(zoom_mark(&page).as_deref(), Some("125%"));
        let (view, host, cx) = open(page.clone(), cx);
        assert!(drawn("125%", &view, cx), "the whisper has the mark");
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Page);
        hovered(&view, cx);
        assert!(drawn("125%", &view, cx), "and so does the open pill");
        click_mark("woven-capsule-zoom-mark", cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.morph()),
            Morph::Zoom,
            "the mark opens the zoom HUD"
        );
        assert!(drawn("Reset", &view, cx));
        assert!(
            host.actions.borrow().is_empty(),
            "the mark's click doesn't open the address field"
        );
        view.update_in(cx, |view, window, cx| {
            view.act(CapsuleAction::Zoom(ZoomStep::Reset), window, cx);
            view.set_page("Nordic Bank".into(), secure(), SurfaceStyle::default(), cx);
        });
        assert_eq!(
            *host.actions.borrow(),
            [CapsuleAction::Zoom(ZoomStep::Reset)]
        );
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Page);
        assert!(!drawn("125%", &view, cx), "Reset clears the mark");
        view.update(cx, |view, cx| view.open_zoom(cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.morph()),
            Morph::Page,
            "a page at its default zoom has no HUD to open"
        );
    }

    #[gpui::test]
    fn an_embargoed_permission_shows_blocked_in_site_controls_where_allow_lifts_it(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        let blocked = PageState {
            camera: SiteValue::Blocked,
            notifications: SiteValue::Blocked,
            ..secure()
        };
        let (view, _, cx) = open(blocked.clone(), cx);
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn("Blocked", &view, cx));
        assert!(
            !drawn(EMBARGOED, &view, cx),
            "a block the user chose reads plainly"
        );
        let page = PageState {
            camera_embargoed: true,
            notifications_embargoed: true,
            ..blocked
        };
        let (view, host, cx) = open(page, cx);
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn(EMBARGOED, &view, cx));
        click_mark("woven-site-notifications", cx);
        click_mark("woven-site-camera", cx);
        assert_eq!(
            *host.actions.borrow(),
            [
                CapsuleAction::SitePermission(SitePermission::Notifications, SiteValue::Allowed),
                CapsuleAction::SitePermission(SitePermission::Camera, SiteValue::Allowed),
            ],
            "Allow lifts the embargo"
        );
    }

    #[test]
    fn marks_show_only_for_a_quiet_ask_or_a_blocked_pop_up() {
        assert!(marks(&secure()).is_empty());
        let asking = PageState {
            asking_quietly: true,
            ..secure()
        };
        assert_eq!(marks(&asking).len(), 1);
        assert_eq!(marks(&asking)[0].1, Icon::Bell);
        let blocked = PageState {
            blocked_popups: 2,
            ..secure()
        };
        assert_eq!(marks(&blocked)[0].1, Icon::ExternalLink);
        let both = PageState {
            asking_quietly: true,
            blocked_popups: 1,
            ..secure()
        };
        assert_eq!(marks(&both).len(), 2);
        assert!(!popups_row(&secure()));
        assert!(popups_row(&blocked));
        assert!(popups_row(&PageState {
            popups: SiteValue::Allowed,
            ..secure()
        }));
    }

    #[gpui::test]
    fn a_quiet_ask_is_a_mark_at_the_address_that_opens_site_controls_where_allow_answers_it(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        let page = PageState {
            asking_quietly: true,
            ..secure()
        };
        let (view, host, cx) = open(page, cx);
        assert!(
            drawn("Notification request", &view, cx),
            "the whisper has the mark"
        );
        assert!(!drawn("Pop-up blocked", &view, cx));
        assert_eq!(view.read_with(cx, |view, _| view.capsule().popover()), None);
        hovered(&view, cx);
        assert!(
            drawn("Notification request", &view, cx),
            "and so does the open pill"
        );
        click_mark("woven-capsule-mark-notifications", cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.capsule().popover()),
            Some(Popover::SiteControls),
            "the mark opens Site Controls"
        );
        assert!(
            host.actions.borrow().is_empty(),
            "the mark's click doesn't open the address field"
        );
        assert!(drawn("Notifications", &view, cx));
        click_mark("woven-site-notifications", cx);
        assert_eq!(
            *host.actions.borrow(),
            [CapsuleAction::SitePermission(
                SitePermission::Notifications,
                SiteValue::Allowed
            )],
            "the line's Allow answers the ask"
        );
    }

    #[gpui::test]
    fn a_blocked_pop_up_is_a_mark_whose_line_allows_pop_ups(cx: &mut TestAppContext) {
        crate::probe::enable();
        let page = PageState {
            blocked_popups: 1,
            ..secure()
        };
        let (view, host, cx) = open(page, cx);
        assert!(drawn("Pop-up blocked", &view, cx));
        assert!(!drawn("Notification request", &view, cx));
        hovered(&view, cx);
        click_mark("woven-capsule-mark-popups", cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.capsule().popover()),
            Some(Popover::SiteControls)
        );
        assert!(drawn("Pop-ups", &view, cx));
        click_mark("woven-site-popups", cx);
        assert_eq!(
            *host.actions.borrow(),
            [CapsuleAction::SitePermission(
                SitePermission::Popups,
                SiteValue::Allowed
            )]
        );
        view.update(cx, |view, cx| {
            view.set_page("Nordic Bank".into(), secure(), SurfaceStyle::default(), cx)
        });
        assert!(
            !drawn("Pop-up blocked", &view, cx),
            "the mark clears once nothing is blocked"
        );
    }

    #[gpui::test]
    fn blocking_uses_the_sites_live_state_and_disappears_on_unsupported_pages(
        cx: &mut TestAppContext,
    ) {
        crate::probe::enable();
        let page = PageState {
            blocking: Some((true, "12".into())),
            ..secure()
        };
        assert_eq!(site_extra_rows(&page), 1);
        let (view, host, cx) = open(page, cx);
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn("On · 12 blocked", &view, cx));
        click_mark("woven-site-blocker", cx);
        assert_eq!(*host.actions.borrow(), [CapsuleAction::BlockAds(false)]);
        view.update(cx, |view, cx| {
            view.set_page("New Page".into(), secure(), SurfaceStyle::default(), cx)
        });
        assert!(!drawn("Block ads on this site", &view, cx));
    }

    #[gpui::test]
    fn a_page_with_no_ask_and_nothing_blocked_has_no_mark_and_no_pop_up_line(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = open(secure(), cx);
        assert!(!drawn("Notification request", &view, cx));
        assert!(!drawn("Pop-up blocked", &view, cx));
        view.update_in(cx, |view, window, cx| {
            view.toggle(Popover::SiteControls, window, cx)
        });
        assert!(drawn("Notifications", &view, cx));
        assert!(!drawn("Pop-ups", &view, cx));
        assert_eq!(
            popover_height(Popover::SiteControls, site_extra_rows(&secure())),
            popover_height(Popover::SiteControls, 0)
        );
    }

    #[gpui::test]
    fn a_live_call_offers_mute_and_keeps_the_space(cx: &mut TestAppContext) {
        let page = PageState {
            call: Some(Call {
                microphone: true,
                camera: false,
                muted: false,
            }),
            ..secure()
        };
        let (view, _, cx) = open(page, cx);
        assert_eq!(view.read_with(cx, |view, _| view.morph()), Morph::Call);
        assert!(drawn("Mute", &view, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.space().to_string()),
            "Nordic Bank"
        );
    }

    #[gpui::test]
    fn the_hovered_pill_travels_tunes_and_switches_spaces_without_traffic_lights(
        cx: &mut TestAppContext,
    ) {
        let (view, host, cx) = open(secure(), cx);
        view.update(cx, |view, cx| {
            view.set_probe(
                TopBarProbe {
                    top_center_occupied: false,
                    header_height_px: 48.,
                },
                RestPreference::Smart,
                cx,
            );
            view.set_title("Pull requests".into(), cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.shape()),
            Shape::Whisper { top: 13. }
        );
        view.update(cx, |view, cx| view.hover(true, cx));
        assert_eq!(
            view.read_with(cx, |view, _| view.shape()),
            Shape::Pill { top: 6. }
        );
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let built = crate::button::BUILT.take();
        for needed in [
            "woven-capsule-back",
            "woven-capsule-forward",
            "Site Controls",
        ] {
            assert!(built.iter().any(|b| b == needed), "{needed} in {built:?}");
        }
        for light in ["Close Window", "Minimize", "Zoom Window", "Full Screen"] {
            assert!(!built.iter().any(|b| b == light), "{light} on the pill");
        }
        view.update(cx, |view, cx| {
            assert!(view.side_button(MouseButton::Navigate(NavigationDirection::Back), cx));
            assert!(view.side_button(MouseButton::Navigate(NavigationDirection::Forward), cx));
            assert!(!view.side_button(MouseButton::Left, cx));
        });
        assert_eq!(
            *host.actions.borrow(),
            [
                CapsuleAction::StepSpace(SpaceStep::Previous),
                CapsuleAction::StepSpace(SpaceStep::Next)
            ]
        );
    }

    #[gpui::test]
    fn notch_open_animation_ignores_stale_hover_exit(cx: &mut TestAppContext) {
        let (view, _, cx) = open(secure(), cx);
        view.update(cx, |view, cx| {
            view.set_probe(
                TopBarProbe {
                    top_center_occupied: true,
                    header_height_px: 0.,
                },
                RestPreference::Smart,
                cx,
            );
        });
        assert_eq!(view.read_with(cx, |view, _| view.shape()), Shape::Notch);
        view.update(cx, |view, cx| view.hover(true, cx));
        assert!(matches!(
            view.read_with(cx, |view, _| view.shape()),
            Shape::Pill { .. }
        ));
        view.update(cx, |view, cx| view.hover(false, cx));
        assert!(
            matches!(
                view.read_with(cx, |view, _| view.shape()),
                Shape::Pill { .. }
            ),
            "stale hover exit during open animation must not collapse the notch"
        );
    }
}
