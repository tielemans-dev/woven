use std::time::Instant;
use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, BoxShadow, Context, FocusHandle, FontWeight, Global, Hsla, Image,
    KeyBinding, MouseButton, PathBuilder, Pixels, Point, Rgba, SharedString, Size, Task,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, accesskit::Role, actions, canvas, div, fill, img, point, prelude::*, px, rgb,
    size, svg,
};

use crate::card_outline::outline;
use crate::dismissal::{self, By, Why};
use crate::elevation::Level;
use crate::motion::{LARGE, large, large_opacity};
use crate::palette::{self, Float, Palette, STATE_HOVERED, STATE_PRESSED};
use crate::shell::{Command, UserKeys, keystroke_keys, scaled::scaled};
use crate::tokens::dialog::DIM;
use crate::tokens::link_preview::{
    BUTTON_GAP, CONTROLS, CONTROLS_GAP, DIM_OPACITY, GLYPH, INSET_MAX, INSET_MIN, INSET_SHARE,
    RADIUS, RIM, SITE_END, SITE_GAP, SITE_X,
};
use crate::tokens::shell::{FAVICON_DRAWN, NAV, SECONDARY};
use crate::tokens::text::BODY;
use crate::tooltip::{Anchor, Tip};

actions!(link_preview, [Close, Keep, Back, Forward, Reload]);

const OVER_CARD: f32 = CONTROLS + CONTROLS_GAP;

pub const VIDEO_NOTE: &str = "This site's video needs Safari's engine. Open as Tab to play it.";

const FROM_SCALE: f32 = 0.5;
const SHOWN_WAIT: Duration = Duration::from_millis(150);

pub trait Host {
    fn place(&self, tab: u64, page: Bounds<Pixels>, radius: f32);
    fn show(&self, window: u64);
    fn drew(&self, page: Bounds<Pixels>, radius: f32, opacity: f32);
    fn page_under(&self) -> bool;
    fn open_waits(&self) -> bool;
    fn shown_at_once(&self) -> bool {
        false
    }
    fn when_drawn(&self, _tab: u64) -> bool {
        false
    }
    fn release(&self);
    fn hide(&self);
    fn close(&self, tab: u64);
    fn keep(&self, window: u64, tab: u64, archived: Option<u64>);
    fn step(&self, tab: u64, step: Step);
    fn kept(&self, _window: u64, _archived: Option<u64>, _cx: &mut App) {}
    fn page_color(&self, _window: u64, _cx: &App) -> Option<Rgba> {
        None
    }
    fn closed(&self, window: u64, closed: Closed, undone: bool, cx: &mut App);
    fn tooltip(&self, tip: Option<(Tip, Anchor)>, cx: &mut App);
    fn plays_in_tab(&self) -> bool {
        false
    }
    fn note(&self, _window: u64, _note: Option<SharedString>, _cx: &mut App) {}
    fn external_controls(&self, _window: u64) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    pub over: u64,
    pub url: SharedString,
    pub link: Point<Pixels>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyAction {
    Close,
    Keep,
    CopyUrl,
    Step(Step),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Back,
    Forward,
    Reload,
}

impl Step {
    fn action(self) -> Box<dyn gpui::Action> {
        match self {
            Step::Back => Box::new(Back),
            Step::Forward => Box::new(Forward),
            Step::Reload => Box::new(Reload),
        }
    }
}

const STEPS: [(Command, Step); 3] = [
    (Command::Back, Step::Back),
    (Command::Forward, Step::Forward),
    (Command::Reload, Step::Reload),
];

pub fn key_action(keystroke: &str, reserved: bool) -> Option<KeyAction> {
    match (keystroke, reserved) {
        ("cmd-w", true) | ("escape", false) => Some(KeyAction::Close),
        ("cmd-enter", false) => Some(KeyAction::Keep),
        ("shift-cmd-c", false) => Some(KeyAction::CopyUrl),
        _ => None,
    }
}

pub fn page_key_action(keys: &UserKeys, keystroke: &str, reserved: bool) -> Option<KeyAction> {
    key_action(keystroke, reserved).or_else(|| {
        let command = keys.command_for(keystroke, reserved)?;
        match command {
            Command::CloseTab => Some(KeyAction::Close),
            Command::CopyUrl => Some(KeyAction::CopyUrl),
            _ => {
                let (_, step) = STEPS.iter().find(|(each, _)| *each == command)?;
                Some(KeyAction::Step(*step))
            }
        }
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Route {
    Peek(KeyAction),
    Run(Command),
    Nothing,
}

pub fn runs_from_peek(command: Command) -> bool {
    matches!(
        command,
        Command::NewTab
            | Command::SearchTabs
            | Command::EditUrl
            | Command::NewWindow
            | Command::NewPrivateWindow
            | Command::NewLittleWindow
            | Command::NewBlankWindow
            | Command::CloseWindow
            | Command::ReopenClosedTab
            | Command::NextTab
            | Command::PreviousTab
            | Command::RecentTab
            | Command::RecentTabBack
            | Command::SelectTab(_)
            | Command::SelectLastTab
            | Command::NextSpace
            | Command::PreviousSpace
            | Command::SelectSpace(_)
            | Command::ToggleSidebar
            | Command::Settings
            | Command::ViewLibrary
            | Command::ViewDownloads
            | Command::ViewHistory
            | Command::Quit
    )
}

pub fn route(keys: &UserKeys, keystroke: &str, reserved: bool) -> Option<Route> {
    if let Some(action) = page_key_action(keys, keystroke, reserved) {
        return Some(Route::Peek(action));
    }
    let command = keys.command_for(keystroke, reserved)?;
    Some(match runs_from_peek(command) {
        true => Route::Run(command),
        false => Route::Nothing,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Taken,
    Page,
    Run(Command),
}

pub fn is_meeting(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    let on = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    let under = |paths: &[&str]| paths.iter().any(|each| path.starts_with(each));
    let room = path.len() > 1;
    match host.as_str() {
        "meet.google.com" | "whereby.com" | "meet.jit.si" => room,
        "teams.microsoft.com" => under(&["/l/meetup-join/", "/meet/"]),
        "teams.live.com" => under(&["/meet/"]),
        _ if on("zoom.us") => under(&["/j/", "/my/", "/w/", "/s/", "/wc/"]),
        _ if on("webex.com") => under(&["/meet/", "/join/"]) || path.contains("j.php"),
        _ => false,
    }
}

pub fn site_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = match host.find(']') {
        Some(end) if host.starts_with('[') => &host[..=end],
        _ => host.split(':').next().unwrap_or(host),
    };
    host.strip_prefix("www.").unwrap_or(host)
}

fn card(page: Bounds<Pixels>) -> Bounds<Pixels> {
    let side = f32::from(page.size.width.min(page.size.height));
    let inset = (side * INSET_SHARE).clamp(INSET_MIN, INSET_MAX);
    let top = inset + OVER_CARD;
    Bounds::new(
        page.origin + point(px(inset), px(top)),
        size(
            (page.size.width - px(2. * inset)).max(px(0.)),
            (page.size.height - px(top + inset)).max(px(0.)),
        ),
    )
}

fn page_in(card: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        card.origin + point(px(RIM), px(RIM)),
        size(
            card.size.width - px(2. * RIM),
            card.size.height - px(2. * RIM),
        ),
    )
}

fn out_of_sight(rest: Bounds<Pixels>) -> Bounds<Pixels> {
    let by = f32::from(rest.right()).ceil() + 1000.;
    Bounds::new(point(rest.left() - px(by), rest.top()), rest.size)
}

pub fn resting(page: Bounds<Pixels>) -> Bounds<Pixels> {
    page_in(card(page))
}

fn card_around(page: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        page.origin - point(px(RIM), px(RIM)),
        size(
            page.size.width + px(2. * RIM),
            page.size.height + px(2. * RIM),
        ),
    )
}

fn controls_over(card: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        card.origin - point(px(0.), px(OVER_CARD)),
        size(card.size.width, px(CONTROLS)),
    )
}

fn buttons_in(row: Bounds<Pixels>) -> [Bounds<Pixels>; 2] {
    let at = |from_right: f32| {
        let origin = point(row.right() - px(from_right), row.origin.y);
        Bounds::new(origin, size(px(CONTROLS), px(CONTROLS)))
    };
    [at(2. * CONTROLS + BUTTON_GAP), at(CONTROLS)]
}

fn scaled_about(frame: Bounds<Pixels>, scale: f32, about: Point<Pixels>) -> Bounds<Pixels> {
    let at = |edge: Pixels, about: Pixels| about + (edge - about) * scale;
    Bounds::new(
        point(at(frame.origin.x, about.x), at(frame.origin.y, about.y)),
        size(frame.size.width * scale, frame.size.height * scale),
    )
}

fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    let mix = |a: Pixels, b: Pixels| a + (b - a) * t;
    Bounds::new(
        point(
            mix(from.origin.x, to.origin.x),
            mix(from.origin.y, to.origin.y),
        ),
        size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Pose {
    scale: f32,
    kept: f32,
    page: f32,
    card: f32,
    dim: f32,
}

impl Pose {
    fn arriving(seconds: f32) -> Self {
        let t = (seconds / LARGE).min(1.);
        let opacity = large_opacity(seconds);
        Pose {
            scale: FROM_SCALE + (1. - FROM_SCALE) * large(seconds),
            kept: 0.,
            page: opacity,
            card: opacity,
            dim: t,
        }
    }

    fn closing(self, seconds: f32) -> Self {
        let t = (seconds / LARGE).min(1.);
        let shrink = large(seconds);
        Pose {
            scale: self.scale + (FROM_SCALE - self.scale) * shrink,
            page: self.page * (1. - t),
            card: self.card * (1. - t),
            dim: self.dim * (1. - t),
            ..self
        }
    }

    fn keeping(self, seconds: f32) -> Self {
        let t = large(seconds);
        Pose {
            scale: self.scale + (1. - self.scale) * t,
            kept: self.kept + (1. - self.kept) * t,
            page: self.page + (1. - self.page) * t,
            card: self.card * (1. - t),
            dim: self.dim * (1. - t),
        }
    }
}

fn frames(
    pose: Pose,
    page: Bounds<Pixels>,
    link: Point<Pixels>,
) -> (Bounds<Pixels>, Point<Pixels>, Bounds<Pixels>) {
    let rest = card(page);
    let about = point(
        link.x.clamp(rest.left(), rest.right()),
        link.y.clamp(rest.top(), rest.bottom()),
    );
    let card = between(rest, card_around(page), pose.kept);
    let shown = between(page_in(rest), page, pose.kept);
    (card, about, scaled_about(shown, pose.scale, about))
}

fn corners(size: Size<Pixels>, radius: f32) -> [(f32, f32, f32); 4] {
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    let radius = radius.min(width / 2.).min(height / 2.);
    [
        (0., 0., radius),
        (width, 0., radius),
        (width, height, radius),
        (0., height, radius),
    ]
}

fn paint_dim(
    bounds: Bounds<Pixels>,
    (hole, radius): (Bounds<Pixels>, f32),
    color: Hsla,
    window: &mut Window,
) {
    let mut dim = PathBuilder::fill();
    outline(&mut dim, bounds.origin, &corners(bounds.size, 0.), 0.);
    if hole.size.width >= px(1.) && hole.size.height >= px(1.) {
        outline(&mut dim, hole.origin, &corners(hole.size, radius), 0.);
    }
    if let Ok(path) = dim.build() {
        window.paint_path(path, color);
    }
}

fn paint_frame(
    (card, radius): (Bounds<Pixels>, f32),
    (hole, place, page_radius): (Bounds<Pixels>, Bounds<Pixels>, f32),
    (color, coming, unpainted, rim): (Hsla, Hsla, Hsla, Hsla),
    window: &mut Window,
) {
    let mut frame = PathBuilder::fill();
    outline(&mut frame, card.origin, &corners(card.size, radius), 0.);
    let open = hole.size.width >= px(1.) && hole.size.height >= px(1.);
    if open {
        let corners = corners(hole.size, page_radius);
        outline(&mut frame, hole.origin, &corners, 0.);
        window.paint_quad(fill(hole, coming).corner_radii(px(corners[0].2)));
    }
    if let Ok(path) = frame.build() {
        window.paint_path(path, color);
    }
    if !open {
        let corners = corners(place.size, page_radius);
        window.paint_quad(fill(place, unpainted).corner_radii(px(corners[0].2)));
    }
    let mut edge = PathBuilder::stroke(px(1.));
    outline(&mut edge, card.origin, &corners(card.size, radius), 0.5);
    if let Ok(path) = edge.build() {
        window.paint_path(path, rim);
    }
}

fn plate(id: &'static str, palette: &Palette, shadow: Vec<BoxShadow>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(CONTROLS))
        .rounded_full()
        .bg(Float::LinkPreview.fill(palette.tone))
        .border(px(RIM))
        .border_color(Level::Popover.rim_in(palette))
        .shadow(shadow)
        .occlude()
}

fn button(
    (id, icon, how): (&'static str, &'static str, Leave),
    palette: &Palette,
    shadow: Vec<BoxShadow>,
) -> gpui::Stateful<gpui::Div> {
    let rest = palette.overlay;
    plate(id, palette, shadow)
        .w(px(CONTROLS))
        .flex()
        .items_center()
        .justify_center()
        .role(Role::Button)
        .aria_label(how.named().0)
        .hover(|style| style.bg(palette.state_over(rest, STATE_HOVERED)))
        .active(|style| style.bg(palette.state_over(rest, STATE_PRESSED)))
        .child(
            svg()
                .path(icon)
                .size(px(GLYPH))
                .text_color(palette.on_overlay_glyph(NAV)),
        )
}

fn note_plate(
    words: SharedString,
    palette: &Palette,
    shadow: Vec<BoxShadow>,
) -> gpui::Stateful<gpui::Div> {
    plate("link-preview-note", palette, shadow)
        .flex_shrink(1.)
        .min_w_0()
        .flex()
        .items_center()
        .px(px(SITE_X - RIM))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(BODY))
                .text_color(palette.on_overlay(SECONDARY))
                .child(words),
        )
}

fn site_plate(
    (site, favicon): (SharedString, Option<Arc<Image>>),
    palette: &Palette,
    shadow: Vec<BoxShadow>,
) -> gpui::Stateful<gpui::Div> {
    let icon: AnyElement = match favicon {
        Some(favicon) => img(favicon).size(px(FAVICON_DRAWN)).into_any_element(),
        None => svg()
            .path("icons/globe.svg")
            .size(px(FAVICON_DRAWN))
            .text_color(palette.on_overlay_glyph(NAV))
            .into_any_element(),
    };
    plate("link-preview-site", palette, shadow)
        .flex_shrink(1.)
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(SITE_GAP))
        .pl(px(SITE_X - RIM))
        .pr(px(SITE_END - RIM))
        .child(div().flex_none().child(icon))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.on_overlay(SECONDARY))
                .child(site),
        )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Leave {
    Close,
    Keep,
}

impl Leave {
    fn named(self) -> (&'static str, &'static str) {
        match self {
            Leave::Keep => ("Open as Tab", "cmd-enter"),
            Leave::Close => ("Close", "escape"),
        }
    }
}

struct Preview {
    window: u64,
    page: Bounds<Pixels>,
    radius: f32,
    tab: u64,
    over: u64,
    url: SharedString,
    favicon: Option<Arc<Image>>,
    note: Option<SharedString>,
    undone: bool,
    archived: Option<u64>,
    link: Point<Pixels>,
    asked: Instant,
    shown: Option<Instant>,
    settled: bool,
    placed: Bounds<Pixels>,
    cut: bool,
    there: bool,
    _wait: Option<Task<()>>,
    releasing: bool,
    covered: bool,
    covering: Option<Instant>,
    _covering: Option<Task<()>>,
    held: bool,
    logged: Option<([i32; 4], f32)>,
    hole: (Bounds<Pixels>, f32),
    leaving: Option<(Instant, Leave, Pose)>,
    _leave: Option<Task<()>>,
}

impl Preview {
    fn pose(&self) -> Pose {
        match self.leaving {
            Some((_, Leave::Close, from)) if self.held => from.closing(0.),
            Some((at, Leave::Close, from)) => from.closing(at.elapsed().as_secs_f32()),
            Some((at, Leave::Keep, from)) => from.keeping(at.elapsed().as_secs_f32()),
            None => Pose::arriving(self.shown.map_or(0., |shown| shown.elapsed().as_secs_f32())),
        }
    }

    fn drawn(&self, cx: &App) -> Pose {
        let pose = self.pose();
        let kept = match self.leaving {
            Some((_, Leave::Keep, _)) => 1. - crate::motion::offset(1. - pose.kept, cx),
            _ => pose.kept,
        };
        Pose {
            scale: crate::motion::scale(pose.scale, cx),
            kept,
            ..pose
        }
    }

    fn lay_out(&mut self, host: &dyn Host, at: Bounds<Pixels>) {
        if self.placed != at {
            self.placed = at;
            self.there = host.shown_at_once();
            self._wait = None;
            host.place(self.tab, at, RADIUS);
        }
    }

    fn wait(&mut self, cx: &mut Context<LinkPreview>) {
        if self.there || self._wait.is_some() {
            return;
        }
        let (tab, at) = (self.tab, self.placed);
        self._wait = Some(cx.spawn(async move |preview, cx| {
            cx.background_executor().timer(SHOWN_WAIT).await;
            preview
                .update(cx, |preview, cx| {
                    let waited = preview.preview.as_mut();
                    let Some(shown) = waited.filter(|shown| (shown.tab, shown.placed) == (tab, at))
                    else {
                        return;
                    };
                    log!("browser: link preview page not shown in 150 ms");
                    shown.there = true;
                    cx.notify();
                })
                .ok();
        }));
    }

    fn wait_for_cover(&mut self, host: &dyn Host, cx: &mut Context<LinkPreview>) -> bool {
        if !host.when_drawn(self.tab) {
            return false;
        }
        let tab = self.tab;
        self.covering = Some(Instant::now());
        self._covering = Some(cx.spawn(async move |preview, cx| {
            cx.background_executor().timer(SHOWN_WAIT).await;
            preview
                .update(cx, |preview, cx| {
                    let waited = preview.preview.as_mut();
                    let Some(shown) =
                        waited.filter(|shown| shown.tab == tab && shown.covering.is_some())
                    else {
                        return;
                    };
                    log!("browser: link preview cover not shown in 150 ms");
                    shown.covering = None;
                    cx.notify();
                })
                .ok();
        }));
        true
    }

    fn moving(&self) -> bool {
        self.leaving.is_some()
            || self
                .shown
                .is_none_or(|shown| shown.elapsed().as_secs_f32() < LARGE)
    }

    fn page_radius(&self, kept: f32) -> f32 {
        RADIUS + (self.radius - RADIUS) * kept
    }
}

pub struct LinkPreview {
    host: Rc<dyn Host>,
    focus: FocusHandle,
    preview: Option<Preview>,
    tipped: Option<Leave>,
}

pub struct LinkPreviewWindow(WindowHandle<LinkPreview>);

impl Global for LinkPreviewWindow {}

impl LinkPreviewWindow {
    pub fn holds(&self, window: u64, tab: u64, cx: &App) -> bool {
        let shown = self
            .0
            .read(cx)
            .ok()
            .and_then(|preview| preview.preview.as_ref());
        shown.is_some_and(|shown| {
            shown.tab == tab || (window != 0 && shown.window == window && shown.leaving.is_none())
        })
    }
}

pub fn open(host: Rc<dyn Host>, cx: &mut App) -> Option<WindowHandle<LinkPreview>> {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
    open_at(host, bounds, false, cx)
}

pub fn open_at(
    host: Rc<dyn Host>,
    bounds: Bounds<Pixels>,
    show: bool,
    cx: &mut App,
) -> Option<WindowHandle<LinkPreview>> {
    let user = cx.try_global::<UserKeys>().cloned().unwrap_or_default();
    let key = |key, action| crate::shell::view_binding(key, action, "LinkPreview", cx);
    let mut keys = vec![
        key("cmd-w", Box::new(Close)),
        key("cmd-enter", Box::new(Keep)),
    ];
    for (command, step) in STEPS {
        for keystroke in user.keys(command) {
            keys.push(key(keystroke, step.action()));
        }
    }
    cx.bind_keys(keys);
    cx.bind_keys([KeyBinding::new("escape", Close, Some("LinkPreview"))]);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        show,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let window = cx.open_window(options, |_, cx| {
        cx.new(|cx| LinkPreview {
            host,
            focus: cx.focus_handle(),
            preview: None,
            tipped: None,
        })
    });
    match window {
        Ok(window) => {
            cx.set_global(LinkPreviewWindow(window));
            Some(window)
        }
        Err(error) => {
            log!("couldn't open the link preview's window: {error}");
            None
        }
    }
}

fn update<R>(
    cx: &mut App,
    change: impl FnOnce(&mut LinkPreview, &mut Window, &mut Context<LinkPreview>) -> R,
) -> Option<R> {
    let window = cx
        .try_global::<LinkPreviewWindow>()
        .map(|preview| preview.0)?;
    window.update(cx, change).ok()
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    window: u64,
    tab: u64,
    over: u64,
    url: SharedString,
    (page, radius): (Bounds<Pixels>, f32),
    link: Point<Pixels>,
    archived: Option<u64>,
    cx: &mut App,
) {
    crate::lazy_window::ready::<LinkPreview>(cx);
    update(cx, |preview, gpui_window, cx| {
        preview.finish(cx);
        let logged = crate::agents::sign_in::logged;
        log!(
            "browser: link preview {tab} {}",
            logged(over, logged(tab, &url))
        );
        let mut shown = Preview {
            window,
            page,
            radius,
            tab,
            over,
            url,
            favicon: None,
            note: None,
            undone: false,
            archived,
            link,
            asked: Instant::now(),
            shown: None,
            settled: false,
            placed: page_in(card(page)),
            cut: false,
            there: false,
            _wait: None,
            releasing: false,
            covered: false,
            covering: None,
            _covering: None,
            held: false,
            logged: None,
            hole: (Bounds::default(), 0.),
            leaving: None,
            _leave: None,
        };
        if preview.host.page_under() {
            shown.placed = out_of_sight(shown.placed);
        }
        preview.host.place(tab, shown.placed, RADIUS);
        preview.host.show(window);
        preview.preview = Some(shown);
        gpui_window.focus(&preview.focus, cx);
        cx.notify();
    });
}

pub fn page_moved(window: u64, (page, radius): (Bounds<Pixels>, f32), cx: &mut App) {
    update(cx, |preview, _, cx| {
        let host = preview.host.clone();
        let Some(shown) = preview.preview.as_mut() else {
            return;
        };
        let moved = (shown.page, shown.radius) != (page, radius);
        if shown.window != window || shown.leaving.is_some() || !moved {
            return;
        }
        shown.page = page;
        shown.radius = radius;
        if !host.page_under() {
            host.place(shown.tab, page_in(card(page)), RADIUS);
        }
        cx.notify();
    });
}

pub fn page_shown(tab: u64, page: Bounds<Pixels>, cx: &mut App) {
    update(cx, |preview, _, cx| {
        let shown = preview.preview.as_mut();
        if let Some(shown) = shown.filter(|shown| (shown.tab, shown.placed) == (tab, page)) {
            shown.there = true;
            shown._wait = None;
            cx.notify();
        }
    });
}

pub fn cover_shown(tab: u64, cx: &mut App) {
    update(cx, |preview, _, cx| {
        let shown = preview.preview.as_mut();
        let Some(shown) = shown.filter(|shown| shown.tab == tab) else {
            return;
        };
        if let Some(since) = shown.covering.take() {
            let ms = since.elapsed().as_secs_f64() * 1000.;
            log!("browser: link preview cover shown in {ms:.1} ms");
            shown._covering = None;
            cx.notify();
        }
    });
}

pub fn set_url(tab: u64, url: SharedString, cx: &mut App) {
    update(cx, |preview, _, cx| {
        let host = preview.host.clone();
        if let Some(shown) = preview.preview.as_mut().filter(|shown| shown.tab == tab) {
            let here = |url: &str| url.split('#').next().unwrap_or_default().to_owned();
            let moved = here(&shown.url) != here(&url);
            shown.url = url;
            if moved && shown.note.take().is_some() {
                host.note(shown.window, None, cx);
            }
            cx.notify();
        }
    });
}

pub fn media_unsupported(tab: u64, key_system: &str, cx: &mut App) {
    update(cx, |preview, _, cx| {
        let host = preview.host.clone();
        let Some(shown) = preview.preview.as_mut().filter(|shown| shown.tab == tab) else {
            return;
        };
        let words = (!key_system.is_empty() && host.plays_in_tab()).then(|| VIDEO_NOTE.into());
        if shown.note != words {
            shown.note.clone_from(&words);
            host.note(shown.window, words, cx);
            cx.notify();
        }
    });
}

pub fn set_favicon(tab: u64, favicon: Option<Arc<Image>>, cx: &mut App) {
    update(cx, |preview, _, cx| {
        if let Some(shown) = preview.preview.as_mut().filter(|shown| shown.tab == tab) {
            shown.favicon = favicon;
            cx.notify();
        }
    });
}

pub fn tab(cx: &mut App) -> Option<u64> {
    update(cx, |preview, _, _| {
        preview.preview.as_ref().map(|shown| shown.tab)
    })
    .flatten()
}

pub fn key(window: u64, tab: u64, keystroke: &str, reserved: bool, cx: &mut App) -> Option<Key> {
    let holds = cx
        .try_global::<LinkPreviewWindow>()
        .is_some_and(|it| it.holds(window, tab, cx));
    if !holds {
        return None;
    }
    let route = match cx.try_global::<UserKeys>() {
        Some(keys) => route(keys, keystroke, reserved),
        None => route(&UserKeys::default(), keystroke, reserved),
    };
    let action = match route {
        None => return Some(Key::Page),
        Some(Route::Nothing) => return Some(Key::Taken),
        Some(Route::Run(command)) => return Some(Key::Run(command)),
        Some(Route::Peek(action)) => action,
    };
    let taken = update(cx, |preview, _, cx| match action {
        KeyAction::Close => {
            let why = match keystroke {
                "escape" => Why::Escape,
                _ => Why::CloseCommand,
            };
            preview.close(dismissal::Close::new(why, By::Keyboard), cx)
        }
        KeyAction::Keep => preview.keep(keystroke, cx),
        KeyAction::Step(step) => preview.step(step),
        KeyAction::CopyUrl => {
            let (url, tabs) = (preview.preview.as_ref())
                .map(|shown| (shown.url.clone(), vec![shown.tab, shown.over]))
                .unwrap_or_default();
            crate::shell::copy_url_of_preview(&url, &tabs, cx);
            true
        }
    });
    Some(match taken {
        Some(true) => Key::Taken,
        _ if reserved => Key::Taken,
        _ => Key::Page,
    })
}

pub fn close_over(window: u64, over: u64, cx: &mut App) -> bool {
    update(cx, |preview, _, cx| {
        let shown = preview.preview.as_mut();
        let Some(shown) = shown.filter(|shown| shown.window == window && shown.over == over) else {
            return false;
        };
        shown.undone = true;
        preview.close(dismissal::Close::new(Why::CloseCommand, By::Code), cx)
    })
    .unwrap_or(false)
}

pub fn keep_over(window: u64, over: u64, cx: &mut App) -> bool {
    update(cx, |preview, _, cx| {
        let shown = preview.preview.as_ref();
        if !shown.is_some_and(|shown| shown.window == window && shown.over == over) {
            return false;
        }
        preview.keep("button", cx)
    })
    .unwrap_or(false)
}

pub fn dismissed(cx: &mut App) {
    update(cx, |preview, _, cx| {
        preview.close(dismissal::Close::new(Why::WindowLeft, By::Pointer), cx)
    });
}

pub fn tab_closed(tab: u64, cx: &mut App) {
    update(cx, |preview, _, cx| {
        if preview
            .preview
            .as_ref()
            .is_some_and(|shown| shown.tab == tab)
        {
            preview.preview = None;
            preview.end_tip(cx);
            preview.host.hide();
            cx.notify();
        }
    });
}

fn words(close: dismissal::Close) -> &'static str {
    match (close.why, close.by) {
        (Why::Escape, _) => "escape",
        (Why::CloseCommand, By::Keyboard) => "cmd-w",
        (Why::CloseCommand, By::Pointer) => "button",
        (Why::CloseCommand, _) => "redo",
        (Why::PressOutside, _) => "click outside",
        (Why::WindowLeft, _) => "dismissed",
        (Why::Toggled | Why::Chosen | Why::FocusLeft | Why::PointerLeft, _) => "left",
    }
}

impl LinkPreview {
    fn close(&mut self, close: dismissal::Close, cx: &mut Context<Self>) -> bool {
        let left = close.why == Why::WindowLeft;
        let seconds = match left && self.host.page_under() {
            true => 0.,
            false => LARGE,
        };
        self.leave(Leave::Close, words(close), left, seconds, cx)
    }

    fn keep(&mut self, why: &str, cx: &mut Context<Self>) -> bool {
        self.leave(Leave::Keep, why, false, LARGE, cx)
    }

    fn step(&mut self, step: Step) -> bool {
        let Some(shown) = (self.preview.as_ref()).filter(|shown| shown.leaving.is_none()) else {
            return false;
        };
        log!("browser: link preview {step:?} {}", shown.tab);
        self.host.step(shown.tab, step);
        true
    }

    fn leave(
        &mut self,
        how: Leave,
        why: &str,
        left: bool,
        seconds: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        self.end_tip(cx);
        let Some(shown) = self
            .preview
            .as_mut()
            .filter(|shown| shown.leaving.is_none())
        else {
            return false;
        };
        shown.leaving = Some((Instant::now(), how, shown.pose()));
        let what = if how == Leave::Keep {
            "keeping"
        } else {
            "closing"
        };
        log!("browser: link preview {what} ({why})");
        let laid = self.host.page_under() && shown.placed == page_in(card(shown.page));
        shown.releasing = how == Leave::Close && laid && !left;
        shown.held = shown.releasing;
        if !shown.releasing {
            self.host.release();
        }
        if !shown.held {
            shown._leave = Some(finish_after(shown.tab, seconds, cx));
        }
        cx.notify();
        true
    }

    fn finish(&mut self, cx: &mut App) {
        self.end_tip(cx);
        let Some(shown) = self.preview.take() else {
            return;
        };
        match shown.leaving {
            Some((_, Leave::Keep, _)) => {
                self.host.keep(shown.window, shown.tab, shown.archived);
                log!("browser: link preview kept {}", shown.tab);
                self.host.hide();
                self.host.kept(shown.window, shown.archived, cx);
            }
            leaving => {
                self.host.hide();
                self.host.close(shown.tab);
                if leaving.is_some() && shown.archived.is_none() {
                    let Preview {
                        window,
                        over,
                        url,
                        link,
                        undone,
                        ..
                    } = shown;
                    self.host
                        .closed(window, Closed { over, url, link }, undone, cx);
                }
            }
        }
    }
}

fn finish_after(tab: u64, seconds: f32, cx: &mut Context<LinkPreview>) -> Task<()> {
    cx.spawn(async move |preview, cx| {
        cx.background_executor()
            .timer(Duration::from_secs_f32(seconds))
            .await;
        preview
            .update(cx, |preview, cx| {
                if preview
                    .preview
                    .as_ref()
                    .is_some_and(|shown| shown.tab == tab)
                {
                    preview.finish(cx);
                    cx.notify();
                }
            })
            .ok();
    })
}

impl LinkPreview {
    fn hover_button(&mut self, how: Leave, hovered: bool, window: Size<Pixels>, cx: &mut App) {
        let resting = self
            .preview
            .as_ref()
            .filter(|shown| shown.leaving.is_none());
        match resting.filter(|_| hovered) {
            Some(shown) => {
                let [keep, close] = buttons_in(controls_over(card(shown.page)));
                let frame = if how == Leave::Keep { keep } else { close };
                let (name, keystroke) = how.named();
                let keys = keystroke_keys(keystroke)
                    .into_iter()
                    .map(Into::into)
                    .collect();
                self.tipped = Some(how);
                self.host.tooltip(
                    Some((
                        Tip {
                            text: name.into(),
                            keys,
                            detail: SharedString::default(),
                        },
                        Anchor::under(frame, window),
                    )),
                    cx,
                );
            }
            None if self.tipped == Some(how) => self.end_tip(cx),
            None => {}
        }
    }

    fn end_tip(&mut self, cx: &mut App) {
        if self.tipped.take().is_some() {
            self.host.tooltip(None, cx);
        }
    }
}

impl Render for LinkPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .key_context("LinkPreview")
            .track_focus(&self.focus)
            .on_action(cx.listener(|preview, _: &Close, _, cx| {
                preview.close(dismissal::Close::new(Why::Escape, By::Keyboard), cx);
            }))
            .on_action(cx.listener(|preview, _: &Keep, _, cx| {
                preview.keep("cmd-enter", cx);
            }))
            .on_action(cx.listener(|preview, _: &Back, _, _| {
                preview.step(Step::Back);
            }))
            .on_action(cx.listener(|preview, _: &Forward, _, _| {
                preview.step(Step::Forward);
            }))
            .on_action(cx.listener(|preview, _: &Reload, _, _| {
                preview.step(Step::Reload);
            }))
            .on_mouse_move(|_, _, cx| crate::tooltip::moved(cx))
            .size_full()
            .font_family(".SystemUIFont");
        let Some(shown) = self.preview.as_mut() else {
            return root;
        };
        if shown.shown.is_none() && window.is_visible() {
            shown.shown = Some(Instant::now());
            let ms = shown.asked.elapsed().as_secs_f64() * 1000.;
            log!("browser: link preview first frame in {ms:.1} ms");
        }
        let pose = shown.drawn(cx);
        let moving = shown.moving();
        let settling = !moving && !shown.settled;
        shown.settled |= settling;
        let (card_frame, about, page) = frames(pose, shown.page, shown.link);
        let under = self.host.page_under();
        let page_radius = shown.page_radius(pose.kept);
        let mut leave_to = None;
        let place = page;
        let (page, plate) = match under {
            false => (page, false),
            true => {
                let rest = page_in(card(shown.page));
                let none = Bounds::new(about, Size::default());
                let how = shown.leaving.as_ref().map(|(_, how, _)| *how);
                match (how, shown.cut) {
                    (None, true) => {
                        shown.lay_out(&*self.host, rest);
                        (rest, false)
                    }
                    (None, false) if !moving => {
                        if !settling {
                            let waits = self.host.open_waits();
                            shown.cut = shown.placed == rest && (shown.there || !waits);
                            shown.lay_out(&*self.host, rest);
                            if waits {
                                shown.wait(cx);
                            }
                        }
                        if shown._wait.is_none() {
                            window.request_animation_frame();
                        }
                        (if shown.cut { rest } else { none }, false)
                    }
                    (Some(Leave::Close), true) => {
                        shown.cut = false;
                        window.request_animation_frame();
                        (shown.placed, true)
                    }
                    (Some(Leave::Keep), true) => (page.intersect(&rest), false),
                    (Some(Leave::Close), false) if shown.held && !shown.covered => {
                        shown.covered = true;
                        if !shown.wait_for_cover(&*self.host, cx) {
                            window.request_animation_frame();
                        }
                        (none, false)
                    }
                    (Some(Leave::Close), false) if shown.covering.is_some() => (none, false),
                    _ => {
                        if how.is_none() || shown.releasing {
                            leave_to = Some(out_of_sight(rest));
                        }
                        (none, false)
                    }
                }
            }
        };
        shown.hole = (page, page_radius * pose.scale);
        let hole = shown.hole;
        if moving || settling || under {
            self.host.drew(hole.0, hole.1, pose.page);
        }
        if let Some(at) = leave_to {
            shown.lay_out(&*self.host, at);
            if std::mem::take(&mut shown.releasing) {
                self.host.release();
            }
        }
        if shown.held && !shown.releasing {
            shown.wait(cx);
            if shown.there {
                shown.held = false;
                if let Some((at, ..)) = shown.leaving.as_mut() {
                    *at = Instant::now();
                }
                shown._leave = Some(finish_after(shown.tab, LARGE, cx));
            }
        }
        if moving && shown._wait.is_none() {
            window.request_animation_frame();
        }
        if settling {
            let [keep, _] = buttons_in(controls_over(card(shown.page)));
            let (x, y) = (f32::from(keep.center().x), f32::from(keep.center().y));
            log!("browser: link preview keep button at {x} {y}");
            let rest = page_in(card(shown.page));
            let (left, top) = (f32::from(rest.left()), f32::from(rest.top()));
            let (width, height) = (f32::from(rest.size.width), f32::from(rest.size.height));
            let (from_x, from_y) = (f32::from(about.x), f32::from(about.y));
            log!(
                "browser: link preview page at {left} {top} {width} {height} from {from_x} {from_y}"
            );
            log!("browser: link preview settled");
        }
        if shown.settled && shown.leaving.is_none() {
            let (frame, scale) = (page_in(card(shown.page)), window.scale_factor());
            let pixels = |at: Pixels| (f32::from(at) * scale).round() as i32;
            let drawn = [
                frame.left(),
                frame.top(),
                frame.size.width,
                frame.size.height,
            ]
            .map(pixels);
            if shown.logged != Some((drawn, scale)) {
                shown.logged = Some((drawn, scale));
                let [left, top, width, height] = drawn;
                log!(
                    "browser: link preview page frame {left} {top} {width} {height} at scale {scale}"
                );
            }
        }
        let palette = palette::current(cx);
        let card_radius = page_radius + RIM;
        let shadow = |level: Level| if under { Vec::new() } else { level.shadow() };
        let card = div()
            .id("link-preview-card")
            .absolute()
            .left(card_frame.left())
            .top(card_frame.top())
            .w(card_frame.size.width)
            .h(card_frame.size.height)
            .rounded(px(card_radius))
            .opacity(pose.card)
            .occlude();
        let card = match under {
            false => card
                .bg(Float::LinkPreview.fill(palette.tone))
                .border(px(RIM))
                .border_color(Level::Modal.rim_in(&palette))
                .shadow(shadow(Level::Modal)),
            true => {
                let unscaled = |frame| scaled_about(frame, 1. / pose.scale, about);
                let hole = (unscaled(page), unscaled(place), page_radius);
                let color = Hsla::from(palette.overlay);
                let unpainted = (self.host.page_color(shown.window, cx)).map_or(color, Hsla::from);
                let coming = match plate {
                    true => unpainted,
                    false => unpainted.opacity(1. - pose.page),
                };
                let colors = (color, coming, unpainted, Level::Modal.rim_in(&palette));
                let frame = canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        paint_frame((card_frame, card_radius), hole, colors, window)
                    },
                );
                card.child(frame.absolute().size_full())
            }
        };
        let controls = (!self.host.external_controls(shown.window)).then(|| {
            let site = site_of(&shown.url).to_string();
            let site = (!site.is_empty()).then(|| (site.into(), shown.favicon.clone()));
            let note = shown.note.clone();
            let lift = shadow(Level::Popover);
            let keep = button(
                ("link-preview-keep", "icons/maximize.svg", Leave::Keep),
                &palette,
                lift.clone(),
            );
            let close = button(
                ("link-preview-close", "icons/x.svg", Leave::Close),
                &palette,
                lift.clone(),
            );
            let row = controls_over(card_frame);
            div()
                .absolute()
                .left(row.left())
                .top(row.top())
                .w(row.size.width)
                .h(row.size.height)
                .flex()
                .items_center()
                .gap(px(BUTTON_GAP))
                .opacity(pose.card)
                .children(site.map(|site| site_plate(site, &palette, lift.clone())))
                .child(div().flex_1().min_w_0())
                .children(note.map(|note| note_plate(note, &palette, lift)))
                .child(
                    keep.on_hover(cx.listener(|preview, hovered, window, cx| {
                        preview.hover_button(Leave::Keep, *hovered, window.viewport_size(), cx);
                    }))
                    .on_click(cx.listener(|preview, _, _, cx| {
                        preview.keep("button", cx);
                    })),
                )
                .child(
                    close
                        .on_hover(cx.listener(|preview, hovered, window, cx| {
                            preview.hover_button(
                                Leave::Close,
                                *hovered,
                                window.viewport_size(),
                                cx,
                            );
                        }))
                        .on_click(cx.listener(|preview, _, _, cx| {
                            preview
                                .close(dismissal::Close::new(Why::CloseCommand, By::Pointer), cx);
                        })),
                )
        });
        let dim = div()
            .id("link-preview-dim")
            .absolute()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|preview, _, _, cx| {
                    preview.close(dismissal::Close::new(Why::PressOutside, By::Pointer), cx);
                }),
            );
        let dim_color = Hsla::from(rgb(DIM)).opacity(DIM_OPACITY * pose.dim);
        let dim = match under {
            false => dim.bg(dim_color),
            true => dim.child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| paint_dim(bounds, hole, dim_color, window),
                )
                .absolute()
                .size_full(),
            ),
        };
        let preview = div().absolute().size_full().child(card).children(controls);
        root.child(dim).child(scaled(preview, pose.scale, about))
    }
}

#[cfg(test)]
mod tests;
