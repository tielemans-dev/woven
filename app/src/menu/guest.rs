use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, ElementId, Entity, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Styled, Window, canvas, div,
};
use woven_ui::woven_primitives as wp;
use wp::foundation::dismiss::{By, Close, LayerBounds, LayerId, Why};
use wp::foundation::overlay::{AnchorSource, Closer, OverlayContent, OverlayCx, OverlaySpec};
use wp::foundation::placement::Placed;
use wp::foundation::popper::{AnchorHandle, popper};
use wp::foundation::window_ui::WindowUi;

use super::{ContextMenu, Host, Pointer};

pub struct GuestView {
    pub spec: OverlaySpec,
    pub content: OverlayContent,
    pub close: Closer,
    pub progress: f32,
    pub placed: Rc<Cell<Option<Placed>>>,
    pub bounds: LayerBounds,
}

pub(super) struct Guest {
    lease: u64,
    owner: AnyWindowHandle,
    ui: Entity<WindowUi>,
    frame: Bounds<Pixels>,
    view: Option<GuestView>,
    local: LayerBounds,
    sent: Rc<RefCell<Option<Vec<Bounds<Pixels>>>>>,
}

impl Guest {
    fn layer(&self) -> Option<LayerId> {
        self.view.as_ref().map(|view| view.spec.layer)
    }

    fn closer(&self) -> Option<Closer> {
        self.view.as_ref().map(|view| view.close.clone())
    }
}

fn close_in(owner: AnyWindowHandle, closer: Closer, close: Close, cx: &mut App) {
    cx.defer(move |cx| {
        owner
            .update(cx, |_, window, cx| closer.close(close, window, cx))
            .ok();
    });
}

fn rebased(anchor: &AnchorSource, offset: Point<Pixels>) -> AnchorSource {
    match anchor {
        AnchorSource::Element(handle) => {
            let moved = AnchorHandle::new();
            moved.set(
                (handle.bounds()).map(|bounds| Bounds::new(bounds.origin - offset, bounds.size)),
            );
            AnchorSource::Element(moved)
        }
        AnchorSource::Point(at) => AnchorSource::Point(*at - offset),
        AnchorSource::Viewport => AnchorSource::Viewport,
    }
}

fn above(ui: &Entity<WindowUi>, layer: LayerId, cx: &mut App) -> Vec<Bounds<Pixels>> {
    ui.update(cx, |ui, _| {
        let layers = ui.layers();
        let ids = layers.ids();
        let Some(at) = ids.iter().position(|id| *id == layer) else {
            return Vec::new();
        };
        (ids[at + 1..].iter())
            .filter_map(|id| layers.options(*id).and_then(|options| options.bounds.get()))
            .collect()
    })
}

struct Sync {
    host: Rc<dyn Host>,
    ui: Entity<WindowUi>,
    layer: LayerId,
    frame: Bounds<Pixels>,
    local: LayerBounds,
    owner_bounds: LayerBounds,
    sent: Rc<RefCell<Option<Vec<Bounds<Pixels>>>>>,
}

impl Sync {
    fn run(&self, cx: &mut App) {
        let Some(local) = self.local.get() else {
            return;
        };
        let offset = self.frame.origin;
        (self.owner_bounds).set(Some(Bounds::new(local.origin + offset, local.size)));
        let mut panels = vec![local];
        panels.extend(above(&self.ui, self.layer, cx));
        if self.sent.borrow().as_ref() == Some(&panels) {
            return;
        }
        self.sent.replace(Some(panels.clone()));
        let (host, frame) = (self.host.clone(), self.frame);
        cx.defer(move |_| host.show(frame, &panels));
    }
}

impl ContextMenu {
    pub fn lease(
        &mut self,
        owner: AnyWindowHandle,
        ui: &Entity<WindowUi>,
        frame: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.close(super::Closing::Replaced, cx);
        self.evict_guest(window, cx);
        self.leases += 1;
        WindowUi::adopt(window.window_handle().window_id(), ui, cx);
        self.guest = Some(Guest {
            lease: self.leases,
            owner,
            ui: ui.clone(),
            frame,
            view: None,
            local: LayerBounds::default(),
            sent: Rc::default(),
        });
        self.leases
    }

    pub fn host_guest(&mut self, lease: u64, view: GuestView, cx: &mut Context<Self>) -> bool {
        let Some(guest) = self.guest.as_mut().filter(|guest| guest.lease == lease) else {
            return false;
        };
        let first = guest.view.is_none();
        guest.view = Some(view);
        if first {
            let (host, frame) = (self.host.clone(), guest.frame);
            guest.sent.replace(Some(Vec::new()));
            cx.defer(move |_| host.show(frame, &[]));
        }
        cx.notify();
        true
    }

    pub fn end_lease(&mut self, lease: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.leases != lease {
            return;
        }
        let Some(guest) = self.guest.take() else {
            return;
        };
        if guest.view.is_some() {
            let host = self.host.clone();
            cx.defer(move |_| host.hide());
        }
        WindowUi::release(window.window_handle().window_id(), cx);
        cx.notify();
    }

    pub fn guest_lease(&self) -> Option<u64> {
        self.guest.as_ref().map(|guest| guest.lease)
    }

    pub fn guest_bounds(&self) -> Option<Bounds<Pixels>> {
        self.guest.as_ref().and_then(|guest| guest.local.get())
    }

    pub(super) fn evict_guest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(guest) = self.guest.take() else {
            return;
        };
        self.leases += 1;
        WindowUi::release(window.window_handle().window_id(), cx);
        if let Some(closer) = guest.closer() {
            close_in(guest.owner, closer, Close::new(Why::Toggled, By::Code), cx);
        }
        cx.notify();
    }

    pub(super) fn dismiss_guest(&mut self, cx: &mut Context<Self>) {
        let Some(guest) = self.guest.as_ref() else {
            return;
        };
        if let Some(closer) = guest.closer() {
            close_in(
                guest.owner,
                closer,
                Close::new(Why::WindowLeft, By::Pointer),
                cx,
            );
        }
    }

    pub(super) fn guest_pointer(
        &mut self,
        event: Pointer,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let guest = self.guest.as_ref()?;
        let inside = (guest.local.get()).is_some_and(|bounds| bounds.contains(&at))
            || (guest.layer())
                .is_some_and(|layer| above(&guest.ui, layer, cx).iter().any(|b| b.contains(&at)));
        if inside || !matches!(event, Pointer::Pressed | Pointer::RightPressed) {
            return Some(false);
        }
        let (owner, frame, closer) = (guest.owner, guest.frame, guest.closer());
        let at = frame.origin + at;
        if let Some(closer) = closer {
            let trigger = event == Pointer::Pressed
                && guest.layer().is_some_and(|layer| {
                    guest.ui.update(cx, |ui, _| {
                        ui.layers().options(layer).is_some_and(|options| {
                            options
                                .also_inside
                                .iter()
                                .any(|anchor| anchor.bounds().is_some_and(|b| b.contains(&at)))
                        })
                    })
                });
            let why = if trigger {
                Why::Toggled
            } else {
                Why::PressOutside
            };
            close_in(owner, closer, Close::new(why, By::Pointer), cx);
        }
        Some(
            event == Pointer::Pressed
                || (frame.contains(&at) && self.host.clone().press_under(at, cx)),
        )
    }

    pub(super) fn draw_guest(&self, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let guest = self.guest.as_ref()?;
        let view = guest.view.as_ref()?;
        let offset = guest.frame.origin;
        let ocx = OverlayCx {
            placed: view.placed.get(),
            close: view.close.clone(),
            settling: None,
        };
        let content = (view.content)(&ocx, window, cx);
        let layer = view.spec.layer;
        let body = popper(
            rebased(&view.spec.anchor, offset),
            div()
                .id(ElementId::named_usize("wp-layer", layer.0 as usize))
                .child(content),
        )
        .options(view.spec.popper.clone())
        .progress(view.progress.clamp(0., 1.))
        .placed(view.placed.clone())
        .bounds(guest.local.clone());
        let sync = Sync {
            host: self.host.clone(),
            ui: guest.ui.clone(),
            layer,
            frame: guest.frame,
            local: guest.local.clone(),
            owner_bounds: view.bounds.clone(),
            sent: guest.sent.clone(),
        };
        let tracker = canvas(|_, _, _| {}, move |_, _, _, cx| sync.run(cx))
            .absolute()
            .size_0();
        Some(
            div()
                .absolute()
                .size_full()
                .child(body)
                .child(tracker)
                .into_any_element(),
        )
    }
}
