use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    os::fd::AsRawFd as _,
    rc::Rc,
};

use gpui::{
    App, AppContext as _, Bounds, Context, DispatchPhase, IntoElement, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollEvent, Styled as _,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    canvas, point, px, size,
};
use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        shape::{self, ConnectionExt as _},
        xproto::{
            self, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, KeyButMask,
            MapState, StackMode, WindowClass,
        },
    },
    rust_connection::RustConnection,
};

use browser::menu::{self, Pointer};

use crate::{bc, overlays, platform};

const MOVED: i32 = 0;
const PRESSED: i32 = 1;
const RIGHT_PRESSED: i32 = 2;
const SCROLLED: i32 = 4;

type PointerFn = extern "C" fn(i32, f64, f64) -> bool;

#[derive(Clone, Copy)]
struct Shown {
    ui_view: *mut c_void,
    over: Option<(*mut c_void, Bounds<Pixels>)>,
    origin: Point<Pixels>,
}

struct Catcher;

thread_local! {
    static POINTER: Cell<Option<PointerFn>> = const { Cell::new(None) };
    static MENU_VIEW: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Shown>> = const { Cell::new(None) };
    static HELD: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    static SPARED: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    static CATCHER: Cell<Option<(WindowHandle<Catcher>, *mut c_void)>> = const { Cell::new(None) };
    static CATCHER_OVER: Cell<Option<*mut c_void>> = const { Cell::new(None) };
    static X: RefCell<Option<(Rc<RustConnection>, xproto::Window)>> = const { RefCell::new(None) };
    static X_CATCHERS: RefCell<Vec<xproto::Window>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn added(menu_view: *mut c_void, pointer: PointerFn) {
    POINTER.set(Some(pointer));
    MENU_VIEW.set(Some(menu_view));
    if crate::WAYLAND.get() {
        crate::update_app_later(move |cx| open_catcher(menu_view, cx));
    }
}

pub(crate) fn show(
    ui_view: *mut c_void,
    over: Option<(*mut c_void, Bounds<Pixels>)>,
    origin: Point<Pixels>,
) {
    let shown = Shown {
        ui_view,
        over,
        origin,
    };
    if SHOWN.replace(Some(shown)).is_some() {
        return;
    }
    SPARED.set(None);
    match crate::WAYLAND.get() {
        true => show_catcher(ui_view),
        false => catch_on_x11(ui_view),
    }
}

pub(crate) fn hide() {
    if SHOWN.take().is_none() {
        return;
    }
    let held = HELD.get().is_some()
        && match crate::WAYLAND.get() {
            true => gpui_linux::pointer_pressed(),
            false => button_down_on_x11(),
        };
    if !held {
        let_go_of_catchers();
    }
}

pub(crate) fn holds_over(view: *mut c_void) -> bool {
    if SPARED.get() == Some(view) {
        SPARED.set(None);
        return true;
    }
    HELD.get() == Some(view)
}

pub(crate) fn pressed_elsewhere() {
    SPARED.set(None);
}

pub(crate) fn forget_window() {
    if SHOWN.get().is_none() {
        let_go_of_catchers();
    }
}

fn let_go_of_catchers() {
    HELD.set(None);
    if let Some((_, view)) = CATCHER.get()
        && CATCHER_OVER.take().is_some()
    {
        gpui_linux::hide_overlay(view, || {});
    }
    let catchers = X_CATCHERS.take();
    if let (false, Some((x, _))) = (catchers.is_empty(), X.with_borrow(Clone::clone)) {
        for catcher in catchers {
            x.destroy_window(catcher).ok();
        }
        x.flush().ok();
    }
}

fn released() {
    HELD.set(None);
    if SHOWN.get().is_none() {
        let_go_of_catchers();
    }
}

fn pressed_outside(shown: Shown) {
    HELD.set(Some(shown.over.map_or(shown.ui_view, |(over, _)| over)));
    SPARED.set(shown.over.map(|(over, _)| over));
}

impl Render for Catcher {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            |_, _, window, _| {
                window.on_mouse_event(|event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        caught(event.button, event.position, cx);
                    }
                });
                window.on_mouse_event(|_: &MouseUpEvent, phase, _, _| {
                    if phase == DispatchPhase::Bubble {
                        released();
                    }
                });
                window.on_mouse_event(|_: &MouseExitEvent, phase, _, _| {
                    if phase == DispatchPhase::Bubble {
                        released();
                    }
                });
                window.on_mouse_event(|event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        to_menu(Pointer::Moved, event.position, cx);
                    }
                });
                window.on_mouse_event(|event: &ScrollEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        to_menu(Pointer::Scrolled, event.position, cx);
                    }
                });
            },
        )
        .size_full()
    }
}

fn to_menu(event: Pointer, at: Point<Pixels>, cx: &mut App) -> bool {
    SHOWN
        .get()
        .is_some_and(|shown| menu::pointer(event, at - shown.origin, cx))
}

fn caught(button: MouseButton, at: Point<Pixels>, cx: &mut App) {
    let Some(shown) = SHOWN.get() else {
        return;
    };
    pressed_outside(shown);
    let event = match button {
        MouseButton::Right => Pointer::RightPressed,
        _ => Pointer::Pressed,
    };
    if !to_menu(event, at, cx) && event == Pointer::RightPressed {
        press_right_under(shown, at, cx);
    }
}

fn press_right_under(shown: Shown, at: Point<Pixels>, cx: &mut App) {
    let (view, at) = match shown.over {
        Some((over, bounds)) if bounds.contains(&at) => (over, at - bounds.origin),
        _ => (shown.ui_view, at),
    };
    crate::hosts::press_right_under(view, at, cx);
}

fn open_catcher(menu_view: *mut c_void, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(1.), px(1.)),
        ))),
        kind: WindowKind::Floating,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let Ok(window) = cx.open_window(options, |_, cx| cx.new(|_| Catcher)) else {
        browser::log!("browser: couldn't open the window that takes presses outside a menu");
        return;
    };
    let Ok(view) = window.update(cx, |_, window, _| crate::ns_view(window)) else {
        return;
    };
    gpui_linux::set_overlay_under(view, menu_view);
    CATCHER.set(Some((window, view)));
    if let Some(shown) = SHOWN.get() {
        show_catcher(shown.ui_view);
    }
}

fn ignore_left(_: *mut c_void) {}

fn show_catcher(ui_view: *mut c_void) {
    let Some((_, view)) = CATCHER.get() else {
        return;
    };
    if CATCHER_OVER.get().is_some_and(|over| over != ui_view) {
        gpui_linux::hide_overlay(view, || {});
    }
    CATCHER_OVER.set(Some(ui_view));
    let content = gpui_linux::embedder_size(ui_view).unwrap_or_default();
    let bounds = Bounds::new(point(px(0.), px(0.)), content);
    crate::overlays::show_over(view, ui_view, bounds, px(0.), false, ignore_left);
}

fn connection() -> Option<(Rc<RustConnection>, xproto::Window)> {
    if X.with_borrow(Option::is_none) {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let fd = connection.stream().as_raw_fd();
        X.set(Some((Rc::new(connection), root)));
        extern "C" fn ready() {
            pump();
        }
        unsafe { platform::host_watch_fd(fd, ready) };
    }
    X.with_borrow(Clone::clone)
}

fn parent(x: &RustConnection, window: xproto::Window) -> Option<xproto::Window> {
    let tree = x.query_tree(window).ok()?.reply().ok()?;
    (tree.parent != tree.root && tree.parent != x11rb::NONE).then_some(tree.parent)
}

fn top_level(x: &RustConnection, mut window: xproto::Window) -> xproto::Window {
    while let Some(up) = parent(x, window) {
        window = up;
    }
    window
}

fn catch_on_x11(ui_view: *mut c_void) {
    let Some((x, root)) = connection() else {
        return;
    };
    let client = |window: xproto::Window| window & !x.setup().resource_id_mask;
    let ui_view = ui_view as usize as xproto::Window;
    let ours: Vec<_> = [Some(ui_view), parent(&x, ui_view)]
        .into_iter()
        .flatten()
        .map(client)
        .collect();
    let menu = MENU_VIEW
        .get()
        .map(|view| top_level(&x, view as usize as xproto::Window));
    let own = x.setup().resource_id_base;
    let Some(tree) = (x.query_tree(root).ok()).and_then(|cookie| cookie.reply().ok()) else {
        return;
    };
    let tops: Vec<_> = (tree.children.iter())
        .filter(|&&top| Some(top) != menu && client(top) != own)
        .filter_map(|&top| Some((top, x.get_window_attributes(top).ok()?)))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|(top, attributes)| {
            let viewable = attributes.reply().ok()?.map_state == MapState::VIEWABLE;
            viewable.then_some(top)
        })
        .collect();
    let woven: Vec<_> = tops
        .into_iter()
        .filter_map(|top| {
            if ours.contains(&client(top)) {
                return Some(top);
            }
            let framed = x.query_tree(top).ok()?.reply().ok()?.children;
            framed
                .iter()
                .any(|&each| ours.contains(&client(each)))
                .then_some(top)
        })
        .collect();
    let mut catchers = Vec::new();
    for top in woven {
        let Some(at) = (x.get_geometry(top).ok()).and_then(|cookie| cookie.reply().ok()) else {
            continue;
        };
        let Ok(catcher) = x.generate_id() else {
            continue;
        };
        let hears = CreateWindowAux::new().override_redirect(1).event_mask(
            EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW,
        );
        let border = at.border_width * 2;
        let made = x.create_window(
            0,
            catcher,
            root,
            at.x,
            at.y,
            at.width + border,
            at.height + border,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &hears,
        );
        if made.is_err() {
            continue;
        }
        let above = ConfigureWindowAux::new()
            .sibling(top)
            .stack_mode(StackMode::ABOVE);
        x.configure_window(catcher, &above).ok();
        x.map_window(catcher).ok();
        catchers.push(catcher);
    }
    x.flush().ok();
    X_CATCHERS.set(catchers);
    extern "C" fn pump_queued() {
        pump();
    }
    overlays::later(pump_queued);
}

pub(crate) fn exclude_panels(panels: &[Bounds<Pixels>]) {
    let (Some((x, _)), Some(shown)) = (X.with_borrow(Clone::clone), SHOWN.get()) else {
        return;
    };
    let scale = unsafe { bc::bc_display_scale() } as f32;
    let physical = |value: Pixels| (f32::from(value) * scale).round();
    let areas: Vec<_> = panels
        .iter()
        .map(|panel| xproto::Rectangle {
            x: physical(shown.origin.x + panel.origin.x) as i16,
            y: physical(shown.origin.y + panel.origin.y) as i16,
            width: physical(panel.size.width) as u16,
            height: physical(panel.size.height) as u16,
        })
        .collect();
    let view = shown.ui_view as usize as xproto::Window;
    X_CATCHERS.with_borrow(|catchers| {
        for &catcher in catchers {
            x.shape_mask(shape::SO::SET, shape::SK::INPUT, catcher, 0, 0, x11rb::NONE)
                .ok();
            if !areas.is_empty()
                && let Some(at) = x
                    .translate_coordinates(view, catcher, 0, 0)
                    .ok()
                    .and_then(|c| c.reply().ok())
            {
                x.shape_rectangles(
                    shape::SO::SUBTRACT,
                    shape::SK::INPUT,
                    xproto::ClipOrdering::UNSORTED,
                    catcher,
                    at.dst_x,
                    at.dst_y,
                    &areas,
                )
                .ok();
            }
        }
    });
    x.flush().ok();
}

fn button_down_on_x11() -> bool {
    let Some((x, root)) = X.with_borrow(Clone::clone) else {
        return false;
    };
    let buttons = KeyButMask::BUTTON1
        | KeyButMask::BUTTON2
        | KeyButMask::BUTTON3
        | KeyButMask::BUTTON4
        | KeyButMask::BUTTON5;
    (x.query_pointer(root).ok())
        .and_then(|cookie| cookie.reply().ok())
        .is_some_and(|pointer| pointer.mask.intersects(buttons))
}

pub(crate) fn take_queued() {
    if !crate::WAYLAND.get() {
        pump();
    }
}

pub(crate) fn focus_moved_under() -> bool {
    if crate::WAYLAND.get() {
        return false;
    }
    let (Some((x, _)), Some(shown)) = (X.with_borrow(Clone::clone), SHOWN.get()) else {
        return false;
    };
    let Some(focus) = (x.get_input_focus().ok()).and_then(|cookie| cookie.reply().ok()) else {
        return false;
    };
    let as_window = |view: *mut c_void| view as usize as xproto::Window;
    let ui_view = as_window(shown.ui_view);
    let ours = [
        Some(ui_view),
        parent(&x, ui_view),
        shown.over.map(|(over, _)| as_window(over)),
        MENU_VIEW.get().map(as_window),
    ];
    let mut window = Some(focus.focus).filter(|&focus| focus > 1);
    let mut kept = false;
    while let Some(each) = window
        && !kept
    {
        kept = ours.contains(&Some(each)) || is_catcher(each);
        window = parent(&x, each);
    }
    extern "C" fn pump_queued() {
        pump();
    }
    overlays::later(pump_queued);
    kept
}

fn x11_kind(button: u8) -> i32 {
    match button {
        3 => RIGHT_PRESSED,
        4..=7 => SCROLLED,
        _ => PRESSED,
    }
}

fn is_catcher(window: xproto::Window) -> bool {
    X_CATCHERS.with_borrow(|catchers| catchers.contains(&window))
}

fn pump() {
    let Some((x, _)) = X.with_borrow(Clone::clone) else {
        return;
    };
    while let Ok(Some(event)) = x.poll_for_event() {
        match event {
            Event::ButtonPress(press) if is_catcher(press.event) => {
                let Some(shown) = SHOWN.get() else {
                    let_go_of_catchers();
                    continue;
                };
                let kind = x11_kind(press.detail);
                if kind != SCROLLED {
                    pressed_outside(shown);
                }
                let taken = to_menu_on_x11(&x, kind, press.root, press.root_x, press.root_y);
                if let (false, RIGHT_PRESSED) = (taken, kind)
                    && let Some(at) = in_ui_view(&x, shown, press.root, press.root_x, press.root_y)
                {
                    crate::update_app(|cx| press_right_under(shown, at, cx));
                }
            }
            Event::ButtonRelease(release) if !(4..=7).contains(&release.detail) => {
                if HELD.get().is_some() || SHOWN.get().is_none() {
                    released();
                }
            }
            Event::LeaveNotify(leave) if is_catcher(leave.event) && SHOWN.get().is_none() => {
                let_go_of_catchers();
            }
            Event::MotionNotify(motion) if is_catcher(motion.event) => {
                to_menu_on_x11(&x, MOVED, motion.root, motion.root_x, motion.root_y);
            }
            Event::Error(error) => {
                browser::log!(
                    "browser: the window that takes presses outside a menu failed: {:?}",
                    error.error_kind
                );
            }
            _ => {}
        }
    }
}

fn to_menu_on_x11(
    x: &RustConnection,
    kind: i32,
    root: xproto::Window,
    root_x: i16,
    root_y: i16,
) -> bool {
    let (Some(pointer), Some(shown)) = (POINTER.get(), SHOWN.get()) else {
        return false;
    };
    let Some(at) = in_ui_view(x, shown, root, root_x, root_y) else {
        return false;
    };
    let in_menu = at - shown.origin;
    pointer(kind, f64::from(in_menu.x), f64::from(in_menu.y))
}

fn in_ui_view(
    x: &RustConnection,
    shown: Shown,
    root: xproto::Window,
    root_x: i16,
    root_y: i16,
) -> Option<Point<Pixels>> {
    let at = (x.translate_coordinates(root, shown.ui_view as usize as u32, root_x, root_y))
        .ok()?
        .reply()
        .ok()?;
    let scale = unsafe { bc::bc_display_scale() } as f32;
    Some(point(
        px(f32::from(at.dst_x) / scale),
        px(f32::from(at.dst_y) / scale),
    ))
}
