use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    rc::Rc,
};

use x11rb::{
    connection::Connection as _,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{self, ConnectionExt as _},
    },
    rust_connection::RustConnection,
};

use crate::{WINDOWS, bc};

const CASCADE: f64 = 22.;

thread_local! {
    static X: RefCell<Option<Rc<(RustConnection, xproto::Window)>>> = const { RefCell::new(None) };
    static ON_X11: Cell<Option<bool>> = const { Cell::new(None) };
    static SIZES: RefCell<Vec<(*mut c_void, [f64; 2])>> = const { RefCell::new(Vec::new()) };
}

fn server() -> Option<Rc<(RustConnection, xproto::Window)>> {
    X.with_borrow_mut(|x| {
        if x.is_none() {
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = connection.setup().roots[screen].root;
            *x = Some(Rc::new((connection, root)));
        }
        x.clone()
    })
}

fn window_of(ui_view: *mut c_void) -> Option<bc::bc_id> {
    WINDOWS.with(|windows| {
        let windows = windows.try_borrow().ok()?;
        windows.iter().find(|w| w.ui_view == ui_view).map(|w| w.id)
    })
}

fn wayland_size(id: bc::bc_id) -> Option<[f64; 2]> {
    let (mut width, mut height) = (0., 0.);
    let surface = unsafe { bc::bc_window_wayland_surface(id, &mut width, &mut height) };
    ON_X11.set(Some(surface.is_null()));
    (!surface.is_null()).then_some([width, height])
}

pub(crate) fn sized(ui_view: *mut c_void, size: [f64; 2]) {
    SIZES.with_borrow_mut(
        |sizes| match sizes.iter_mut().find(|(each, _)| *each == ui_view) {
            Some((_, kept)) => *kept = size,
            None => sizes.push((ui_view, size)),
        },
    );
}

pub(crate) fn size_of(ui_view: *mut c_void) -> Option<[f64; 2]> {
    SIZES.with_borrow(|sizes| {
        sizes
            .iter()
            .find(|(each, _)| *each == ui_view)
            .map(|(_, size)| *size)
    })
}

pub(crate) fn round_window(ui_view: *mut c_void) {
    if on_x11() != Some(true) {
        return;
    }
    let Some(id) = window_of(ui_view) else {
        return;
    };
    let floating = unsafe {
        !bc::bc_window_is_maximized(id)
            && !crate::bc_api::window_is_tiled().is_some_and(|tiled| tiled(id))
            && !bc::bc_window_is_full_screen(id)
    };
    let radius = match floating {
        true => browser::tokens::shell::WINDOW_RADIUS * unsafe { bc::bc_display_scale() } as f32,
        false => 0.,
    };
    let Some(x) = server() else {
        return;
    };
    let parent = (x.0.query_tree(ui_view as usize as u32).ok())
        .and_then(|cookie| cookie.reply().ok())
        .map(|tree| tree.parent);
    if let Some(parent) = parent {
        crate::corners::clip(parent, radius.round() as u16);
    }
}

pub(crate) fn forget_window(ui_view: *mut c_void) {
    SIZES.with_borrow_mut(|sizes| sizes.retain(|(each, _)| *each != ui_view));
}

pub(crate) fn on_x11() -> Option<bool> {
    if ON_X11.get().is_none() {
        if let Some(first) = WINDOWS.with(|w| w.try_borrow().ok()?.first().map(|w| w.id)) {
            wayland_size(first);
        }
    }
    ON_X11.get()
}

fn frame(ui_view: *mut c_void) -> Option<[f64; 4]> {
    if let Some([width, height]) = window_of(ui_view).and_then(wayland_size) {
        sized(ui_view, [width, height]);
        return Some([0., 0., width, height]);
    }
    if on_x11() == Some(false) {
        let size = SIZES.with_borrow(|sizes| {
            sizes
                .iter()
                .find(|(each, _)| *each == ui_view)
                .map(|&(_, size)| size)
        });
        return size.map(|[width, height]| [0., 0., width, height]);
    }
    (on_x11() == Some(true)).then_some(())?;
    let x = server()?;
    let (connection, root) = &*x;
    let window = connection
        .query_tree(ui_view as usize as u32)
        .ok()?
        .reply()
        .ok()?
        .parent;
    let geometry = connection.get_geometry(window).ok()?.reply().ok()?;
    let at = (connection.translate_coordinates(window, *root, 0, 0))
        .ok()?
        .reply()
        .ok()?;
    let scale = unsafe { bc::bc_display_scale() };
    let frame = [
        at.dst_x.into(),
        at.dst_y.into(),
        geometry.width.into(),
        geometry.height.into(),
    ];
    Some(frame.map(|n: f64| n / scale))
}

#[unsafe(no_mangle)]
pub extern "C" fn host_window_frame(
    ui_view: *mut c_void,
    x: *mut f64,
    y: *mut f64,
    width: *mut f64,
    height: *mut f64,
) -> bool {
    if let Some(id) = window_of(ui_view)
        && unsafe { bc::bc_window_is_maximized(id) || bc::bc_window_is_full_screen(id) }
    {
        return false;
    }
    let Some([left, top, wide, high]) = frame(ui_view) else {
        return false;
    };
    unsafe { (*x, *y, *width, *height) = (left, top, wide, high) };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn host_screens(frames: *mut f64, count: usize) -> usize {
    if on_x11() != Some(true) {
        return 0;
    }
    let Some(x) = server() else {
        return 0;
    };
    let (connection, root) = &*x;
    let mut screens: Vec<[f64; 4]> = (connection.randr_get_monitors(*root, true).ok())
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| {
            let mut monitors = reply.monitors;
            monitors.sort_by_key(|monitor| !monitor.primary);
            let frame = |m: &x11rb::protocol::randr::MonitorInfo| {
                [m.x.into(), m.y.into(), m.width.into(), m.height.into()]
            };
            monitors.iter().map(frame).collect()
        })
        .unwrap_or_default();
    if screens.is_empty() {
        let Some(geometry) = (connection.get_geometry(*root).ok()).and_then(|c| c.reply().ok())
        else {
            return 0;
        };
        screens.push([0., 0., geometry.width.into(), geometry.height.into()]);
    }
    let scale = unsafe { bc::bc_display_scale() };
    for (i, screen) in screens.iter().take(count).enumerate() {
        for (j, n) in screen.iter().enumerate() {
            unsafe { *frames.add(i * 4 + j) = n / scale };
        }
    }
    screens.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn host_cascaded(
    ui_view: *mut c_void,
    x: *mut f64,
    y: *mut f64,
    width: *mut f64,
    height: *mut f64,
) {
    let Some([left, top, wide, high]) = frame(ui_view) else {
        return;
    };
    unsafe { (*x, *y, *width, *height) = (left + CASCADE, top + CASCADE, wide, high) };
}

#[unsafe(no_mangle)]
pub extern "C" fn host_show_window_behind(ui_view: *mut c_void, above_ui_view: *mut c_void) {
    put_under(ui_view, above_ui_view);
}

fn put_under(ui_view: *mut c_void, above_ui_view: *mut c_void) -> Option<()> {
    (on_x11() == Some(true)).then_some(())?;
    let x = server()?;
    let (connection, root) = &*x;
    let window = |view: *mut c_void| {
        Some(
            connection
                .query_tree(view as usize as u32)
                .ok()?
                .reply()
                .ok()?
                .parent,
        )
    };
    let (window, above) = (window(ui_view)?, window(above_ui_view)?);
    let restack = connection
        .intern_atom(false, b"_NET_RESTACK_WINDOW")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let below = u32::from(xproto::StackMode::BELOW);
    let message = xproto::ClientMessageEvent::new(32, window, restack, [2, above, below, 0, 0]);
    let mask = xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, *root, mask, message).ok()?;
    connection.flush().ok()
}

pub(crate) fn stays_on_top() -> bool {
    on_x11() == Some(true)
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_window_on_top(ui_view: *mut c_void, on: bool) {
    if !stays_on_top() {
        return;
    }
    let Some(x) = server() else {
        return;
    };
    let (connection, root) = &*x;
    let Some(window) = (connection.query_tree(ui_view as usize as u32).ok())
        .and_then(|cookie| cookie.reply().ok())
        .map(|tree| tree.parent)
    else {
        return;
    };
    let atom = |name: &str| {
        (connection.intern_atom(false, name.as_bytes()).ok())
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| reply.atom)
    };
    let (Some(state), Some(above)) = (atom("_NET_WM_STATE"), atom("_NET_WM_STATE_ABOVE")) else {
        return;
    };
    let event = xproto::ClientMessageEvent::new(32, window, state, [on as u32, above, 0, 1, 0]);
    let mask = xproto::EventMask::SUBSTRUCTURE_REDIRECT | xproto::EventMask::SUBSTRUCTURE_NOTIFY;
    if connection.send_event(false, *root, mask, event).is_ok() {
        let _ = connection.flush();
    }
}
