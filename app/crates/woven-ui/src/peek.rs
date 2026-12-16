use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, BoxShadow, Context, FocusHandle, Focusable, FontWeight, KeyDownEvent, Render,
    SharedString, Window, div, prelude::*, px, rgba,
};

use crate::glass;
use crate::icon::{Icon, icon};
use crate::layout::Rect;
use crate::model::SurfaceStyle;
use crate::tokens::{Theme, space};
use crate::view::theme_of;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekKind {
    Link,
    OAuth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peek {
    pub kind: PeekKind,
    pub host: Arc<str>,
    pub url: Arc<str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekAction {
    Split,
    OpenTab,
    Close,
}

impl PeekAction {
    pub fn label(self) -> &'static str {
        match self {
            PeekAction::Split => "Open in Split",
            PeekAction::OpenTab => "Open Tab",
            PeekAction::Close => "Close Peek",
        }
    }
}

pub fn actions(kind: PeekKind) -> &'static [PeekAction] {
    match kind {
        PeekKind::Link => &[PeekAction::Split, PeekAction::OpenTab, PeekAction::Close],
        PeekKind::OAuth => &[PeekAction::Close],
    }
}

pub const LINK_WIDTH: f32 = 960.;
pub const LINK_HEIGHT: f32 = 660.;
pub const OAUTH_WIDTH: f32 = 440.;
pub const OAUTH_HEIGHT: f32 = 420.;
pub const LINK_CONTROL: f32 = 30.;
pub const OAUTH_CONTROL: f32 = 28.;
pub const CONTROL_GAP: f32 = 6.;
pub const LINK_ROW_GAP: f32 = 10.;
pub const OAUTH_ROW_GAP: f32 = 8.;
pub const ROW_INSET: f32 = 4.;
pub const LINK_LIFT: f32 = 0.48;
pub const MARGIN: f32 = 24.;

pub fn chip_icon(kind: PeekKind) -> Option<Icon> {
    match kind {
        PeekKind::Link => None,
        PeekKind::OAuth => Some(Icon::Lock),
    }
}

pub fn action_icon(action: PeekAction) -> Icon {
    match action {
        PeekAction::Split => Icon::Split,
        PeekAction::OpenTab => Icon::ExternalLink,
        PeekAction::Close => Icon::Close,
    }
}

pub fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = rest.find('/').map_or("", |at| &rest[at..]);
    let path = path.split(['?', '#']).next().unwrap_or("");
    match path {
        "/" => "",
        path => path,
    }
}

pub fn control_height(kind: PeekKind) -> f32 {
    match kind {
        PeekKind::Link => LINK_CONTROL,
        PeekKind::OAuth => OAUTH_CONTROL,
    }
}

pub fn floating_shadows(theme: &Theme) -> Vec<BoxShadow> {
    glass::rims(theme)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeekFrame {
    pub card: Rect,
    pub controls: Rect,
}

pub fn frame(kind: PeekKind, viewport_width: f32, viewport_height: f32) -> PeekFrame {
    let (width, height, gap, lift) = match kind {
        PeekKind::Link => (LINK_WIDTH, LINK_HEIGHT, LINK_ROW_GAP, LINK_LIFT),
        PeekKind::OAuth => (OAUTH_WIDTH, OAUTH_HEIGHT, OAUTH_ROW_GAP, 0.5),
    };
    let width = width.min((viewport_width - 2. * MARGIN).max(0.));
    let height = height.min((viewport_height - 2. * MARGIN).max(0.));
    let x = (viewport_width - width) / 2.;
    let y = (viewport_height / 2. - lift * height).max(0.);
    let row = control_height(kind);
    PeekFrame {
        controls: Rect {
            x,
            y,
            width,
            height: row,
        },
        card: Rect {
            x,
            y: y + row + gap,
            width,
            height: (height - row - gap).max(0.),
        },
    }
}

pub trait PeekHost {
    fn peek(&self, action: PeekAction, peek: &Peek, cx: &mut App);
}

pub struct PeekView {
    host: Rc<dyn PeekHost>,
    peek: Peek,
    surface: SurfaceStyle,
    page_height: f32,
    note: Option<SharedString>,
    focus_handle: FocusHandle,
}

impl PeekView {
    pub fn new(host: Rc<dyn PeekHost>, peek: Peek, cx: &mut Context<Self>) -> Self {
        Self {
            host,
            peek,
            surface: SurfaceStyle::default(),
            page_height: 0.,
            note: None,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn peek(&self) -> &Peek {
        &self.peek
    }

    pub fn set_peek(&mut self, peek: Peek, surface: SurfaceStyle, cx: &mut Context<Self>) {
        self.peek = peek;
        self.surface = surface;
        cx.notify();
    }

    pub fn set_note(&mut self, note: Option<SharedString>, cx: &mut Context<Self>) {
        if self.note != note {
            self.note = note;
            cx.notify();
        }
    }

    pub fn note(&self) -> Option<&SharedString> {
        self.note.as_ref()
    }

    pub fn set_page_height(&mut self, height: f32, cx: &mut Context<Self>) {
        self.page_height = height;
        cx.notify();
    }

    pub fn act(&mut self, action: PeekAction, cx: &mut Context<Self>) {
        if actions(self.peek.kind).contains(&action) {
            self.host.peek(action, &self.peek, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.act(PeekAction::Close, cx);
            cx.stop_propagation();
        }
    }

    fn floating(&self, theme: &'static Theme) -> gpui::Stateful<gpui::Div> {
        let side = control_height(self.peek.kind);
        div()
            .id("woven-peek-floating")
            .flex_none()
            .h(px(side))
            .flex()
            .items_center()
            .rounded(px(side / 2.))
            .bg(glass::tint(theme))
            .shadow(floating_shadows(theme))
            .whitespace_nowrap()
    }

    fn domain_chip(&self, theme: &'static Theme) -> impl IntoElement + use<> {
        let link = self.peek.kind == PeekKind::Link;
        let path = path_of(&self.peek.url);
        self.floating(theme)
            .flex_shrink(1.)
            .min_w_0()
            .px(px(if link { 12. } else { 11. }))
            .gap(px(if link { 7. } else { 6. }))
            .text_size(px(if link { 12. } else { 11.5 }))
            .text_color(rgba(theme.ink))
            .children(chip_icon(self.peek.kind).map(|shape| icon(shape, 12., theme.ink2)))
            .child(
                div()
                    .flex_none()
                    .when(link, |host| host.font_weight(FontWeight::SEMIBOLD))
                    .child(SharedString::from(self.peek.host.to_string())),
            )
            .when(link && !path.is_empty(), |chip| {
                chip.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(rgba(theme.ink3))
                        .child(SharedString::from(path.to_string())),
                )
            })
    }

    fn note_chip(&self, theme: &'static Theme, words: SharedString) -> impl IntoElement + use<> {
        self.floating(theme)
            .id("woven-peek-note")
            .flex_shrink(1.)
            .min_w_0()
            .px(px(12.))
            .text_size(px(11.5))
            .text_color(rgba(theme.ink2))
            .child(div().min_w_0().truncate().child(words))
    }

    fn controls(&self, theme: &'static Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let side = control_height(self.peek.kind);
        div()
            .flex_none()
            .flex()
            .gap(px(CONTROL_GAP))
            .children(actions(self.peek.kind).iter().map(|&action| {
                #[cfg(test)]
                crate::button::BUILT.with_borrow_mut(|built| built.push(action.label().into()));
                let pill = self
                    .floating(theme)
                    .id(("woven-peek", action as usize))
                    .hover(|pill| pill.bg(rgba(theme.lift)));
                let pill = match action {
                    PeekAction::Close => {
                        pill.w(px(side))
                            .justify_center()
                            .child(icon(Icon::Close, 11., theme.ink2))
                    }
                    _ => pill
                        .px(px(11.))
                        .gap(px(5.))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(theme.ink))
                        .child(icon(action_icon(action), 12., theme.ink2))
                        .child(action.label()),
                };
                pill.on_click(cx.listener(move |view, _, _, cx| view.act(action, cx)))
            }))
    }
}

impl Focusable for PeekView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PeekView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme_of(window, cx);
        let viewport = window.viewport_size();
        let height = match self.page_height > 0. {
            true => self.page_height,
            false => viewport.height.into(),
        };
        let shown = frame(self.peek.kind, viewport.width.into(), height);
        let row = shown.controls;
        div()
            .id("woven-peek")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .absolute()
                    .left(px(row.x + ROW_INSET))
                    .top(px(row.y))
                    .w(px((row.width - 2. * ROW_INSET).max(0.)))
                    .h(px(row.height))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::PILL_GAP))
                    .child(self.domain_chip(theme))
                    .child(div().flex_1().min_w_0())
                    .children(self.note.clone().map(|note| self.note_chip(theme, note)))
                    .child(self.controls(theme, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn peek(kind: PeekKind) -> Peek {
        Peek {
            kind,
            host: "accounts.example".into(),
            url: "https://accounts.example/sign-in".into(),
        }
    }

    #[test]
    fn a_link_peek_is_a_centred_960_by_660_group_with_its_controls_above_the_card() {
        let shown = frame(PeekKind::Link, 1440., 900.);
        let group = shown.card.bottom() - shown.controls.y;
        assert_eq!((shown.controls.width, group), (LINK_WIDTH, LINK_HEIGHT));
        assert_eq!(shown.card.y - shown.controls.bottom(), LINK_ROW_GAP);
        assert_eq!(shown.controls.height, LINK_CONTROL);
        assert_eq!(shown.card.x, 1440. - shown.card.right(), "evenly inset");
        assert_eq!(shown.controls.y, 450. - 0.48 * LINK_HEIGHT);
        let oauth = frame(PeekKind::OAuth, 1440., 900.);
        assert_eq!(
            (oauth.card.width, oauth.controls.height),
            (OAUTH_WIDTH, OAUTH_CONTROL)
        );
        let small = frame(PeekKind::Link, 800., 600.);
        assert!(small.card.x >= MARGIN && small.card.right() <= 800. - MARGIN + 0.01);
        assert!(small.controls.y >= 0. && small.card.bottom() <= 600.);
    }

    #[test]
    fn the_domain_chip_shows_the_muted_path_without_its_query() {
        assert_eq!(
            path_of("https://depot.dev/docs/runners?x=1#top"),
            "/docs/runners"
        );
        assert_eq!(path_of("https://depot.dev/"), "");
        assert_eq!(path_of("depot.dev"), "");
    }

    #[test]
    fn floating_controls_cast_no_shadow_onto_the_card() {
        for dark in [false, true] {
            let theme = Theme::of(dark);
            let shadows = floating_shadows(theme);
            assert!(!shadows.is_empty(), "the glass keeps its rim and hairline");
            for shadow in shadows.iter().filter(|shadow| !shadow.inset) {
                let reach = shadow.blur_radius + shadow.spread_radius + shadow.offset.y;
                assert!(reach < px(LINK_ROW_GAP), "{shadow:?} smudges the card");
            }
        }
    }

    #[test]
    fn a_link_peek_opens_in_split_or_a_tab_and_oauth_only_closes() {
        assert_eq!(
            actions(PeekKind::Link),
            [PeekAction::Split, PeekAction::OpenTab, PeekAction::Close]
        );
        assert_eq!(actions(PeekKind::OAuth), [PeekAction::Close]);
        assert_eq!(chip_icon(PeekKind::OAuth), Some(Icon::Lock));
        assert_eq!(
            chip_icon(PeekKind::Link),
            None,
            "a link chip shows no globe"
        );
        assert_eq!(action_icon(PeekAction::OpenTab), Icon::ExternalLink);
    }

    #[derive(Default)]
    struct Recorder {
        actions: RefCell<Vec<(PeekAction, PeekKind)>>,
    }

    impl PeekHost for Recorder {
        fn peek(&self, action: PeekAction, peek: &Peek, _: &mut App) {
            self.actions.borrow_mut().push((action, peek.kind));
        }
    }

    #[gpui::test]
    fn escape_closes_and_an_oauth_peek_refuses_to_split(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let peek_host: Rc<dyn PeekHost> = host.clone();
        let (view, cx): (_, &mut VisualTestContext) =
            cx.add_window_view(|_, cx| PeekView::new(peek_host, peek(PeekKind::OAuth), cx));
        cx.update(|window, cx| view.read(cx).focus_handle.clone().focus(window, cx));
        cx.run_until_parked();
        view.update(cx, |view, cx| view.act(PeekAction::Split, cx));
        cx.simulate_keystrokes("escape");
        assert_eq!(
            *host.actions.borrow(),
            [(PeekAction::Close, PeekKind::OAuth)]
        );
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(crate::button::BUILT.take(), ["Close Peek"]);
    }

    #[gpui::test]
    fn a_link_peek_floats_open_in_split_open_tab_and_close(cx: &mut TestAppContext) {
        let host = Rc::new(Recorder::default());
        let peek_host: Rc<dyn PeekHost> = host.clone();
        let (view, cx): (_, &mut VisualTestContext) =
            cx.add_window_view(|_, cx| PeekView::new(peek_host, peek(PeekKind::Link), cx));
        crate::button::BUILT.take();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(
            crate::button::BUILT.take(),
            ["Open in Split", "Open Tab", "Close Peek"]
        );
        view.update(cx, |view, cx| view.act(PeekAction::Split, cx));
        assert_eq!(
            *host.actions.borrow(),
            [(PeekAction::Split, PeekKind::Link)]
        );
    }

    #[gpui::test]
    fn a_peek_holds_its_note_until_told_otherwise(cx: &mut TestAppContext) {
        let host: Rc<dyn PeekHost> = Rc::new(Recorder::default());
        let view = cx.new(|cx| PeekView::new(host, peek(PeekKind::Link), cx));
        view.update(cx, |view, cx| {
            view.set_note(Some("Needs Safari".into()), cx);
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.note().cloned()),
            Some("Needs Safari".into())
        );
        view.update(cx, |view, cx| view.set_note(None, cx));
        assert_eq!(view.read_with(cx, |view, _| view.note().cloned()), None);
    }
}
