use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyWindowHandle, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, ParentElement, Pixels, Point,
    Position, Size, Style, Styled, Window, canvas, deferred, div,
};

use crate::foundation::dismiss::{Close, LayerBounds, LayerId, OnClose};
use crate::foundation::placement::{Placed, Side};
use crate::foundation::popper::{AnchorHandle, PopperOptions, popper};
use crate::foundation::settling::Settling;
use crate::foundation::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    Popup,
    Modal,
    Tooltip,
    Toast,
}

impl OverlayKind {
    pub fn priority_base(self) -> usize {
        match self {
            OverlayKind::Popup | OverlayKind::Modal => 1_000,
            OverlayKind::Toast => 2_000,
            OverlayKind::Tooltip => 3_000,
        }
    }
}

#[derive(Clone)]
pub enum AnchorSource {
    Element(AnchorHandle),
    Point(Point<Pixels>),
    Viewport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    None,
    Occlude,
    Scrim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusPolicy {
    Stay,
    Take,
    Trap,
}

#[derive(Clone)]
pub struct OverlaySpec {
    pub layer: LayerId,
    pub kind: OverlayKind,
    pub anchor: AnchorSource,
    pub popper: PopperOptions,
    pub backdrop: Backdrop,
    pub focus: FocusPolicy,
    pub edge: Option<Side>,
}

#[derive(Clone)]
pub struct Closer(OnClose);

impl Closer {
    pub fn new(f: impl Fn(Close, &mut Window, &mut App) + 'static) -> Self {
        Self(Rc::new(f))
    }

    pub fn from_rc(f: OnClose) -> Self {
        Self(f)
    }

    pub fn close(&self, close: Close, window: &mut Window, cx: &mut App) {
        (self.0)(close, window, cx)
    }
}

#[derive(Clone)]
pub struct OverlayCx {
    pub placed: Option<Placed>,
    pub close: Closer,
    pub settling: Option<Settling>,
}

pub type OverlayContent = Rc<dyn Fn(&OverlayCx, &mut Window, &mut App) -> AnyElement>;

pub struct OverlayFrame<'a> {
    pub spec: &'a OverlaySpec,
    pub content: &'a OverlayContent,
    pub progress: f32,
    pub bounds: &'a LayerBounds,
    pub placed: &'a Rc<Cell<Option<Placed>>>,
    pub close: &'a Closer,
    pub depth: usize,
}

impl OverlayFrame<'_> {
    pub fn overlay_cx(&self) -> OverlayCx {
        OverlayCx {
            placed: self.placed.get(),
            close: self.close.clone(),
            settling: None,
        }
    }

    pub fn priority(&self) -> usize {
        self.spec.kind.priority_base() + self.depth
    }
}

pub trait OverlayHost: 'static {
    fn open(&self, spec: &OverlaySpec, owner: &mut Window, cx: &mut App)
    -> Box<dyn OverlaySurface>;
}

pub trait OverlaySurface: 'static {
    fn frame(
        &mut self,
        frame: OverlayFrame<'_>,
        owner: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement>;

    fn close(self: Box<Self>, owner: &mut Window, cx: &mut App);

    fn window(&self) -> Option<AnyWindowHandle> {
        None
    }

    fn handles_window_blur(&self) -> bool {
        false
    }

    fn offset(&self) -> Point<Pixels> {
        Point::default()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InWindowHost;

impl OverlayHost for InWindowHost {
    fn open(&self, _: &OverlaySpec, _: &mut Window, _: &mut App) -> Box<dyn OverlaySurface> {
        Box::new(InWindowSurface)
    }
}

struct InWindowSurface;

impl OverlaySurface for InWindowSurface {
    fn frame(
        &mut self,
        frame: OverlayFrame<'_>,
        owner: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        Some(in_window(frame, owner, cx))
    }

    fn close(self: Box<Self>, _: &mut Window, _: &mut App) {}
}

pub fn in_window(frame: OverlayFrame<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    let spec = frame.spec;
    let progress = frame.progress.clamp(0., 1.);
    let content = (frame.content)(&frame.overlay_cx(), window, cx);
    let id = ElementId::named_usize("wp-layer", spec.layer.0 as usize);
    let backdrop = match spec.backdrop {
        Backdrop::None => None,
        Backdrop::Occlude => Some(
            div()
                .id(("wp-backdrop", spec.layer.0))
                .size_full()
                .occlude(),
        ),
        Backdrop::Scrim => Some(
            div()
                .id(("wp-backdrop", spec.layer.0))
                .size_full()
                .occlude()
                .bg(Theme::of(window, cx).color.scrim)
                .opacity(progress),
        ),
    };
    let body = match spec.kind {
        OverlayKind::Modal => fill(modal_body(
            content,
            spec.edge,
            spec.popper.slide * (1. - progress),
            progress,
            frame.bounds.clone(),
        ))
        .into_any_element(),
        _ => popper(spec.anchor.clone(), div().id(id).child(content))
            .options(spec.popper.clone())
            .progress(progress)
            .placed(frame.placed.clone())
            .bounds(frame.bounds.clone())
            .into_any_element(),
    };
    deferred(div().absolute().children(backdrop.map(fill)).child(body))
        .with_priority(frame.priority())
        .into_any_element()
}

fn modal_body(
    content: AnyElement,
    edge: Option<Side>,
    slide: Pixels,
    progress: f32,
    bounds: LayerBounds,
) -> impl IntoElement {
    let tracker = canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full();
    let surface = div().relative().flex().opacity(progress);
    let surface = match edge {
        None => surface.top(slide),
        Some(Side::Top) => surface.flex_col().top(-slide),
        Some(Side::Bottom) => surface.flex_col().top(slide),
        Some(Side::Left) => surface.flex_row().left(-slide),
        Some(Side::Right) => surface.flex_row().left(slide),
    }
    .child(content)
    .child(tracker);
    let stage = div().size_full().flex();
    match edge {
        None => stage.items_center().justify_center(),
        Some(Side::Top) => stage.flex_col().justify_start(),
        Some(Side::Bottom) => stage.flex_col().justify_end(),
        Some(Side::Left) => stage.flex_row().justify_start(),
        Some(Side::Right) => stage.flex_row().justify_end(),
    }
    .child(surface)
}

pub struct Fill {
    child: Option<AnyElement>,
}

pub fn fill(child: impl IntoElement) -> Fill {
    Fill {
        child: Some(child.into_any_element()),
    }
}

impl Element for Fill {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let mut child = self.child.take()?;
        let viewport = window.viewport_size();
        child.layout_as_root(
            Size {
                width: AvailableSpace::Definite(viewport.width),
                height: AvailableSpace::Definite(viewport.height),
            },
            window,
            cx,
        );
        child.prepaint_at(Point::default(), window, cx);
        Some(child)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        child: &mut Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = child.as_mut() {
            child.paint(window, cx);
        }
    }
}

impl IntoElement for Fill {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{Role, StatefulInteractiveElement, TestAppContext, point, px};

    use super::*;
    use crate::foundation::popup::Popup;
    use crate::foundation::popup::fixtures::{Switch, item};
    use crate::foundation::window_ui::WindowUi;
    use crate::test_support::{advance, harness, mark};

    type Log = Rc<RefCell<Vec<&'static str>>>;

    struct Recording(Log);

    struct RecordingSurface(Log);

    impl OverlayHost for Recording {
        fn open(&self, spec: &OverlaySpec, _: &mut Window, _: &mut App) -> Box<dyn OverlaySurface> {
            assert_eq!(spec.kind, OverlayKind::Popup);
            self.0.borrow_mut().push("open");
            Box::new(RecordingSurface(self.0.clone()))
        }
    }

    impl OverlaySurface for RecordingSurface {
        fn frame(
            &mut self,
            frame: OverlayFrame<'_>,
            owner: &mut Window,
            cx: &mut App,
        ) -> Option<AnyElement> {
            self.0.borrow_mut().push("frame");
            Some((frame.content)(&frame.overlay_cx(), owner, cx))
        }

        fn close(self: Box<Self>, _: &mut Window, _: &mut App) {
            self.0.borrow_mut().push("close");
        }
    }

    #[gpui::test]
    fn a_custom_host_receives_open_frame_and_close_in_order(cx: &mut TestAppContext) {
        let log: Log = Rc::default();
        let open = Switch::default();
        let o = open.clone();
        let cx = harness(cx, move |_, _| {
            Popup::new("pop")
                .open(o.get())
                .anchor(AnchorSource::Point(point(px(10.), px(10.))))
                .role(Role::Menu)
                .on_close(o.closer())
                .content(item("item"))
        });
        let host = Rc::new(Recording(log.clone()));
        cx.update(|window, cx| WindowUi::of(window, cx).update(cx, |ui, _| ui.set_host(host)));
        open.set(cx, true);
        assert_eq!(mark("pop-surface").label, "Menu");
        assert_eq!(mark("item").bounds.origin, point(px(0.), px(0.)));
        open.set(cx, false);
        advance(cx, 1_000);
        let mut seen = log.borrow().clone();
        seen.dedup();
        assert_eq!(seen, ["open", "frame", "close"]);
    }

    #[gpui::test]
    fn the_in_window_host_draws_upper_layers_on_top(cx: &mut TestAppContext) {
        let (lower, upper) = (Switch::default(), Switch::default());
        let hits: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let (l, u, h) = (lower.clone(), upper.clone(), hits.clone());
        let layer =
            move |id: &'static str, switch: &Switch, hits: &Rc<RefCell<Vec<&'static str>>>| {
                let hits = hits.clone();
                Popup::new(id)
                    .open(switch.get())
                    .anchor(AnchorSource::Point(point(px(10.), px(10.))))
                    .focus(FocusPolicy::Stay)
                    .surface(|el, _, _| el.occlude())
                    .content(move |_, _, _| {
                        let hits = hits.clone();
                        div()
                            .id(id)
                            .size(px(40.))
                            .on_click(move |_, _, _| hits.borrow_mut().push(id))
                            .into_any_element()
                    })
            };
        let cx = harness(cx, move |_, _| {
            div()
                .child(layer("upper", &u, &h))
                .child(layer("lower", &l, &h))
        });
        lower.set(cx, true);
        upper.set(cx, true);
        cx.simulate_click(point(px(30.), px(34.)), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*hits.borrow(), ["upper"]);
        assert!(lower.get() && upper.get());
    }
}
