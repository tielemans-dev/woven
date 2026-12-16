use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Entity, IntoElement, ParentElement, Pixels, Point, Render, Role, Styled,
    TestAppContext, VisualTestContext, Window, WindowHandle, WindowId, div, point, px, size,
};
use wp::foundation::a11y::node;
use wp::foundation::dismiss::{By, Close, LayerBounds, LayerId, Why};
use wp::foundation::overlay::{
    AnchorSource, Backdrop, Closer, FocusPolicy, OverlayContent, OverlayFrame, OverlayKind,
    OverlaySpec, OverlaySurface,
};
use wp::foundation::popper::{AnchorHandle, PopperOptions};
use wp::foundation::popup::Popup;
use wp::foundation::probe;

use super::*;
use crate::menu::{Closed, Look, Pointer, Request};
use crate::shell::MenuEntry;

#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<&'static str>>,
    shown: RefCell<Vec<(Bounds<Pixels>, Vec<Bounds<Pixels>>)>>,
}

impl menu::Host for Recorder {
    fn show(&self, frame: Bounds<Pixels>, panels: &[Bounds<Pixels>]) {
        self.calls.borrow_mut().push("show");
        self.shown.borrow_mut().push((frame, panels.to_vec()));
    }

    fn hide(&self) {
        self.calls.borrow_mut().push("hide");
    }
}

impl Recorder {
    fn calls(&self) -> Vec<&'static str> {
        self.calls.borrow().clone()
    }

    fn last_shown(&self) -> (Bounds<Pixels>, Vec<Bounds<Pixels>>) {
        match self.shown.borrow().last() {
            Some(shown) => shown.clone(),
            None => panic!("the host never showed the menu window"),
        }
    }
}

#[derive(Clone, Default)]
struct Shared {
    open: Rc<Cell<bool>>,
    closes: Rc<RefCell<Vec<Close>>>,
    anchor: AnchorHandle,
}

struct Owner(Shared);

impl Render for Owner {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shared = self.0.clone();
        let (open, closes) = (shared.open.clone(), shared.closes.clone());
        let popup = Popup::new("pop")
            .open(open.get())
            .anchor(AnchorSource::Element(shared.anchor.clone()))
            .focus(FocusPolicy::Stay)
            .on_close(move |close, window, _| {
                open.set(false);
                closes.borrow_mut().push(*close);
                window.refresh();
            })
            .content(|_, _, _| {
                node("guest-item", Role::Button)
                    .size(px(30.))
                    .into_any_element()
            });
        div()
            .size_full()
            .children(probe::frame())
            .child(
                node("trigger", Role::Button)
                    .absolute()
                    .left(px(40.))
                    .top(px(40.))
                    .w(px(80.))
                    .h(px(24.))
                    .child(shared.anchor.track()),
            )
            .child(popup)
    }
}

fn area() -> Bounds<Pixels> {
    Bounds::from_corners(point(px(-50.), px(0.)), point(px(2400.), px(1600.)))
}

struct Fixture {
    owner: VisualTestContext,
    menu: WindowHandle<ContextMenu>,
    menu_id: WindowId,
    host: Rc<Recorder>,
    frame: Bounds<Pixels>,
    shared: Shared,
}

impl Fixture {
    fn new(cx: &mut TestAppContext) -> Self {
        probe::enable();
        cx.update(wp::init);
        let host = Rc::new(Recorder::default());
        let menu = cx
            .update(|cx| menu::open(host.clone(), cx))
            .expect("no window for the menu");
        let shared = Shared::default();
        let seen = shared.clone();
        let mut owner = cx.add_window_view(move |_, _| Owner(seen)).1.clone();
        owner.run_until_parked();
        let viewport = owner.update(|window, _| window.viewport_size());
        let frame = surface_frame(viewport, area());
        let menu_id = cx.update(|cx| {
            bridge(|_, _| area(), cx);
            menu.update(cx, |_, window, _| {
                window.resize(frame.size);
                window.window_handle().window_id()
            })
            .expect("the menu window")
        });
        assert!(owner.update(|window, cx| install(window, std::ptr::null_mut(), cx)));
        owner.run_until_parked();
        Self {
            owner,
            menu,
            menu_id,
            host,
            frame,
            shared,
        }
    }

    fn set_open(&mut self, open: bool) {
        self.shared.open.set(open);
        self.owner.update(|window, _| window.refresh());
        self.owner.run_until_parked();
    }

    fn settle(&mut self) {
        self.owner
            .executor()
            .advance_clock(Duration::from_millis(1_000));
        self.owner.run_until_parked();
    }

    fn lease(&mut self) -> Option<u64> {
        let menu = self.menu;
        self.owner
            .cx
            .update(|cx| menu.update(cx, |menu, _, _| menu.guest_lease()))
            .expect("the menu window")
    }

    fn guest_bounds(&mut self) -> Option<Bounds<Pixels>> {
        let menu = self.menu;
        self.owner
            .cx
            .update(|cx| menu.update(cx, |menu, _, _| menu.guest_bounds()))
            .expect("the menu window")
    }

    fn adopted(&mut self) -> bool {
        let (menu_id, owner) = (self.menu_id, self.owner_ui());
        self.owner
            .cx
            .read(|cx| WindowUi::for_id(menu_id, cx))
            .is_some_and(|ui| ui == owner)
    }

    fn owner_ui(&mut self) -> Entity<WindowUi> {
        self.owner.update(|window, cx| WindowUi::of(window, cx))
    }

    fn top_layer_bounds(&mut self) -> Option<Bounds<Pixels>> {
        let ui = self.owner_ui();
        self.owner.update(|_, cx| {
            ui.update(cx, |ui, _| {
                let top = ui.layers().top()?;
                ui.layers().options(top)?.bounds.get()
            })
        })
    }

    fn pointer(&mut self, event: Pointer, at: Point<Pixels>) -> bool {
        let taken = self.owner.cx.update(|cx| menu::pointer(event, at, cx));
        self.owner.run_until_parked();
        taken
    }

    fn native(&mut self) -> Rc<Cell<Option<Closed>>> {
        let chosen = Rc::new(Cell::new(None));
        let answer = chosen.clone();
        self.owner.cx.update(|cx| {
            menu::show(
                Request {
                    items: vec![MenuEntry::named("Copy", true)],
                    at: point(px(10.), px(10.)),
                    area: Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.))),
                    look: Look::dark(),
                    chosen: Box::new(move |closed, _| answer.set(Some(closed))),
                    reorder: None,
                },
                cx,
            )
        });
        self.owner.run_until_parked();
        chosen
    }

    fn open_direct(&mut self, kind: OverlayKind, anchor: AnchorSource) -> Box<dyn OverlaySurface> {
        let spec = spec(kind, anchor);
        self.owner.update(|window, cx| {
            let host = WindowUi::of(window, cx).read(cx).host();
            host.open(&spec, window, cx)
        })
    }
}

type Gate = Rc<RefCell<Option<Box<dyn OverlaySurface>>>>;

fn spec(kind: OverlayKind, anchor: AnchorSource) -> OverlaySpec {
    OverlaySpec {
        layer: LayerId(9_000),
        kind,
        anchor,
        popper: PopperOptions::default(),
        backdrop: Backdrop::None,
        focus: FocusPolicy::Stay,
        edge: None,
    }
}

fn at(x: f32, y: f32) -> AnchorSource {
    AnchorSource::Point(point(px(x), px(y)))
}

fn draw(fixture: &mut Fixture, surface: &mut Box<dyn OverlaySurface>, id: &'static str) {
    let spec = spec(OverlayKind::Popup, at(200., 200.));
    let content: OverlayContent =
        Rc::new(move |_, _, _| node(id, Role::Button).size(px(20.)).into_any_element());
    let (bounds, placed) = (LayerBounds::default(), Rc::default());
    let close = Closer::new(|_, _, _| {});
    let drawn = fixture.owner.update(|window, cx| {
        surface.frame(
            OverlayFrame {
                spec: &spec,
                content: &content,
                progress: 1.,
                bounds: &bounds,
                placed: &placed,
                close: &close,
                depth: 0,
            },
            window,
            cx,
        )
    });
    assert!(drawn.is_none(), "the owner was handed the guest");
    fixture.owner.run_until_parked();
}

fn close(fixture: &mut Fixture, surface: Box<dyn OverlaySurface>) {
    let gate: Gate = Rc::new(RefCell::new(Some(surface)));
    fixture.owner.update(|window, cx| {
        if let Some(surface) = gate.borrow_mut().take() {
            surface.close(window, cx)
        }
    });
    fixture.owner.run_until_parked();
}

fn in_menu(fixture: &Fixture, id: &str) -> Option<Bounds<Pixels>> {
    probe::find_in(fixture.menu_id, id).map(|mark| mark.bounds)
}

#[gpui::test]
fn a_popup_draws_in_the_pooled_menu_window_with_owner_space_bounds(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    assert_eq!(fixture.frame.origin, point(px(-50.), px(0.)));
    fixture.set_open(true);
    assert!(fixture.lease().is_some());
    assert!(
        fixture.adopted(),
        "the menu window joined the owner's family"
    );
    let offset = fixture.frame.origin;
    let item = in_menu(&fixture, "guest-item").expect("the guest drew in the menu window");
    assert_eq!(item.origin, point(px(40.), px(68.)) - offset);
    assert!(
        probe::find_in(
            fixture
                .owner
                .update(|window, _| window.window_handle().window_id()),
            "guest-item"
        )
        .is_none(),
        "the owner drew the guest too"
    );
    let local = fixture.guest_bounds().expect("the guest's surface bounds");
    assert_eq!(local.origin, item.origin);
    assert_eq!(
        fixture.top_layer_bounds(),
        Some(Bounds::new(local.origin + offset, local.size)),
        "the layer's bounds are in the owner's space"
    );
    assert_eq!(fixture.host.calls(), ["show", "show"]);
    assert_eq!(fixture.host.shown.borrow()[0], (fixture.frame, Vec::new()));
    assert_eq!(fixture.host.last_shown(), (fixture.frame, vec![local]));
}

#[gpui::test]
fn the_surface_reports_the_menu_window_and_its_offset(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    let surface = fixture.open_direct(OverlayKind::Popup, at(60., 60.));
    assert_eq!(surface.window(), Some(fixture.menu.into()));
    assert_eq!(surface.offset(), fixture.frame.origin);
    close(&mut fixture, surface);
    assert_eq!(fixture.lease(), None);
}

#[gpui::test]
fn modals_toasts_tooltips_and_viewport_popups_stay_in_the_owner_window(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    for (kind, anchor) in [
        (OverlayKind::Modal, AnchorSource::Viewport),
        (OverlayKind::Toast, at(10., 10.)),
        (OverlayKind::Tooltip, at(10., 10.)),
        (OverlayKind::Popup, AnchorSource::Viewport),
    ] {
        let surface = fixture.open_direct(kind, anchor);
        assert_eq!(surface.window(), None, "{kind:?} left the owner window");
        close(&mut fixture, surface);
    }
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert!(fixture.host.calls().is_empty());
}

#[gpui::test]
fn a_popup_opened_from_inside_the_menu_window_stays_in_it(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    fixture.set_open(true);
    let lease = fixture.lease();
    let spec = spec(OverlayKind::Popup, at(10., 10.));
    let menu = fixture.menu;
    let window = fixture
        .owner
        .cx
        .update(|cx| {
            menu.update(cx, |_, window, cx| {
                let host = WindowUi::of(window, cx).read(cx).host();
                host.open(&spec, window, cx).window()
            })
        })
        .expect("the menu window");
    assert_eq!(window, None);
    assert_eq!(
        fixture.lease(),
        lease,
        "the nested popup replaced its parent"
    );
}

#[gpui::test]
fn a_native_menu_evicts_the_guest_and_releases_the_window(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    fixture.set_open(true);
    assert!(fixture.adopted());
    fixture.native();
    fixture.settle();
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert!(!fixture.shared.open.get());
    assert_eq!(
        *fixture.shared.closes.borrow(),
        [Close::new(Why::Toggled, By::Code)]
    );
    assert!(in_menu(&fixture, "guest-item").is_none());
    assert_eq!(fixture.host.calls(), ["show", "show", "show"]);
}

#[gpui::test]
fn a_guest_replaces_an_open_native_menu(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    let chosen = fixture.native();
    fixture.set_open(true);
    assert_eq!(chosen.get(), Some(Closed::Otherwise));
    assert!(fixture.lease().is_some());
    assert_eq!(fixture.host.calls(), ["show", "hide", "show", "show"]);
    assert!(in_menu(&fixture, "guest-item").is_some());
}

#[gpui::test]
fn a_press_outside_the_guest_closes_it_and_a_press_inside_reaches_it(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    fixture.set_open(true);
    let inside = fixture.guest_bounds().expect("the guest's bounds").center();
    assert!(!fixture.pointer(Pointer::Pressed, inside));
    assert!(!fixture.pointer(Pointer::Moved, point(px(1.), px(1.))));
    assert!(fixture.shared.open.get());
    assert!(fixture.pointer(Pointer::Pressed, point(px(1.), px(1.))));
    fixture.settle();
    assert!(!fixture.shared.open.get());
    assert_eq!(
        *fixture.shared.closes.borrow(),
        [Close::new(Why::PressOutside, By::Pointer)]
    );
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert_eq!(fixture.host.calls().last(), Some(&"hide"));
}

#[gpui::test]
fn closing_the_popup_hides_the_window_and_releases_it(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    fixture.set_open(true);
    fixture.set_open(false);
    assert_eq!(
        fixture.lease(),
        None,
        "a closing menu must release the next click immediately"
    );
    fixture.settle();
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert!(in_menu(&fixture, "guest-item").is_none());
    assert_eq!(fixture.host.calls(), ["show", "show", "hide"]);
}

#[gpui::test]
fn a_stale_surface_never_tears_down_a_newer_guest(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    let mut first = fixture.open_direct(OverlayKind::Popup, at(60., 60.));
    draw(&mut fixture, &mut first, "first");
    let mut second = fixture.open_direct(OverlayKind::Popup, at(60., 60.));
    draw(&mut fixture, &mut second, "second");
    let lease = fixture.lease();
    close(&mut fixture, first);
    assert_eq!(fixture.lease(), lease);
    assert!(fixture.adopted());
    assert!(in_menu(&fixture, "second").is_some());
    drop(second);
    fixture.owner.run_until_parked();
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert_eq!(fixture.host.calls().last(), Some(&"hide"));
}

#[gpui::test]
fn dropping_an_unclosed_surface_ends_its_lease(cx: &mut TestAppContext) {
    let mut fixture = Fixture::new(cx);
    let mut surface = fixture.open_direct(OverlayKind::Popup, at(60., 60.));
    draw(&mut fixture, &mut surface, "dropped");
    assert!(fixture.adopted());
    drop(surface);
    fixture.owner.run_until_parked();
    assert_eq!(fixture.lease(), None);
    assert!(!fixture.adopted());
    assert_eq!(fixture.host.calls(), ["show", "show", "hide"]);
}
