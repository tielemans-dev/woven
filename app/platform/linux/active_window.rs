use std::{cell::RefCell, ffi::c_void, os::fd::AsRawFd as _, rc::Rc};

use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        xproto::{self, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask},
    },
    rust_connection::RustConnection,
};

use crate::{WINDOWS, frames, platform};

struct Watch {
    connection: RustConnection,
    root: xproto::Window,
    active: xproto::Atom,
}

thread_local! {
    static CHANGED: RefCell<Option<extern "C" fn(*mut c_void, bool)>> = const { RefCell::new(None) };
    static WATCH: RefCell<Option<Rc<Watch>>> = const { RefCell::new(None) };
    static TOLD: RefCell<Vec<(*mut c_void, bool)>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn host_watch_window_main(changed: extern "C" fn(*mut c_void, bool)) {
    CHANGED.set(Some(changed));
    if frames::on_x11() == Some(true) && WATCH.with_borrow(Option::is_none) {
        WATCH.set(watch().map(Rc::new));
        if let Some(watch) = WATCH.with_borrow(Clone::clone) {
            let fd = watch.connection.stream().as_raw_fd();
            extern "C" fn ready() {
                pump();
            }
            unsafe { platform::host_watch_fd(fd, ready) };
        }
    }
    tell_all();
}

pub(crate) fn window_opened() {
    tell_all();
}

pub(crate) fn wayland_active(ui_view: *mut c_void, active: bool) {
    tell(ui_view, active);
}

fn watch() -> Option<Watch> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots[screen].root;
    let active = connection
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let events = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    connection
        .change_window_attributes(root, &events)
        .ok()?
        .check()
        .ok()?;
    Some(Watch {
        connection,
        root,
        active,
    })
}

fn pump() {
    let Some(watch) = WATCH.with_borrow(Clone::clone) else {
        return;
    };
    loop {
        let mut changed = false;
        while let Ok(Some(event)) = watch.connection.poll_for_event() {
            if let Event::PropertyNotify(notify) = event {
                changed |= notify.window == watch.root && notify.atom == watch.active;
            }
        }
        if !changed {
            return;
        }
        tell_all();
    }
}

fn window_in(watch: &Watch, window: xproto::Window, property: xproto::Atom) -> Option<u32> {
    let reply = watch
        .connection
        .get_property(false, window, property, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    reply.value32()?.next().filter(|&window| window != 0)
}

fn is_active(watch: &Watch, ui_view: *mut c_void, active: Option<u32>) -> bool {
    let Some(active) = active else {
        return false;
    };
    let transient_for = window_in(watch, active, AtomEnum::WM_TRANSIENT_FOR.into());
    parent_of(watch, ui_view)
        .is_some_and(|parent| parent == active || Some(parent) == transient_for)
}

fn parent_of(watch: &Watch, ui_view: *mut c_void) -> Option<u32> {
    watch
        .connection
        .query_tree(ui_view as usize as u32)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|tree| tree.parent)
}

pub(crate) fn is_key(ui_view: *mut c_void) -> bool {
    if frames::on_x11() == Some(true) {
        return WATCH.with_borrow(|watch| {
            watch.as_ref().is_some_and(|watch| {
                window_in(watch, watch.root, watch.active)
                    .is_some_and(|id| parent_of(watch, ui_view) == Some(id))
            })
        });
    }
    TOLD.with_borrow(|known| known.contains(&(ui_view, true))) && crate::needs_you::app_active()
}

fn popup_has_focus(watch: &Watch) -> bool {
    let focus = watch
        .connection
        .get_input_focus()
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| reply.focus)
        .filter(|&focus| focus > 1);
    focus
        .and_then(|focus| watch.connection.get_window_attributes(focus).ok())
        .and_then(|cookie| cookie.reply().ok())
        .is_some_and(|attributes| attributes.override_redirect)
}

fn tell_all() {
    let Some(watch) = WATCH.with_borrow(Clone::clone) else {
        return;
    };
    let views: Vec<*mut c_void> = WINDOWS.with(|windows| {
        windows
            .try_borrow()
            .map(|windows| windows.iter().map(|w| w.ui_view).collect())
            .unwrap_or_default()
    });
    let active = window_in(&watch, watch.root, watch.active);
    if active.is_none() && popup_has_focus(&watch) {
        return;
    }
    for ui_view in views {
        tell(ui_view, is_active(&watch, ui_view, active));
    }
}

fn tell(ui_view: *mut c_void, main: bool) {
    let told = TOLD.with_borrow_mut(|told| {
        match told.iter_mut().find(|(each, _)| *each == ui_view) {
            Some((_, last)) if *last == main => return false,
            Some((_, last)) => *last = main,
            None => told.push((ui_view, main)),
        }
        true
    });
    if told && let Some(changed) = CHANGED.with_borrow(|changed| *changed) {
        changed(ui_view, main);
    }
}

pub(crate) fn forget_window(ui_view: *mut c_void) {
    TOLD.with_borrow_mut(|told| told.retain(|(each, _)| *each != ui_view));
}
