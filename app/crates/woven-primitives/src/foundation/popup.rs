use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyWindowHandle, App, Context, Div, ElementId, Empty, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, RenderOnce, Role,
    Stateful, Styled, Subscription, Task, WeakEntity, Window, div,
};

use crate::foundation::a11y::node;
use crate::foundation::bind::keyed_when;
use crate::foundation::dismiss::{
    By, Close, DismissOn, LayerBounds, LayerId, LayerOptions, LayerToken, OnClose, Why,
};
use crate::foundation::focus::{FocusReturn, FocusScope, GiveFocus};
use crate::foundation::motion;
use crate::foundation::overlay::{
    AnchorSource, Backdrop, Closer, FocusPolicy, OverlayContent, OverlayCx, OverlayFrame,
    OverlayKind, OverlaySpec, OverlaySurface,
};
use crate::foundation::placement::{Placed, Side};
use crate::foundation::popper::{AnchorHandle, PopperOptions};
use crate::foundation::presence::{Phase, Presence};
use crate::foundation::settling::Settling;
use crate::foundation::styling::part_id;
use crate::foundation::window_ui::WindowUi;

pub type SurfaceFn = Rc<dyn Fn(Stateful<Div>, &mut Window, &mut App) -> Stateful<Div>>;
pub type CloseFn = Rc<dyn Fn(&Close, &mut Window, &mut App)>;
pub type OpenChangeFn = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct LayerConfig {
    pub(crate) id: ElementId,
    pub(crate) open: bool,
    pub(crate) kind: OverlayKind,
    pub(crate) anchor: AnchorSource,
    pub(crate) options: PopperOptions,
    pub(crate) edge: Option<Side>,
    pub(crate) backdrop: Option<Backdrop>,
    pub(crate) dismiss_on: DismissOn,
    pub(crate) modal: bool,
    pub(crate) focus: FocusPolicy,
    pub(crate) initial_focus: Option<FocusHandle>,
    pub(crate) fallback_focus: Option<FocusHandle>,
    pub(crate) return_focus: Option<GiveFocus>,
    pub(crate) role: Role,
    pub(crate) surface: Option<SurfaceFn>,
    pub(crate) content: Option<OverlayContent>,
    pub(crate) on_close: Option<CloseFn>,
    pub(crate) on_open_change_complete: Option<OpenChangeFn>,
    pub(crate) also_inside: Vec<AnchorHandle>,
    pub(crate) enter: Duration,
    pub(crate) exit: Duration,
    pub(crate) settling: Option<Duration>,
}

impl LayerConfig {
    pub(crate) fn new(id: ElementId, kind: OverlayKind) -> Self {
        let modal = kind == OverlayKind::Modal;
        Self {
            id,
            open: false,
            kind,
            anchor: AnchorSource::Viewport,
            options: PopperOptions::default(),
            edge: None,
            backdrop: None,
            dismiss_on: match modal {
                true => DismissOn::MODAL,
                false => DismissOn::POPOVER,
            },
            modal,
            focus: match modal {
                true => FocusPolicy::Trap,
                false => FocusPolicy::Take,
            },
            initial_focus: None,
            fallback_focus: None,
            return_focus: None,
            role: Role::Dialog,
            surface: None,
            content: None,
            on_close: None,
            on_open_change_complete: None,
            also_inside: Vec::new(),
            enter: motion::ms(motion::SMALL),
            exit: motion::ms(motion::SMALL),
            settling: None,
        }
    }

    fn backdrop(&self) -> Backdrop {
        match (self.backdrop, self.modal) {
            (Some(backdrop), _) => backdrop,
            (None, true) => Backdrop::Occlude,
            (None, false) => Backdrop::None,
        }
    }
}

pub struct LayerState {
    presence: Presence,
    token: Option<LayerToken>,
    surface: Option<Box<dyn OverlaySurface>>,
    spec: Option<OverlaySpec>,
    scope: FocusScope,
    focus_return: Option<FocusReturn>,
    bounds: LayerBounds,
    placed: Rc<Cell<Option<Placed>>>,
    ui: Option<Entity<WindowUi>>,
    closer: Option<OnClose>,
    on_close: Option<CloseFn>,
    on_open_change_complete: Option<OpenChangeFn>,
    requested: Option<Close>,
    pressed: Rc<Cell<bool>>,
    settling: Option<Settling>,
    timer: Option<Task<()>>,
    activation: Vec<Subscription>,
    focus_out: Option<Subscription>,
    owner: Option<AnyWindowHandle>,
    remote: Option<AnyWindowHandle>,
    offset: Point<Pixels>,
    focus_due: Rc<Cell<bool>>,
}

impl LayerState {
    fn new(enter: Duration, exit: Duration, cx: &mut App) -> Self {
        Self {
            presence: Presence::new(enter, exit),
            token: None,
            surface: None,
            spec: None,
            scope: FocusScope::new(cx),
            focus_return: None,
            bounds: LayerBounds::default(),
            placed: Rc::default(),
            ui: None,
            closer: None,
            on_close: None,
            on_open_change_complete: None,
            requested: None,
            pressed: Rc::default(),
            settling: None,
            timer: None,
            activation: Vec::new(),
            focus_out: None,
            owner: None,
            remote: None,
            offset: Point::default(),
            focus_due: Rc::default(),
        }
    }

    pub fn phase(&self) -> Phase {
        self.presence.phase()
    }

    pub fn layer(&self) -> Option<LayerId> {
        self.token.as_ref().map(LayerToken::id)
    }

    pub fn scope(&self) -> &FocusScope {
        &self.scope
    }

    pub fn bounds(&self) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.bounds.get()
    }

    pub fn placed(&self) -> Option<Placed> {
        self.placed.get()
    }

    pub fn idle(&self) -> bool {
        self.timer.is_none() && self.activation.is_empty() && self.focus_out.is_none()
    }

    pub fn surface_window(&self) -> Option<AnyWindowHandle> {
        self.remote
    }

    fn window_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.presence.open() {
            return;
        }
        let (Some(close), Some(ui)) = (self.closer.clone(), self.ui.clone()) else {
            return;
        };
        window.defer(cx, move |window, cx| {
            if !WindowUi::family_active(&ui, cx) {
                close(Close::new(Why::WindowLeft, By::Pointer), window, cx)
            }
        });
    }

    fn release(&mut self, cx: &mut App) {
        self.token = None;
        let (Some(surface), Some(owner)) = (self.surface.take(), self.owner) else {
            return;
        };
        cx.defer(move |cx| {
            owner
                .update(cx, |_, window, cx| surface.close(window, cx))
                .ok();
        });
    }
}

fn request_close(state: &WeakEntity<LayerState>, close: Close, window: &mut Window, cx: &mut App) {
    let Some(state) = state.upgrade() else {
        return;
    };
    let found = state.update(cx, |s, _| {
        if !s.presence.open() || s.requested.is_some() {
            return None;
        }
        s.requested = Some(close);
        Some((s.on_close.clone(), s.ui.clone(), s.layer(), s.owner))
    });
    let Some((on_close, ui, layer, owner)) = found else {
        return;
    };
    if let (Some(ui), Some(layer)) = (ui, layer) {
        ui.update(cx, |ui, _| ui.record_close(layer, close));
    }
    let Some(on_close) = on_close else {
        return;
    };
    let elsewhere = owner.filter(|owner| *owner != window.window_handle());
    let ran = elsewhere.map(|owner| {
        let on_close = on_close.clone();
        owner.update(cx, |_, owner, cx| on_close(&close, owner, cx))
    });
    if !matches!(ran, Some(Ok(()))) {
        on_close(&close, window, cx);
    }
}

fn focus_left(state: &WeakEntity<LayerState>, window: &mut Window, cx: &mut App) {
    let Some(state) = state.upgrade() else {
        return;
    };
    let (scope, ui, layer, closer) = {
        let s = state.read(cx);
        (s.scope.clone(), s.ui.clone(), s.layer(), s.closer.clone())
    };
    let (Some(ui), Some(layer), Some(closer)) = (ui, layer, closer) else {
        return;
    };
    if window.focused(cx).is_none() || scope.contains_focused(window, cx) {
        return;
    }
    if ui.update(cx, |ui, _| ui.layers().top()) != Some(layer) {
        return;
    }
    let by = match window.last_input_was_keyboard() {
        true => By::Keyboard,
        false => By::Pointer,
    };
    closer(Close::new(Why::FocusLeft, by), window, cx);
}

fn schedule(state: &Entity<LayerState>, wait: Option<Duration>, window: &mut Window, cx: &mut App) {
    let Some(wait) = wait else {
        state.update(cx, |s, _| s.timer = None);
        return;
    };
    let generation = state.read(cx).presence.generation();
    let weak = state.downgrade();
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(wait).await;
        cx.update(|window, cx| settle(&weak, generation, window, cx))
            .ok();
    });
    state.update(cx, |s, _| s.timer = Some(task));
}

fn settle(state: &WeakEntity<LayerState>, generation: u32, window: &mut Window, cx: &mut App) {
    let Some(state) = state.upgrade() else {
        return;
    };
    let settled = state.update(cx, |s, cx| {
        if s.presence.generation() != generation {
            return None;
        }
        s.timer = None;
        s.presence.settle();
        cx.notify();
        let surface = match s.presence.mounted() {
            true => None,
            false => {
                s.spec = None;
                s.surface.take()
            }
        };
        Some((
            surface,
            s.presence.open(),
            s.on_open_change_complete.clone(),
        ))
    });
    let Some((surface, open, complete)) = settled else {
        return;
    };
    if let Some(surface) = surface {
        surface.close(window, cx);
    }
    finished(complete, open, window, cx);
}

fn finished(complete: Option<OpenChangeFn>, open: bool, window: &mut Window, cx: &mut App) {
    if let Some(complete) = complete {
        window.defer(cx, move |window, cx| complete(&open, window, cx));
    }
}

fn opened(
    state: &Entity<LayerState>,
    cfg: &LayerConfig,
    now: Instant,
    window: &mut Window,
    cx: &mut App,
) {
    let ui = WindowUi::of(window, cx);
    let weak = state.downgrade();
    let closer: OnClose = Rc::new(move |close, window, cx| request_close(&weak, close, window, cx));
    let mut also_inside = cfg.also_inside.clone();
    if let AnchorSource::Element(anchor) = &cfg.anchor {
        also_inside.push(anchor.clone());
    }
    let (bounds, scope) = {
        let s = state.read(cx);
        (s.bounds.clone(), s.scope.clone())
    };
    let token = ui.update(cx, |ui, _| {
        ui.layers().push(LayerOptions {
            modal: cfg.modal,
            dismiss_on: cfg.dismiss_on,
            bounds,
            also_inside,
            close: closer.clone(),
        })
    });
    let spec = OverlaySpec {
        layer: token.id(),
        kind: cfg.kind,
        anchor: cfg.anchor.clone(),
        popper: cfg.options.clone(),
        backdrop: cfg.backdrop(),
        focus: cfg.focus,
        edge: cfg.edge,
    };
    let focus_return = match &cfg.return_focus {
        Some(give) => FocusReturn::external(give.clone()),
        None => FocusReturn::remember(window, cx),
    };
    let stale = state.update(cx, |s, _| s.surface.take());
    if let Some(stale) = stale {
        stale.close(window, cx);
    }
    let surface = ui.read(cx).host().open(&spec, window, cx);
    let owner = window.window_handle();
    let remote = surface.window().filter(|each| *each != owner);
    let offset = surface.offset();
    let mut activation = Vec::new();
    if cfg.dismiss_on.window_blur && !surface.handles_window_blur() {
        activation.push(state.update(cx, |_, cx| {
            cx.observe_window_activation(window, LayerState::window_activation)
        }));
        let watched = remote.and_then(|remote| {
            (remote.update(cx, |_, window, cx| {
                state.update(cx, |_, cx| {
                    cx.observe_window_activation(window, LayerState::window_activation)
                })
            }))
            .ok()
        });
        activation.extend(watched);
    }
    let focus_out = cfg.dismiss_on.focus_outside.then(|| {
        let weak = state.downgrade();
        let handle = scope.handle().clone();
        let listen = move |window: &mut Window, cx: &mut App| {
            window.on_focus_out(&handle, cx, move |_, window, cx| {
                focus_left(&weak, window, cx)
            })
        };
        match remote {
            Some(remote) => remote.update(cx, |_, window, cx| listen(window, cx)).ok(),
            None => Some(listen(window, cx)),
        }
    });
    let still = motion::still(cx);
    let settling = cfg.settling.map(|hold| {
        let mut settling = Settling::new(hold);
        settling.start_at(now);
        settling
    });
    let (wait, focus_due) = state.update(cx, |s, _| {
        s.token = Some(token);
        s.surface = Some(surface);
        s.spec = Some(spec);
        s.ui = Some(ui);
        s.closer = Some(closer);
        s.focus_return = Some(focus_return);
        s.requested = None;
        s.settling = settling;
        s.activation = activation;
        s.focus_out = focus_out.flatten();
        s.owner = Some(owner);
        s.remote = remote;
        s.offset = offset;
        (s.presence.set(true, now, still), s.focus_due.clone())
    });
    match wait {
        Some(_) => schedule(state, wait, window, cx),
        None => finished(cfg.on_open_change_complete.clone(), true, window, cx),
    }
    if cfg.focus != FocusPolicy::Stay && remote.is_some() {
        focus_due.set(true);
    } else if cfg.focus != FocusPolicy::Stay {
        let initial = cfg.initial_focus.clone();
        window.defer(cx, move |window, cx| match initial {
            Some(handle) => window.focus(&handle, cx),
            None => scope.focus_first(window, cx),
        });
    }
}

fn closed(
    state: &Entity<LayerState>,
    cfg: &LayerConfig,
    now: Instant,
    window: &mut Window,
    cx: &mut App,
) {
    let (scope, remote) = {
        let s = state.read(cx);
        (s.scope.clone(), s.remote)
    };
    let own_focused = match remote {
        Some(remote) => {
            let inside = remote.update(cx, |_, surface, cx| scope.contains_focused(surface, cx));
            inside.unwrap_or(false)
                && (state.read(cx).focus_return.as_ref())
                    .is_some_and(|back| back.untouched(window, cx))
        }
        None => scope.contains_focused(window, cx),
    };
    let still = remote.is_some() || motion::still(cx);
    let (wait, focus_return, close) = state.update(cx, |s, _| {
        s.token = None;
        s.activation = Vec::new();
        s.focus_out = None;
        s.focus_due.set(false);
        s.closer = None;
        let close = (s.requested.take()).unwrap_or(Close::new(Why::Toggled, By::Code));
        (
            s.presence.set(false, now, still),
            s.focus_return.take(),
            close,
        )
    });
    if let Some(focus_return) = focus_return {
        let fallback = cfg.fallback_focus.clone();
        window.defer(cx, move |window, cx| {
            focus_return.restore(own_focused, close, fallback.as_ref(), window, cx);
        });
    }
    match wait {
        Some(_) => schedule(state, wait, window, cx),
        None => {
            let generation = state.read(cx).presence.generation();
            settle(&state.downgrade(), generation, window, cx);
        }
    }
}

#[derive(Clone)]
struct Outside {
    ui: Entity<WindowUi>,
    layer: LayerId,
    closer: Option<OnClose>,
    pressed: Rc<Cell<bool>>,
    full_press: bool,
    offset: Point<Pixels>,
}

impl Outside {
    fn wire(self, el: Stateful<Div>) -> Stateful<Div> {
        let up = self.clone();
        el.on_mouse_down_out(move |event, window, cx| {
            self.down(event.button, event.position, window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |event, window, cx| {
            up.up(event.position, window, cx)
        })
    }

    fn down(&self, button: MouseButton, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let at = at + self.offset;
        let closes = button == MouseButton::Left
            && (self.ui).update(cx, |ui, _| ui.layers().press_closes(self.layer, at));
        if self.full_press {
            self.pressed.set(closes);
            return;
        }
        if let (true, Some(closer)) = (closes, self.closer.as_ref()) {
            closer(Close::new(Why::PressOutside, By::Pointer), window, cx);
        }
    }

    fn up(&self, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        if !self.pressed.replace(false) {
            return;
        }
        let at = at + self.offset;
        let inside = (self.ui).update(cx, |ui, _| ui.layers().inside_or_above(self.layer, at));
        if let (false, Some(closer)) = (inside, self.closer.as_ref()) {
            closer(Close::new(Why::PressOutside, By::Pointer), window, cx);
        }
    }
}

fn outside(cfg: &LayerConfig, state: &LayerState, offset: Point<Pixels>) -> Option<Outside> {
    Some(Outside {
        ui: state.ui.clone()?,
        layer: state.spec.as_ref()?.layer,
        closer: state.closer.clone(),
        pressed: state.pressed.clone(),
        full_press: cfg.modal,
        offset,
    })
}

fn surface_content(cfg: &LayerConfig, state: &LayerState) -> Option<OverlayContent> {
    let presses = outside(cfg, state, state.offset)?;
    let scope = state.scope.clone();
    let settling = state.settling.clone();
    let trap = cfg.focus == FocusPolicy::Trap;
    let pressed = state.pressed.clone();
    let role = cfg.role;
    let surface_id = part_id(&cfg.id, "surface");
    let user = cfg.content.clone();
    let style = cfg.surface.clone();
    let focus_due = state.focus_due.clone();
    let initial = cfg.initial_focus.clone();
    Some(Rc::new(
        move |ocx: &OverlayCx, window: &mut Window, cx: &mut App| {
            let ocx = OverlayCx {
                settling: settling.clone(),
                ..ocx.clone()
            };
            let body = user.as_ref().map(|user| user(&ocx, window, cx));
            let mut el = node(surface_id.clone(), role).children(body);
            if let Some(style) = &style {
                el = style(el, window, cx);
            }
            let (inside_down, inside_up) = (pressed.clone(), pressed.clone());
            let el = (presses.clone().wire(el))
                .capture_any_mouse_down(move |_, _, _| inside_down.set(false))
                .capture_any_mouse_up(move |_, _, _| inside_up.set(false));
            if focus_due.replace(false) {
                let (scope, initial) = (scope.clone(), initial.clone());
                window.defer(cx, move |window, cx| match initial {
                    Some(handle) => window.focus(&handle, cx),
                    None => scope.focus_first(window, cx),
                });
            }
            scope.wrap(trap, el).into_any_element()
        },
    ))
}

fn owner_presses(cfg: &LayerConfig, state: &LayerState) -> Option<AnyElement> {
    let presses = outside(cfg, state, Point::default())?;
    let sentinel = div()
        .id(part_id(&cfg.id, "owner-presses"))
        .absolute()
        .size_0();
    Some(presses.wire(sentinel).into_any_element())
}

fn frame(
    state: &Entity<LayerState>,
    cfg: &LayerConfig,
    now: Instant,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let s = state.read(cx);
    if !s.presence.mounted() {
        return Empty.into_any_element();
    }
    let windowed = (s.surface.as_ref()).is_some_and(|surface| surface.window().is_some());
    let still = windowed && s.presence.open();
    let raw = s.presence.progress(now);
    let progress = match still {
        true => 1.,
        false => motion::eased(motion::SMALL_EASE, raw),
    };
    let moving = s.presence.moving() && !still;
    let (Some(spec), Some(content)) = (s.spec.clone(), surface_content(cfg, s)) else {
        return Empty.into_any_element();
    };
    let sentinel = windowed.then(|| owner_presses(cfg, s)).flatten();
    let (bounds, placed, ui) = (s.bounds.clone(), s.placed.clone(), s.ui.clone());
    let close = s.closer.clone();
    if moving {
        window.request_animation_frame();
    }
    let depth = ui.map_or(0, |ui| ui.update(cx, |ui, _| ui.layers().depth(spec.layer)));
    let closer = Closer::from_rc(close.unwrap_or_else(|| Rc::new(|_, _, _| {})));
    let mut surface = state.update(cx, |s, _| s.surface.take());
    let element = surface.as_mut().and_then(|surface| {
        surface.frame(
            OverlayFrame {
                spec: &spec,
                content: &content,
                progress,
                bounds: &bounds,
                placed: &placed,
                close: &closer,
                depth,
            },
            window,
            cx,
        )
    });
    state.update(cx, |s, _| {
        if s.surface.is_none() {
            s.surface = surface;
        }
    });
    match sentinel {
        Some(sentinel) => sentinel_with(sentinel, element),
        None => element.unwrap_or_else(|| Empty.into_any_element()),
    }
}

fn sentinel_with(sentinel: AnyElement, element: Option<AnyElement>) -> AnyElement {
    div()
        .absolute()
        .size_0()
        .child(sentinel)
        .children(element)
        .into_any_element()
}

pub(crate) fn drive(cfg: LayerConfig, window: &mut Window, cx: &mut App) -> AnyElement {
    let (enter, exit) = (cfg.enter, cfg.exit);
    let state = keyed_when(
        &cfg.id,
        "layer",
        cfg.open,
        |s: &LayerState, _| s.presence.mounted() || !s.idle(),
        window,
        cx,
        move |_, cx| {
            cx.on_release(LayerState::release).detach();
            LayerState::new(enter, exit, cx)
        },
    );
    let Some(state) = state else {
        return Empty.into_any_element();
    };
    let now = motion::now(cx);
    let on_close = cfg.on_close.clone();
    let on_open_change_complete = cfg.on_open_change_complete.clone();
    let was_open = state.update(cx, |s, _| {
        s.on_close = on_close;
        s.on_open_change_complete = on_open_change_complete;
        s.presence.open()
    });
    match (cfg.open, was_open) {
        (true, false) => opened(&state, &cfg, now, window, cx),
        (false, true) => closed(&state, &cfg, now, window, cx),
        (true, true) => state.update(cx, |s, _| s.requested = None),
        (false, false) => {}
    }
    frame(&state, &cfg, now, window, cx)
}

#[derive(IntoElement)]
pub struct Popup {
    layer: LayerConfig,
}

impl Popup {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            layer: LayerConfig::new(id.into(), OverlayKind::Popup),
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.layer.open = open;
        self
    }

    pub fn kind(mut self, kind: OverlayKind) -> Self {
        self.layer.kind = kind;
        self
    }

    pub fn anchor(mut self, anchor: AnchorSource) -> Self {
        self.layer.anchor = anchor;
        self
    }

    pub fn options(mut self, o: PopperOptions) -> Self {
        self.layer.options = o;
        self
    }

    pub fn dismiss_on(mut self, d: DismissOn) -> Self {
        self.layer.dismiss_on = d;
        self
    }

    pub fn modal(mut self, modal: bool) -> Self {
        self.layer.modal = modal;
        self
    }

    pub fn backdrop(mut self, backdrop: Backdrop) -> Self {
        self.layer.backdrop = Some(backdrop);
        self
    }

    pub fn focus(mut self, policy: FocusPolicy) -> Self {
        self.layer.focus = policy;
        self
    }

    pub fn initial_focus(mut self, handle: &FocusHandle) -> Self {
        self.layer.initial_focus = Some(handle.clone());
        self
    }

    pub fn fallback_focus(mut self, handle: &FocusHandle) -> Self {
        self.layer.fallback_focus = Some(handle.clone());
        self
    }

    pub fn return_focus(mut self, give: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.layer.return_focus = Some(Rc::new(give));
        self
    }

    pub fn also_inside(mut self, anchor: AnchorHandle) -> Self {
        self.layer.also_inside.push(anchor);
        self
    }

    pub fn motion(mut self, enter: Duration, exit: Duration) -> Self {
        self.layer.enter = enter;
        self.layer.exit = exit;
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.layer.role = role;
        self
    }

    pub fn surface(
        mut self,
        f: impl Fn(Stateful<Div>, &mut Window, &mut App) -> Stateful<Div> + 'static,
    ) -> Self {
        self.layer.surface = Some(Rc::new(f));
        self
    }

    pub fn content(
        mut self,
        f: impl Fn(&OverlayCx, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.layer.content = Some(Rc::new(f));
        self
    }

    pub fn on_close(mut self, f: impl Fn(&Close, &mut Window, &mut App) + 'static) -> Self {
        self.layer.on_close = Some(Rc::new(f));
        self
    }

    pub fn on_open_change_complete(
        mut self,
        f: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.layer.on_open_change_complete = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Popup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        drive(self.layer, window, cx)
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use gpui::{AnyElement, App, IntoElement, Role, Styled, VisualTestContext, Window, px};

    use crate::foundation::a11y::node;
    use crate::foundation::dismiss::Close;
    use crate::foundation::overlay::OverlayCx;
    use crate::test_support::redraw;

    #[derive(Clone, Default)]
    pub struct Switch {
        open: Rc<Cell<bool>>,
        log: Rc<RefCell<Vec<Close>>>,
    }

    impl Switch {
        pub fn get(&self) -> bool {
            self.open.get()
        }

        pub fn set(&self, cx: &mut VisualTestContext, open: bool) {
            self.open.set(open);
            redraw(cx);
        }

        pub fn closes(&self) -> Vec<Close> {
            self.log.borrow().clone()
        }

        pub fn closer(&self) -> impl Fn(&Close, &mut Window, &mut App) + 'static {
            let (open, log) = (self.open.clone(), self.log.clone());
            move |close, window, _| {
                open.set(false);
                log.borrow_mut().push(*close);
                window.refresh();
            }
        }
    }

    pub fn item(
        id: &'static str,
    ) -> impl Fn(&OverlayCx, &mut Window, &mut App) -> AnyElement + 'static {
        move |_, _, _| node(id, Role::Button).size(px(30.)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        EntityId, FocusHandle, InteractiveElement, Modifiers, ParentElement, Styled,
        TestAppContext, VisualTestContext, div, point, px,
    };

    use super::fixtures::{Switch, item};
    use super::*;
    use crate::foundation::probe;
    use crate::test_support::{advance, focused_in, harness, keys, mark, mount, press};

    fn at(x: f32, y: f32) -> AnchorSource {
        AnchorSource::Point(point(px(x), px(y)))
    }

    fn popup(id: &'static str, switch: &Switch, anchor: AnchorSource) -> Popup {
        Popup::new(id)
            .open(switch.get())
            .anchor(anchor)
            .on_close(switch.closer())
            .content(item(match id {
                "outer" => "outer-item",
                "inner" => "inner-item",
                _ => "item",
            }))
    }

    fn compose(cx: &mut VisualTestContext, composing: bool) {
        cx.update(|window, cx| {
            WindowUi::of(window, cx).update(cx, |ui, _| {
                ui.set_composing(EntityId::from(7u64), composing)
            })
        });
    }

    fn two_layers(cx: &mut TestAppContext) -> (Switch, Switch, &mut VisualTestContext) {
        let (outer, inner) = (Switch::default(), Switch::default());
        let (o, i) = (outer.clone(), inner.clone());
        let cx = harness(cx, move |_, _| {
            div()
                .size_full()
                .child(popup("outer", &o, at(10., 10.)))
                .child(popup("inner", &i, at(300., 300.)))
        });
        outer.set(cx, true);
        inner.set(cx, true);
        (outer, inner, cx)
    }

    #[gpui::test]
    fn popup_content_paints_in_the_same_frame_it_opens(cx: &mut TestAppContext) {
        let open = Switch::default();
        let anchor = AnchorHandle::new();
        let (o, a) = (open.clone(), anchor.clone());
        let (view, cx) = mount(cx, move |_, _| {
            div()
                .size_full()
                .child(
                    div()
                        .absolute()
                        .left(px(100.))
                        .top(px(100.))
                        .size(px(40.))
                        .child(a.track()),
                )
                .child(
                    popup("pop", &o, AnchorSource::Element(a.clone()))
                        .focus(FocusPolicy::Stay)
                        .options(PopperOptions {
                            side_offset: px(4.),
                            ..PopperOptions::default()
                        }),
                )
        });
        assert!(probe::find("item").is_none());
        let before = cx.read(|cx| view.read(cx).renders().count());
        open.set(cx, true);
        assert_eq!(cx.read(|cx| view.read(cx).renders().count()), before + 1);
        let item = mark("item").bounds;
        assert_eq!(item.origin.x, px(100.));
        assert!(item.origin.y >= px(144.) - px(8.) && item.origin.y <= px(144.));
        assert!(mark("pop-surface").bounds.size.width > px(0.));
    }

    #[gpui::test]
    fn escape_closes_only_the_top_layer(cx: &mut TestAppContext) {
        let (outer, inner, cx) = two_layers(cx);
        keys(cx, "escape");
        assert!(outer.get());
        assert!(!inner.get());
        assert_eq!(inner.closes(), [Close::new(Why::Escape, By::Keyboard)]);
        keys(cx, "escape");
        assert!(!outer.get());
        assert_eq!(outer.closes(), [Close::new(Why::Escape, By::Keyboard)]);
    }

    #[gpui::test]
    fn escape_while_an_input_composes_closes_nothing(cx: &mut TestAppContext) {
        let (outer, inner, cx) = two_layers(cx);
        compose(cx, true);
        keys(cx, "escape");
        assert!(outer.get() && inner.get());
        compose(cx, false);
        keys(cx, "escape");
        assert!(outer.get() && !inner.get());
    }

    #[gpui::test]
    fn a_press_inside_an_upper_layer_keeps_the_lower_layer_open(cx: &mut TestAppContext) {
        let (outer, inner, cx) = two_layers(cx);
        press(cx, "inner-item");
        assert!(outer.get() && inner.get());
        cx.simulate_click(point(px(700.), px(500.)), Modifiers::none());
        cx.run_until_parked();
        assert!(!outer.get() && !inner.get());
        let outside = Close::new(Why::PressOutside, By::Pointer);
        assert_eq!(
            (outer.closes(), inner.closes()),
            (vec![outside], vec![outside])
        );
    }

    #[gpui::test]
    fn a_press_on_the_anchor_does_not_count_as_outside(cx: &mut TestAppContext) {
        let open = Switch::default();
        let anchor = AnchorHandle::new();
        let (o, a) = (open.clone(), anchor.clone());
        let cx = harness(cx, move |_, _| {
            div()
                .size_full()
                .child(
                    node("trigger", Role::Button)
                        .absolute()
                        .left(px(100.))
                        .top(px(100.))
                        .size(px(40.))
                        .child(a.track()),
                )
                .child(popup("pop", &o, AnchorSource::Element(a.clone())))
        });
        open.set(cx, true);
        press(cx, "trigger");
        assert!(open.get());
        assert!(open.closes().is_empty());
    }

    fn focus_fixture(
        cx: &mut TestAppContext,
    ) -> (
        Switch,
        FocusHandle,
        FocusHandle,
        FocusHandle,
        &mut VisualTestContext,
    ) {
        let open = Switch::default();
        let (opener, inside, fallback) = cx.update(|cx| {
            (
                cx.focus_handle().tab_stop(true),
                cx.focus_handle().tab_stop(true),
                cx.focus_handle(),
            )
        });
        let (o, op, ins, fb) = (
            open.clone(),
            opener.clone(),
            inside.clone(),
            fallback.clone(),
        );
        let cx = harness(cx, move |_, _| {
            let ins = ins.clone();
            div()
                .size_full()
                .track_focus(&fb)
                .child(node("opener", Role::Button).track_focus(&op).size(px(30.)))
                .child(
                    Popup::new("pop")
                        .open(o.get())
                        .anchor(at(200., 200.))
                        .fallback_focus(&fb)
                        .on_close(o.closer())
                        .content(move |_, _, _| {
                            node("inside", Role::Button)
                                .track_focus(&ins)
                                .size(px(30.))
                                .into_any_element()
                        }),
                )
        });
        (open, opener, inside, fallback, cx)
    }

    #[gpui::test]
    fn focus_returns_to_the_opener_after_escape(cx: &mut TestAppContext) {
        let (open, opener, inside, _, cx) = focus_fixture(cx);
        cx.update(|window, cx| opener.focus(window, cx));
        open.set(cx, true);
        assert!(focused_in(cx, &inside));
        keys(cx, "escape");
        assert!(focused_in(cx, &opener));
    }

    #[gpui::test]
    fn a_press_outside_leaves_focus_on_what_the_press_focused(cx: &mut TestAppContext) {
        let (open, opener, inside, fallback, cx) = focus_fixture(cx);
        cx.update(|window, cx| opener.focus(window, cx));
        open.set(cx, true);
        assert!(focused_in(cx, &inside));
        cx.simulate_click(point(px(700.), px(500.)), Modifiers::none());
        cx.run_until_parked();
        assert!(!open.get());
        assert!(focused_in(cx, &fallback));
    }

    #[gpui::test]
    fn a_window_blur_close_sends_focus_to_the_fallback(cx: &mut TestAppContext) {
        let (open, opener, inside, fallback, cx) = focus_fixture(cx);
        cx.update(|window, cx| opener.focus(window, cx));
        open.set(cx, true);
        assert!(focused_in(cx, &inside));
        cx.update(|window, cx| {
            let ui = WindowUi::of(window, cx);
            let layer = ui.update(cx, |ui, _| ui.layers().top()).expect("a layer");
            let close = ui
                .update(cx, |ui, _| ui.layers().closer(layer))
                .expect("a closer");
            close(Close::new(Why::WindowLeft, By::Pointer), window, cx);
        });
        cx.run_until_parked();
        assert!(!open.get());
        assert!(focused_in(cx, &fallback));
    }

    #[gpui::test]
    fn window_blur_closes_a_menu_layer_only(cx: &mut TestAppContext) {
        let (menu, popover) = (Switch::default(), Switch::default());
        let (m, p) = (menu.clone(), popover.clone());
        let cx = harness(cx, move |_, _| {
            div()
                .size_full()
                .child(popup("menu", &m, at(10., 10.)).dismiss_on(DismissOn::MENU))
                .child(popup("popover", &p, at(300., 300.)).focus(FocusPolicy::Stay))
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        menu.set(cx, true);
        popover.set(cx, true);
        assert!(menu.get());
        cx.deactivate_window();
        cx.run_until_parked();
        assert!(!menu.get());
        assert!(popover.get());
        assert_eq!(menu.closes(), [Close::new(Why::WindowLeft, By::Pointer)]);
    }

    #[gpui::test]
    fn an_open_popup_settles_without_idle_renders(cx: &mut TestAppContext) {
        let open = Switch::default();
        let o = open.clone();
        let (view, cx) = mount(cx, move |_, _| popup("pop", &o, at(10., 10.)));
        open.set(cx, true);
        advance(cx, 1_000);
        let settled = cx.read(|cx| view.read(cx).renders().count());
        advance(cx, 60_000);
        assert_eq!(cx.read(|cx| view.read(cx).renders().count()), settled);
        open.set(cx, false);
        advance(cx, 1_000);
        assert!(probe::find("item").is_none());
        let closed = cx.read(|cx| view.read(cx).renders().count());
        advance(cx, 60_000);
        assert_eq!(cx.read(|cx| view.read(cx).renders().count()), closed);
    }

    #[gpui::test]
    fn closing_without_motion_unmounts_in_the_same_frame(cx: &mut TestAppContext) {
        let open = Switch::default();
        let o = open.clone();
        let cx = harness(cx, move |_, _| {
            popup("pop", &o, at(10., 10.)).motion(Duration::ZERO, Duration::ZERO)
        });
        open.set(cx, true);
        assert!(probe::find("item").is_some());
        open.set(cx, false);
        assert!(probe::find("item").is_none());
        assert!(cx.update(|window, cx| {
            WindowUi::of(window, cx).update(cx, |ui, _| ui.layers().is_empty())
        }));
    }
}
