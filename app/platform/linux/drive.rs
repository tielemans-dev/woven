use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
    ffi::{CString, c_int, c_uint, c_void},
    io::BufRead,
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use browser::log;
use gpui::{Keystroke, Menu, MenuItem, Modifiers, px};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            self, ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, EventMask,
            KeyButMask, KeyPressEvent, StackMode,
        },
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::{
    BrowserWindow, CX, MENUS, WINDOWS, bc, floats, link_preview_window, menu_window, overlays,
    panels, platform, popovers, reveal_window,
};

unsafe extern "C" {
    fn g_idle_add_full(
        priority: c_int,
        function: extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
        notify: *mut c_void,
    ) -> c_uint;
    fn g_timeout_add(
        interval: c_uint,
        function: extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
    ) -> c_uint;
}

const G_PRIORITY_LOW: c_int = 300;
const IDLE_WAIT: c_uint = 250;

static STARTED: AtomicU64 = AtomicU64::new(0);
static FINISHED: AtomicU64 = AtomicU64::new(0);

fn watch_stalls() {
    std::thread::spawn(|| {
        let (mut seen, mut since, mut said) = (0, 0, 0);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let started = STARTED.load(Ordering::Relaxed);
            if started == 0 || FINISHED.load(Ordering::Relaxed) >= started {
                continue;
            }
            if started != seen {
                (seen, since) = (started, 0);
            }
            since += 1;
            if since >= 10 && said != started {
                said = started;
                let main = std::process::id();
                let read = |what| {
                    std::fs::read_to_string(format!("/proc/self/task/{main}/{what}"))
                        .map(|text| text.trim().to_owned())
                        .unwrap_or_default()
                };
                let stat = read("stat");
                let state = stat
                    .rsplit(") ")
                    .next()
                    .and_then(|rest| rest.split(' ').next());
                log!(
                    "browser: drive {started} not done after 10 s, main thread {} in {}",
                    state.unwrap_or("?"),
                    read("wchan")
                );
            }
        }
    });
}

pub fn start() {
    crate::drive_wayland::start();
    watch_stalls();
    std::thread::spawn(|| {
        let mut number = 0;
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if number == 0 {
                crate::drive_wayland::await_first_focus();
            }
            number += 1;
            let n = number;
            idle(Box::new(move || {
                if n == 1 {
                    release_held_modifiers();
                }
                log!("browser: drive {n}: {line}");
                STARTED.store(n, Ordering::Relaxed);
                browser::drive_events::step_begin(n, &line);
                if let Some(text) = line.strip_prefix("title ").filter(|text| !text.is_empty()) {
                    await_key_title(n, text.to_owned(), 100);
                    return;
                }
                attempt(n, line, None);
            }));
        }
    });
}

fn attempt(n: u64, line: String, until: Option<Instant>) {
    RETRY_UNTIL.set(until);
    RUNNING.set(n);
    UNDONE.with_borrow_mut(|undone| undone.insert(n));
    let done = run(&line);
    RETRY_UNTIL.set(None);
    if !done {
        if let Some(until) = AGAIN.take() {
            after(10, Box::new(move || attempt(n, line, Some(until))));
            return;
        }
        if AFTER_DONE.take() {
            WAITING.with_borrow_mut(|waiting| waiting.push((n, line)));
            return;
        }
        log!("browser: drive {n}: can't do that");
        browser::drive_events::step_refused(n);
    }
    if let Some(rest) = LATER.take() {
        rest(Box::new(move || settle(n)));
        return;
    }
    let until = Instant::now() + Duration::from_secs(5);
    match (ACTIVATING.take(), RESIZING.take()) {
        (Some(window), _) => await_focus(n, window, until),
        (_, Some((gpui, width, height))) => await_size(n, gpui, (width, height), until),
        (None, None) => settle(n),
    }
}

pub(super) fn press_again(press: Box<dyn FnOnce() -> Option<()>>) {
    PRESS_AGAIN.set(Some(press));
}

pub(crate) fn page_key_answered() {
    let Some(press) = PRESS_AGAIN.take() else {
        return;
    };
    let pressed = press().is_some();
    sync();
    crate::drive_wayland::sync();
    log!(
        "browser: drive pressed again{}",
        if pressed { "" } else { ", but couldn't" }
    );
}

pub(super) fn again() -> bool {
    let until = RETRY_UNTIL
        .get()
        .unwrap_or_else(|| Instant::now() + Duration::from_secs(2));
    let trying = Instant::now() < until;
    if trying {
        AGAIN.set(Some(until));
    }
    trying
}

fn idle(task: Box<dyn FnOnce() + Send>) {
    type Slot = Mutex<Option<Box<dyn FnOnce() + Send>>>;
    extern "C" fn run(data: *mut c_void) -> c_int {
        // SAFETY: one of the two references `idle` leaked, each taken back once. The first to run
        // takes the task.
        let slot = unsafe { Arc::from_raw(data as *const Slot) };
        let task = slot.lock().ok().and_then(|mut task| task.take());
        if let Some(task) = task {
            task();
        }
        0
    }
    let slot: Arc<Slot> = Arc::new(Mutex::new(Some(task)));
    let free = Arc::into_raw(slot.clone()) as *mut c_void;
    let late = Arc::into_raw(slot) as *mut c_void;
    unsafe {
        g_idle_add_full(G_PRIORITY_LOW, run, free, std::ptr::null_mut());
        g_timeout_add(IDLE_WAIT, run, late);
    }
}

pub(super) fn go_on(rest: Box<dyn FnOnce(Box<dyn FnOnce()>)>) {
    LATER.set(Some(rest));
}

pub(super) fn after(ms: u32, task: Box<dyn FnOnce()>) {
    extern "C" fn run(data: *mut c_void) -> c_int {
        // SAFETY: the box `after` leaked, which runs once.
        let task = unsafe { Box::from_raw(data as *mut Box<dyn FnOnce()>) };
        task();
        0
    }
    unsafe { g_timeout_add(ms, run, Box::into_raw(Box::new(task)) as *mut c_void) };
}

fn settle(n: u64) {
    sync();
    crate::drive_wayland::sync();
    if drag_waits() || crate::drive_drags::waits() {
        after(10, Box::new(move || settle(n)));
        return;
    }
    if paste_waits() {
        after(100, Box::new(move || settle(n)));
        return;
    }
    gpui_linux::sync_display();
    idle(Box::new(move || {
        sync();
        crate::drive_wayland::sync();
        gpui_linux::sync_display();
        drawn(Box::new(move || {
            if let Some(browser) = driven() {
                watch_zoom(browser.window);
            }
            PRESS_AGAIN.take();
            let (key, focus, active) = keyboard();
            let marked = marked();
            let marked = marked.map_or("none".into(), |at| format!("{},{}", at.start, at.len()));
            log!(
                "browser: drive {n} done, key {key}, focus {focus}, active {}, marked {marked}",
                active as u8
            );
            browser::drive_events::step_done(n, key, focus, active, &marked);
            UNDONE.with_borrow_mut(|undone| undone.remove(&n));
            FINISHED.fetch_max(n, Ordering::Relaxed);
            let ready = WAITING.with_borrow_mut(|waiting| {
                let first = UNDONE.with_borrow(|undone| undone.first().copied());
                let (ready, still) = std::mem::take(waiting)
                    .into_iter()
                    .partition(|(m, _)| first.is_none_or(|first| first >= *m));
                *waiting = still;
                ready
            });
            for (m, line) in ready {
                attempt(m, line, None);
            }
        }));
    }));
}

pub(super) fn after_earlier_done() -> bool {
    let running = RUNNING.get();
    let waits = UNDONE.with_borrow(|undone| undone.first().is_some_and(|first| *first < running));
    if waits {
        AFTER_DONE.set(true);
    }
    waits
}

fn drawn(then: Box<dyn FnOnce()>) {
    let then = Rc::new(Cell::new(Some(then)));
    let finish = move || {
        if let Some(then) = then.take() {
            after(0, then);
        }
    };
    let handles: Vec<_> = WINDOWS.with_borrow(|windows| windows.iter().map(|w| w.handle).collect());
    let left = Rc::new(Cell::new(handles.len()));
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        for handle in handles {
            let (waiting, finish) = (left.clone(), finish.clone());
            let asked = cx.update(|cx| {
                handle.update(cx, |_, window, _| {
                    window.on_next_frame(move |_, _| {
                        waiting.set(waiting.get() - 1);
                        if waiting.get() == 0 {
                            finish();
                        }
                    })
                })
            });
            if asked.is_err() {
                left.set(left.get() - 1);
            }
        }
    }
    match left.get() {
        0 => finish(),
        _ => after(100, Box::new(finish)),
    }
}

thread_local! {
    static X: RefCell<Option<Rc<(RustConnection, xproto::Window)>>> = const { RefCell::new(None) };
    static MADE: RefCell<Vec<(bc::bc_id, xproto::Window)>> = const { RefCell::new(Vec::new()) };
    static DRIVEN: Cell<usize> = const { Cell::new(0) };
    static ACTIVATING: Cell<Option<xproto::Window>> = const { Cell::new(None) };
    static RESIZING: Cell<Option<(usize, f64, f64)>> = const { Cell::new(None) };
    static LATER: Cell<Option<Box<dyn FnOnce(Box<dyn FnOnce()>)>>> = const { Cell::new(None) };
    static RETRY_UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static AGAIN: Cell<Option<Instant>> = const { Cell::new(None) };
    static RUNNING: Cell<u64> = const { Cell::new(0) };
    static UNDONE: RefCell<BTreeSet<u64>> = const { RefCell::new(BTreeSet::new()) };
    static AFTER_DONE: Cell<bool> = const { Cell::new(false) };
    static WAITING: RefCell<Vec<(u64, String)>> = const { RefCell::new(Vec::new()) };
    static PRESS_AGAIN: Cell<Option<Box<dyn FnOnce() -> Option<()>>>> = const { Cell::new(None) };
    static PRESSED: Cell<Option<Target>> = const { Cell::new(None) };
    static MOVE_ASKED: Cell<bool> = const { Cell::new(false) };
    static WM_GRAB: Cell<WmGrab> = const { Cell::new(WmGrab::None) };
    static HANDLED: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    static PIP_HELD: Cell<Option<HeldPip>> = const { Cell::new(None) };
    static HOVERED: Cell<Option<Target>> = const { Cell::new(None) };
    static FLAGS: Cell<u16> = const { Cell::new(0) };
    static KEY_FLAGS: Cell<u16> = const { Cell::new(0) };
    static WALK: Cell<bool> = const { Cell::new(false) };
    static XTEST_MODIFIERS: Cell<u16> = const { Cell::new(0) };
    static XTEST_KEYS: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static XTEST: Cell<Option<bool>> = const { Cell::new(None) };
    static LAST_CLICK: Cell<Option<(std::time::Instant, Target, u8)>> = const { Cell::new(None) };
    static KEYMAP: RefCell<Option<(u8, usize, Vec<u32>)>> = const { RefCell::new(None) };
    static IME_ON: Cell<bool> = const { Cell::new(false) };
    static COMPOSITION: RefCell<Option<String>> = const { RefCell::new(None) };
    static KOREAN: Cell<bool> = const { Cell::new(false) };
    static SYLLABLE: Cell<Syllable> = const { Cell::new([None; 3]) };
}

fn server() -> Option<Rc<(RustConnection, xproto::Window)>> {
    let window = WINDOWS.with_borrow(|windows| windows.first().map(|w| w.id))?;
    let (mut width, mut height) = (0., 0.);
    let wayland = unsafe { bc::bc_window_wayland_surface(window, &mut width, &mut height) };
    wayland.is_null().then_some(())?;
    X.with_borrow_mut(|x| {
        if x.is_none() {
            let (connection, screen) = x11rb::connect(None).ok()?;
            let root = &connection.setup().roots[screen];
            let corner = (
                root.width_in_pixels as i16 - 1,
                root.height_in_pixels as i16 - 1,
            );
            let root = root.root;
            _ = connection.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, corner.0, corner.1);
            _ = connection.flush();
            *x = Some(Rc::new((connection, root)));
        }
        x.clone()
    })
}

pub(super) fn overlay_views() -> Vec<*mut c_void> {
    let mut views = overlays::shown();
    views.extend(popovers::shown());
    views.extend(panels::shown());
    views.extend(menu_window::shown());
    views.extend(reveal_window::shown());
    views.extend(floats::shown());
    views.extend(link_preview_window::shown());
    views
}

fn sync() {
    let Some(x) = server() else { return };
    let (connection, _) = &*x;
    _ = connection.get_input_focus().map(|cookie| cookie.reply());
    while let Ok(Some(event)) = connection.poll_for_event() {
        match event {
            Event::SelectionRequest(request) => serve_drag(&request),
            Event::SelectionNotify(notify) => pasted(&notify),
            Event::ClientMessage(message) if message.format == 32 => drag_answered(&message),
            Event::EnterNotify(crossing) => WM_GRAB.set(wm_grab_after(
                WM_GRAB.get(),
                false,
                crossing.mode,
                crossing.detail,
            )),
            Event::LeaveNotify(crossing) => WM_GRAB.set(wm_grab_after(
                WM_GRAB.get(),
                true,
                crossing.mode,
                crossing.detail,
            )),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum WmGrab {
    None,
    Taken,
    GivenBack,
}

fn wm_grab_after(
    now: WmGrab,
    leave: bool,
    mode: xproto::NotifyMode,
    detail: xproto::NotifyDetail,
) -> WmGrab {
    if detail == xproto::NotifyDetail::INFERIOR {
        return now;
    }
    match now {
        WmGrab::None if leave && mode != xproto::NotifyMode::UNGRAB => WmGrab::Taken,
        WmGrab::None if mode == xproto::NotifyMode::GRAB => WmGrab::Taken,
        WmGrab::Taken if !leave || mode == xproto::NotifyMode::UNGRAB => WmGrab::GivenBack,
        _ => now,
    }
}

pub(crate) fn window_move_asked() {
    MOVE_ASKED.set(true);
}

fn watch_crossings(window: xproto::Window) -> Option<()> {
    let x = server()?;
    let (connection, _) = &*x;
    let events = EventMask::ENTER_WINDOW | EventMask::LEAVE_WINDOW;
    let aux = ChangeWindowAttributesAux::new().event_mask(events);
    connection.change_window_attributes(window, &aux).ok()?;
    connection.flush().ok()
}

fn handled(then: Box<dyn FnOnce()>) {
    sync();
    gpui_linux::sync_display();
    HANDLED.set(Some(then));
    idle(Box::new(|| {
        sync();
        gpui_linux::sync_display();
        if let Some(then) = HANDLED.take() {
            drawn(then);
        }
    }));
}

fn release_after_move(to: Target, done: Box<dyn FnOnce()>) {
    handled(Box::new(move || {
        let asked = MOVE_ASKED.take();
        let until = Instant::now() + Duration::from_secs(5);
        let release = move || {
            if button(to, 1, false, button_mask(1)).is_none() {
                log!("browser: drive couldn't let go of the drag");
            }
            let until = Instant::now() + Duration::from_secs(5);
            await_wm_grab(asked, WmGrab::GivenBack, until, done);
        };
        await_wm_grab(asked, WmGrab::Taken, until, Box::new(release));
    }));
}

fn await_wm_grab(asked: bool, want: WmGrab, until: Instant, then: Box<dyn FnOnce()>) {
    sync();
    if !asked || WM_GRAB.get() == want {
        return then();
    }
    if Instant::now() >= until {
        let what = match want {
            WmGrab::GivenBack => "give the pointer back after the drag let go",
            _ => "take the pointer for the window move the app asked for",
        };
        log!("browser: drive waited 5 s for the window manager to {what}");
        return then();
    }
    after(
        10,
        Box::new(move || await_wm_grab(asked, want, until, then)),
    );
}

#[derive(Clone, Copy)]
struct Browser {
    id: bc::bc_id,
    window: xproto::Window,
    ui: xproto::Window,
    gpui: xproto::Window,
}

pub(crate) fn window_made(id: bc::bc_id, ui_view: *mut std::ffi::c_void) {
    match crate::drive_wayland::on() {
        true => crate::drive_wayland::window_made(id),
        false => MADE.with_borrow_mut(|made| made.push((id, ui_view as usize as u32))),
    }
}

fn browser(index: usize) -> Option<Browser> {
    let (id, ui) = MADE.with_borrow(|made| made.get(index).copied())?;
    let open = WINDOWS.with_borrow(|windows| {
        (windows.iter()).any(|w: &BrowserWindow| w.id == id && w.ui_view as usize as u32 == ui)
    });
    open.then_some(())?;
    let x = server()?;
    let (connection, _) = &*x;
    let tree = connection.query_tree(ui).ok()?.reply().ok()?;
    Some(Browser {
        id,
        window: tree.parent,
        ui,
        gpui: *tree.children.first()?,
    })
}

fn driven() -> Option<Browser> {
    browser(DRIVEN.get())
}

fn driven_id() -> Option<bc::bc_id> {
    match crate::drive_wayland::on() {
        true => crate::drive_wayland::driven_id(),
        false => driven().map(|browser| browser.id),
    }
}

pub(crate) fn view_shown(view: usize) -> bool {
    if crate::drive_wayland::on() {
        return !crate::overlays::hidden_overlay(view as *mut _);
    }
    let Some(x) = server() else {
        return false;
    };
    viewable(&x.0, view as xproto::Window)
}

fn viewable(connection: &RustConnection, window: xproto::Window) -> bool {
    connection
        .get_window_attributes(window)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|attributes| attributes.map_state == xproto::MapState::VIEWABLE)
}

fn client_in(connection: &RustConnection, top: xproto::Window) -> xproto::Window {
    let Some(state) = atom("WM_STATE") else {
        return top;
    };
    let managed = |window| {
        (connection.get_property(false, window, state, xproto::AtomEnum::ANY, 0, 0))
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|property| property.type_ != x11rb::NONE)
    };
    let mut level = vec![top];
    for _ in 0..3 {
        if let Some(&client) = level.iter().find(|&&window| managed(window)) {
            return client;
        }
        level = (level.into_iter())
            .filter_map(|window| connection.query_tree(window).ok()?.reply().ok())
            .flat_map(|tree| tree.children)
            .collect();
    }
    top
}

fn within(
    connection: &RustConnection,
    mut window: xproto::Window,
    ancestor: xproto::Window,
) -> bool {
    while window != x11rb::NONE {
        if window == ancestor {
            return true;
        }
        let Some(tree) = connection
            .query_tree(window)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return false;
        };
        if tree.parent == tree.root {
            return false;
        }
        window = tree.parent;
    }
    false
}

enum Keyboard {
    Overlay(xproto::Window),
    Browser(Browser, xproto::Window),
}

fn keyboard_window() -> Option<Keyboard> {
    let x = server()?;
    let (connection, _) = &*x;
    let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
    for view in overlay_views() {
        if within(connection, focus, view as usize as u32) {
            return Some(Keyboard::Overlay(focus));
        }
    }
    let count = MADE.with_borrow(Vec::len).max(1);
    (0..count + WINDOWS.with_borrow(Vec::len))
        .filter_map(browser)
        .find(|browser| within(connection, focus, browser.window))
        .map(|browser| Keyboard::Browser(browser, focus))
}

fn focused_own_window() -> Option<String> {
    let x = server()?;
    let (connection, _) = &*x;
    let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
    let cx = CX.with_borrow(Clone::clone)?;
    cx.update(|cx| {
        cx.windows().into_iter().find_map(|handle| {
            handle
                .update(cx, |_, window, _| {
                    let view = crate::ns_view(window) as usize as u32;
                    let size = window.bounds().size;
                    within(connection, focus, view).then(|| {
                        let [width, height] = [f32::from(size.width), f32::from(size.height)];
                        format!("GPUIWindow {width:.0}x{height:.0}")
                    })
                })
                .ok()
                .flatten()
        })
    })
}

fn insert(text: &str) -> Option<()> {
    let x = server()?;
    let (connection, _) = &*x;
    let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
    let cx = CX.with_borrow(Clone::clone)?;
    let typed = Keystroke {
        modifiers: Modifiers::default(),
        key: String::new(),
        key_char: Some(text.to_string()),
    };
    let in_ui = cx.update(|cx| {
        let handle = cx.windows().into_iter().find(|handle| {
            (handle.update(cx, |_, window, _| crate::ns_view(window) as usize as u32))
                .is_ok_and(|view| within(connection, focus, view))
        })?;
        let typed = handle.update(cx, |_, window, cx| window.dispatch_keystroke(typed, cx));
        Some(typed.is_ok_and(|typed| typed))
    });
    match in_ui {
        Some(typed) => typed.then_some(()),
        None => {
            matches!(keyboard_window(), Some(Keyboard::Browser(..))).then_some(())?;
            let kinds = [xproto::KEY_PRESS_EVENT, xproto::KEY_RELEASE_EVENT];
            text.chars()
                .try_for_each(|c| key_events(&c.to_string(), 0, &kinds))
        }
    }
}

fn keyboard() -> (&'static str, &'static str, bool) {
    if crate::drive_wayland::on() {
        return crate::drive_wayland::keyboard();
    }
    match keyboard_window() {
        Some(Keyboard::Overlay(_)) => ("GPUIPanel", "GPUIView", true),
        Some(Keyboard::Browser(browser, _)) => {
            if unsafe { bc::bc_window_keyboard_in_child(browser.id) } {
                return ("NativeWidgetMacNSWindow", "RenderWidgetHostViewCocoa", true);
            }
            match unsafe { bc::bc_window_keyboard_is_ui(browser.id) } {
                true => ("BrowserCoreNSWindow", "AccessKitSubclassOfGPUIView", true),
                false => ("BrowserCoreNSWindow", "RenderWidgetHostViewCocoa", true),
            }
        }
        None => ("none", "none", false),
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    window: xproto::Window,
    x: i16,
    y: i16,
    root_x: i16,
    root_y: i16,
}

fn scale() -> f64 {
    unsafe { bc::bc_display_scale() }
}

fn target_in(window: xproto::Window, x: f64, y: f64) -> Option<Target> {
    let connection = server()?;
    let (connection, root) = &*connection;
    let (x, y) = ((x * scale()).round() as i16, (y * scale()).round() as i16);
    let at = connection
        .translate_coordinates(window, *root, x, y)
        .ok()?
        .reply()
        .ok()?;
    Some(Target {
        window,
        x,
        y,
        root_x: at.dst_x,
        root_y: at.dst_y,
    })
}

fn target_at(x: f64, y: f64) -> Option<Target> {
    if let Some(first_run) = crate::first_run_window::shown() {
        return target_in(first_run as usize as u32, x, y);
    }
    target_at_in(driven()?, x, y)
}

fn target_at_in(browser: Browser, x: f64, y: f64) -> Option<Target> {
    let at = target_in(browser.window, x, y)?;
    let connection = server()?;
    let (connection, root) = &*connection;
    let top = connection
        .translate_coordinates(*root, *root, at.root_x, at.root_y)
        .ok()?
        .reply()
        .ok()?;
    let child = (connection.translate_coordinates(browser.window, browser.window, at.x, at.y))
        .ok()?
        .reply()
        .ok()?
        .child;
    if let Some(view) = overlay_views()
        .into_iter()
        .find(|&view| [top.child, child].contains(&(view as usize as u32)))
    {
        let view = view as usize as u32;
        let inside = connection
            .translate_coordinates(*root, view, at.root_x, at.root_y)
            .ok()?
            .reply()
            .ok()?;
        return Some(Target {
            window: view,
            x: inside.dst_x,
            y: inside.dst_y,
            ..at
        });
    }
    if let Some((view, plate)) = floats::toast_plate()
        && top.child == view as usize as u32
    {
        let view = view as usize as u32;
        let inside = connection
            .translate_coordinates(*root, view, at.root_x, at.root_y)
            .ok()?
            .reply()
            .ok()?;
        let point = |each: i16| px((f64::from(each) / scale()) as f32);
        if plate.contains(&gpui::point(point(inside.dst_x), point(inside.dst_y))) {
            return Some(Target {
                window: view,
                x: inside.dst_x,
                y: inside.dst_y,
                ..at
            });
        }
    }
    Some(match child == browser.ui {
        true => Target {
            window: browser.gpui,
            ..at
        },
        false => at,
    })
}

fn target_in_key(x: f64, y: f64) -> Option<Target> {
    match keyboard_window() {
        Some(Keyboard::Overlay(window)) => target_in(window, x, y),
        Some(Keyboard::Browser(browser, _)) => target_at_in(browser, x, y),
        None => target_at(x, y),
    }
}

fn button_mask(button: u8) -> u16 {
    match button {
        1..=5 => 1 << (7 + button),
        _ => 0,
    }
}

fn hover(to: Target) -> Option<()> {
    HOVERED.set(Some(to));
    let x = server()?;
    let (connection, root) = &*x;
    let at = connection.query_pointer(*root).ok()?.reply().ok()?;
    if (at.root_x, at.root_y) == (to.root_x, to.root_y) {
        return Some(());
    }
    xtest_event(xproto::MOTION_NOTIFY_EVENT, 0, to.root_x, to.root_y)
}

fn button(at: Target, button: u8, press: bool, state: u16) -> Option<()> {
    if press {
        if XTEST_MODIFIERS.get() != 0 {
            KEY_FLAGS.set(0);
            WALK.set(false);
        }
        xtest_modifiers(state & MODIFIERS | FLAGS.get())?;
    }
    hover(at)?;
    if press {
        uncover(at);
    }
    let kind = match press {
        true => xproto::BUTTON_PRESS_EVENT,
        false => xproto::BUTTON_RELEASE_EVENT,
    };
    xtest_event(kind, button, at.root_x, at.root_y)?;
    match press {
        true => Some(()),
        false => xtest_modifiers(FLAGS.get()),
    }
}

fn uncover(at: Target) {
    let Some(x) = server() else { return };
    let (connection, root) = &*x;
    let covering = || {
        let child = connection.query_pointer(*root).ok()?.reply().ok()?.child;
        if child == x11rb::NONE || within(connection, at.window, child) {
            return None;
        }
        let attributes = connection.get_window_attributes(child).ok()?.reply().ok()?;
        (attributes.class == xproto::WindowClass::INPUT_ONLY).then_some(child)
    };
    let until = Instant::now() + Duration::from_secs(2);
    let started = Instant::now();
    let pause = || std::thread::sleep(Duration::from_millis(2));
    match await_uncovered(until, covering, pause) {
        Ok(0) => {}
        Ok(_) => log!(
            "browser: drive waited {} ms for an input-only window over the point to go",
            started.elapsed().as_millis()
        ),
        Err(window) => log!(
            "browser: drive pressed under {window:#x}, an input-only window still over the point after 2 s"
        ),
    }
}

fn await_uncovered(
    until: Instant,
    mut covering: impl FnMut() -> Option<xproto::Window>,
    mut pause: impl FnMut(),
) -> Result<usize, xproto::Window> {
    let mut times = 0;
    while let Some(window) = covering() {
        if Instant::now() >= until {
            return Err(window);
        }
        times += 1;
        pause();
    }
    Ok(times)
}

fn motion(at: Target, state: u16) -> Option<()> {
    if state & BUTTONS != 0 {
        xtest_modifiers(state & MODIFIERS | FLAGS.get())?;
    }
    hover(at)
}

const BUTTONS: u16 = 0x1f00;

const MODIFIERS: u16 = 1 << 2 | 1 | 1 << 3;

fn xtest() -> Option<()> {
    if XTEST.get().is_none() {
        let x = server()?;
        let (connection, root) = &*x;
        let answer = xtest_session(connection, *root);
        match &answer {
            Ok(session) => log!("browser: drive input through XTEST, on {session}"),
            Err(why) => log!("browser: drive refuses XTEST input here: {why}"),
        }
        XTEST.set(Some(answer.is_ok()));
    }
    XTEST.get()?.then_some(())
}

fn xtest_session(
    connection: &RustConnection,
    root: xproto::Window,
) -> Result<&'static str, String> {
    let headless = std::env::var("BROWSER_HEADLESS").unwrap_or_default();
    let outputs = output_names(connection, root).unwrap_or_default();
    xtest_verdict(&headless, &outputs, || {
        crate::drive_wayland::headless_sway().map(drop)
    })
}

fn xtest_verdict(
    headless: &str,
    outputs: &[String],
    sway: impl FnOnce() -> Result<(), String>,
) -> Result<&'static str, String> {
    if headless.is_empty() {
        return Err("BROWSER_HEADLESS isn't set, which a check's session sets".into());
    }
    let all = |test: &dyn Fn(&str) -> bool| !outputs.is_empty() && outputs.iter().all(|o| test(o));
    if headless == "xvfb" {
        return match all(&|output| output == "screen") {
            true => Ok("Xvfb"),
            false => Err(format!(
                "the X server's outputs are {outputs:?}, not Xvfb's \"screen\""
            )),
        };
    }
    sway()?;
    match all(&|output| output.starts_with("HEADLESS-") || output.starts_with("XWAYLAND")) {
        true => Ok("tools/headless.sh's Xwayland"),
        false => Err(format!(
            "the X server's outputs are {outputs:?}, not a headless sway's"
        )),
    }
}

fn output_names(connection: &RustConnection, root: xproto::Window) -> Option<Vec<String>> {
    use x11rb::protocol::randr::ConnectionExt as _;
    let resources = (connection
        .randr_get_screen_resources_current(root)
        .ok()?
        .reply())
    .ok()?;
    (resources.outputs.iter())
        .map(|&output| {
            let info = connection.randr_get_output_info(output, resources.config_timestamp);
            Some(String::from_utf8_lossy(&info.ok()?.reply().ok()?.name).into_owned())
        })
        .collect()
}

fn xtest_event(kind: u8, detail: u8, x: i16, y: i16) -> Option<()> {
    xtest()?;
    let server = server()?;
    let (connection, root) = &*server;
    let delay = xtest_delay(kind);
    (connection.xtest_fake_input(kind, detail, delay, *root, x, y, 0)).ok()?;
    connection.get_input_focus().ok()?.reply().ok()?;
    if kind == xproto::BUTTON_PRESS_EVENT && (1..=3).contains(&detail) {
        log!("browser: drive: real press at {x},{y}");
    }
    Some(())
}

fn xtest_delay(kind: u8) -> u32 {
    match kind {
        xproto::BUTTON_PRESS_EVENT => 1,
        _ => x11rb::CURRENT_TIME,
    }
}

const MODIFIER_KEYS: [(u16, u32); 3] = [(1 << 2, 0xffe3), (1, 0xffe1), (1 << 3, 0xffe9)];

fn xtest_modifiers(want: u16) -> Option<()> {
    for (mask, keysym) in MODIFIER_KEYS {
        let kind = match (XTEST_MODIFIERS.get() & mask != 0, want & mask != 0) {
            (false, true) => xproto::KEY_PRESS_EVENT,
            (true, false) => xproto::KEY_RELEASE_EVENT,
            _ => continue,
        };
        xtest_event(kind, keycode(keysym)?.0, 0, 0)?;
        XTEST_MODIFIERS.set(XTEST_MODIFIERS.get() ^ mask);
    }
    Some(())
}

fn click(at: Target, which: u8, state: u16, again: bool) -> Option<()> {
    first_press(at, which, again);
    button(at, which, true, state)?;
    button(at, which, false, state | button_mask(which))
}

fn first_press(at: Target, which: u8, again: bool) {
    if which <= 3
        && !again
        && let Some((then, last, last_which)) = LAST_CLICK.get()
        && last_which == which
        && (last.x - at.x).abs() <= 5 * scale().ceil() as i16
        && (last.y - at.y).abs() <= 5 * scale().ceil() as i16
    {
        std::thread::sleep(std::time::Duration::from_millis(550).saturating_sub(then.elapsed()));
    }
    if which <= 3 {
        LAST_CLICK.set(Some((std::time::Instant::now(), at, which)));
    }
}

pub(super) fn modifiers<'a>(words: impl Iterator<Item = &'a str>) -> u16 {
    let (ctrl, alt) = (u16::from(KeyButMask::CONTROL), u16::from(KeyButMask::MOD1));
    words.fold(0, |state, word| {
        state
            | match word {
                "shift" => u16::from(KeyButMask::SHIFT),
                "cmd" => ctrl,
                "ctrl" | "alt" => alt,
                _ => 0,
            }
    })
}

pub(super) fn click_modifiers<'a>(words: impl Iterator<Item = &'a str>) -> u16 {
    words.fold(0, |state, word| {
        state
            | match word {
                "shift" => u16::from(KeyButMask::SHIFT),
                "cmd" => u16::from(KeyButMask::CONTROL),
                "alt" => u16::from(KeyButMask::MOD1),
                _ => 0,
            }
    })
}

pub(super) fn keysym(key: &str) -> Option<u32> {
    Some(match key {
        "return" => 0xff0d,
        "escape" => 0xff1b,
        "tab" => 0xff09,
        "space" => 0x20,
        "backspace" => 0xff08,
        "delete" => 0xffff,
        "home" => 0xff50,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "up" => 0xff52,
        "down" => 0xff54,
        "left" => 0xff51,
        "right" => 0xff53,
        "f4" => 0xffc1,
        "f6" => 0xffc3,
        "f10" => 0xffc7,
        "f12" => 0xffc9,
        _ => {
            let mut characters = key.chars();
            match (characters.next(), characters.next()) {
                (Some(c), None) if c.is_ascii_graphic() || c == ' ' => c as u32,
                _ => return None,
            }
        }
    })
}

fn keycode(keysym: u32) -> Option<(u8, bool)> {
    KEYMAP.with_borrow_mut(|keymap| {
        if keymap.is_none() {
            let x = server()?;
            let (connection, _) = &*x;
            let (first, last) = (
                connection.setup().min_keycode,
                connection.setup().max_keycode,
            );
            let map = connection
                .get_keyboard_mapping(first, last - first + 1)
                .ok()?
                .reply()
                .ok()?;
            *keymap = Some((first, usize::from(map.keysyms_per_keycode), map.keysyms));
        }
        let (first, per, keysyms) = keymap.as_ref()?;
        (0..keysyms.len() / per).find_map(|key| {
            let level = (0..(*per).min(2)).find(|&level| keysyms[key * per + level] == keysym)?;
            Some((*first + key as u8, level == 1))
        })
    })
}

fn key(key: &str, state: u16) -> Option<()> {
    if ime_key(key, state)? {
        return Some(());
    }
    key_events(
        key,
        state,
        &[xproto::KEY_PRESS_EVENT, xproto::KEY_RELEASE_EVENT],
    )
}

fn input_focus() -> Option<xproto::Window> {
    let x = server()?;
    Some(x.0.get_input_focus().ok()?.reply().ok()?.focus)
}

#[derive(Clone, Copy)]
enum Field {
    X(xproto::Window),
    Wayland,
}

impl Field {
    fn with_keys() -> Option<Field> {
        match crate::drive_wayland::on() {
            true => Some(Field::Wayland),
            false => input_focus().map(Field::X),
        }
    }

    fn compose(self, text: &str, selected: Option<std::ops::Range<usize>>) -> bool {
        match self {
            Field::X(window) => gpui_linux::drive_compose(window, text, selected),
            Field::Wayland => crate::drive_wayland::compose(text, selected),
        }
    }

    fn commit(self, text: &str) -> bool {
        match self {
            Field::X(window) => gpui_linux::drive_commit(window, text),
            Field::Wayland => crate::drive_wayland::commit(text),
        }
    }
}

fn marked() -> Option<std::ops::Range<usize>> {
    match crate::drive_wayland::on() {
        true => gpui_linux::marked_range_in(crate::drive_wayland::ime_surface()?),
        false => gpui_linux::marked_range(input_focus()?),
    }
}

pub(super) fn input_method_reset() {
    COMPOSITION.set(None);
    SYLLABLE.set([None; 3]);
}

struct Jamo {
    key: u8,
    alone: char,
    first: Option<u32>,
    last: u32,
    vowel: Option<u32>,
}

const fn consonant(key: u8, alone: char, first: u32, last: u32) -> Jamo {
    let (first, vowel) = (Some(first), None);
    Jamo {
        key,
        alone,
        first,
        last,
        vowel,
    }
}

const fn vowel(key: u8, alone: char, vowel: u32) -> Jamo {
    let (first, last, vowel) = (None, 0, Some(vowel));
    Jamo {
        key,
        alone,
        first,
        last,
        vowel,
    }
}

const JAMO: [Jamo; 26] = [
    consonant(b'r', 'ㄱ', 0, 1),
    consonant(b's', 'ㄴ', 2, 4),
    consonant(b'e', 'ㄷ', 3, 7),
    consonant(b'f', 'ㄹ', 5, 8),
    consonant(b'a', 'ㅁ', 6, 16),
    consonant(b'q', 'ㅂ', 7, 17),
    consonant(b't', 'ㅅ', 9, 19),
    consonant(b'd', 'ㅇ', 11, 21),
    consonant(b'w', 'ㅈ', 12, 22),
    consonant(b'c', 'ㅊ', 14, 23),
    consonant(b'z', 'ㅋ', 15, 24),
    consonant(b'x', 'ㅌ', 16, 25),
    consonant(b'v', 'ㅍ', 17, 26),
    consonant(b'g', 'ㅎ', 18, 27),
    vowel(b'k', 'ㅏ', 0),
    vowel(b'o', 'ㅐ', 1),
    vowel(b'i', 'ㅑ', 2),
    vowel(b'j', 'ㅓ', 4),
    vowel(b'p', 'ㅔ', 5),
    vowel(b'u', 'ㅕ', 6),
    vowel(b'h', 'ㅗ', 8),
    vowel(b'y', 'ㅛ', 12),
    vowel(b'n', 'ㅜ', 13),
    vowel(b'b', 'ㅠ', 17),
    vowel(b'm', 'ㅡ', 18),
    vowel(b'l', 'ㅣ', 20),
];

type Syllable = [Option<u8>; 3];

fn syllable_text([first, vowel, last]: Syllable) -> String {
    let jamo = |at: Option<u8>| at.map(|at| &JAMO[usize::from(at)]);
    let (first, vowel, last) = (jamo(first), jamo(vowel), jamo(last));
    if let (Some(first), Some(vowel)) = (first, vowel) {
        let (first, vowel) = (first.first.unwrap_or(0), vowel.vowel.unwrap_or(0));
        let at = 0xAC00 + (first * 21 + vowel) * 28 + last.map_or(0, |last| last.last);
        return char::from_u32(at).map(String::from).unwrap_or_default();
    }
    first
        .or(vowel)
        .map(|jamo| jamo.alone.to_string())
        .unwrap_or_default()
}

fn korean_key(syllable: Syllable, key: &str) -> (Option<String>, Syllable, bool) {
    let [first, vowel, last] = syllable;
    let composing = syllable != [None; 3];
    let Some(at) = JAMO.iter().position(|jamo| key.as_bytes() == [jamo.key]) else {
        if !composing {
            return (None, syllable, false);
        }
        if key == "backspace" {
            let shorter = match syllable {
                [_, _, Some(_)] => [first, vowel, None],
                [Some(_), Some(_), None] => [first, None, None],
                _ => [None; 3],
            };
            return (None, shorter, true);
        }
        return (Some(syllable_text(syllable)), [None; 3], false);
    };
    let jamo = &JAMO[at];
    let at = Some(at as u8);
    let committed = |kept: Syllable| composing.then(|| syllable_text(kept));
    let (committed, next) = match jamo.vowel {
        None if first.is_some() && vowel.is_some() && last.is_none() && jamo.last != 0 => {
            (None, [first, vowel, at])
        }
        None => (committed(syllable), [at, None, None]),
        Some(_) if first.is_some() && vowel.is_none() => (None, [first, at, None]),
        Some(_) => (committed([first, vowel, None]), [last, at, None]),
    };
    (committed, next, true)
}

pub(super) fn ime_key(key: &str, state: u16) -> Option<bool> {
    let shortcut = u16::from(KeyButMask::CONTROL | KeyButMask::MOD1);
    let letter = key.len() == 1 && key.bytes().all(|b| b.is_ascii_lowercase());
    let composing = COMPOSITION.with_borrow(Option::is_some);
    if !IME_ON.get() || (state | FLAGS.get()) & shortcut != 0 || !(composing || letter) {
        return Some(false);
    }
    if crate::drive_wayland::on() {
        if letter && !composing && after_earlier_done() {
            return None;
        }
        crate::drive_wayland::sync();
        if COMPOSITION.with_borrow(Option::is_none) && !letter {
            return Some(false);
        }
    }
    let field = Field::with_keys()?;
    if KOREAN.get() {
        return korean_ime_key(field, key);
    }
    let composition = COMPOSITION.take();
    let mark = |text: &str, selected: std::ops::Range<usize>| {
        let handled = field.compose(text, Some(selected));
        COMPOSITION.set(Some(text.to_string()));
        handled
    };
    let handled = match key {
        "return" => field.commit(composition.as_deref().unwrap_or_default()),
        "escape" => field.compose("", None),
        "space" => mark("日本語", 0..3),
        _ if letter => {
            let text = composition.clone().unwrap_or_default() + key;
            let end = text.len();
            mark(&text, end..end)
        }
        _ => {
            COMPOSITION.set(composition.clone());
            true
        }
    };
    if !handled {
        COMPOSITION.set(composition);
        return None;
    }
    Some(true)
}

fn korean_ime_key(field: Field, key: &str) -> Option<bool> {
    let (committed, next, taken) = korean_key(SYLLABLE.get(), key);
    let text = syllable_text(next);
    let committed_ok = committed
        .as_deref()
        .is_none_or(|committed| field.commit(committed));
    let end = text.encode_utf16().count();
    let cursor = (!text.is_empty()).then_some(end..end);
    let composed = committed.is_some() && text.is_empty() || field.compose(&text, cursor);
    if !(committed_ok && composed) {
        return None;
    }
    SYLLABLE.set(next);
    COMPOSITION.set((!text.is_empty()).then_some(text));
    Some(taken)
}

fn key_events(key: &str, mut state: u16, kinds: &[u8]) -> Option<()> {
    let (code, shift) = keycode(keysym(key)?)?;
    state |= FLAGS.get();
    let modifiers = KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::SHIFT;
    KEY_FLAGS.set(state & u16::from(modifiers));
    let control = state & u16::from(KeyButMask::CONTROL) != 0;
    WALK.set(control && (key == "tab" || WALK.get()));
    hold_modifiers();
    if shift {
        state |= u16::from(KeyButMask::SHIFT);
    }
    code_events(code, state, kinds)
}

fn hold_modifiers() -> Option<()> {
    xtest_modifiers(held_modifiers())
}

fn held_modifiers() -> u16 {
    FLAGS.get() | KEY_FLAGS.get() & u16::from(KeyButMask::CONTROL)
}

fn walk_control(action: &str) -> u16 {
    let kept = matches!(action, "click" | "clickkey") && WALK.get();
    if kept {
        u16::from(KeyButMask::CONTROL)
    } else {
        0
    }
}

fn release_held_modifiers() {
    if crate::drive_wayland::on() {
        return;
    }
    let release = || -> Option<()> {
        let x = server()?;
        let (connection, root) = &*x;
        let keys = connection.query_keymap().ok()?.reply().ok()?.keys;
        let down = (0..=255u8).filter(|&code| keys[usize::from(code / 8)] & 1 << (code % 8) != 0);
        for code in down {
            xtest_event(xproto::KEY_RELEASE_EVENT, code, 0, 0)?;
        }
        let pointer = connection.query_pointer(*root).ok()?.reply().ok()?;
        let buttons = u16::from(pointer.mask);
        for button in (1..=5).filter(|&button| buttons & button_mask(button) != 0) {
            xtest_event(
                xproto::BUTTON_RELEASE_EVENT,
                button,
                pointer.root_x,
                pointer.root_y,
            )?;
        }
        Some(())
    };
    release();
}

fn key_on_return(key: String, until: std::time::Instant, done: Box<dyn FnOnce()>) {
    let back = matches!(keyboard_window(), Some(Keyboard::Browser(..)));
    if !back && std::time::Instant::now() < until {
        after(1, Box::new(move || key_on_return(key, until, done)));
        return;
    }
    match back {
        true => {
            run(&key);
        }
        false => log!("browser: drive: the keyboard didn't come back to a browser window"),
    }
    done();
}

fn code_events(code: u8, state: u16, kinds: &[u8]) -> Option<()> {
    let repeat =
        kinds == [xproto::KEY_PRESS_EVENT] && XTEST_KEYS.with_borrow(|down| down.contains(&code));
    if repeat {
        return sent_code_events(code, state, kinds);
    }
    let held = held_modifiers();
    if kinds.first() == Some(&xproto::KEY_PRESS_EVENT) {
        xtest_modifiers(state & MODIFIERS | held)?;
    }
    for &kind in kinds {
        xtest_event(kind, code, 0, 0)?;
        XTEST_KEYS.with_borrow_mut(|down| {
            down.retain(|&key| key != code);
            if kind == xproto::KEY_PRESS_EVENT {
                down.push(code);
            }
        });
    }
    if kinds.last() == Some(&xproto::KEY_RELEASE_EVENT) {
        xtest_modifiers(held)?;
    }
    Some(())
}

fn sent_code_events(code: u8, state: u16, kinds: &[u8]) -> Option<()> {
    let x = server()?;
    let (connection, root) = &*x;
    let window = match keyboard_window() {
        Some(Keyboard::Overlay(focus) | Keyboard::Browser(_, focus)) => (HOVERED.get())
            .map(|hovered| hovered.window)
            .filter(|&hovered| viewable(connection, hovered) && within(connection, hovered, focus))
            .unwrap_or(focus),
        None => chromium_focus().or_else(|| driven().map(|browser| browser.window))?,
    };
    for &kind in kinds {
        let event = KeyPressEvent {
            response_type: kind,
            detail: code,
            sequence: 0,
            time: x11rb::CURRENT_TIME,
            root: *root,
            event: window,
            child: x11rb::NONE,
            root_x: 0,
            root_y: 0,
            event_x: 0,
            event_y: 0,
            state: KeyButMask::from(state),
            same_screen: true,
        };
        let mask = match kind {
            xproto::KEY_RELEASE_EVENT => EventMask::KEY_RELEASE,
            _ => EventMask::NO_EVENT,
        };
        connection.send_event(false, window, mask, event).ok()?;
    }
    connection.flush().ok()
}

pub(super) fn point<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<(f64, f64)> {
    Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
}

fn name_of(browser: &Browser) -> String {
    let index = MADE.with_borrow(|made| made.iter().position(|&(id, _)| id == browser.id));
    index.map_or_else(
        || "none".to_string(),
        |index| format!("window {}", index + 1),
    )
}

fn stack() -> Option<()> {
    let driven = driven()?;
    let x = server()?;
    let (connection, root) = &*x;
    let tops = connection.query_tree(*root).ok()?.reply().ok()?.children;
    let bounds = |window| {
        let geometry = connection.get_geometry(window).ok()?.reply().ok()?;
        let [x, y] = [geometry.x, geometry.y].map(i32::from);
        Some([
            x,
            y,
            x + i32::from(geometry.width),
            y + i32::from(geometry.height),
        ])
    };
    let own = tops
        .iter()
        .copied()
        .find(|&top| within(connection, driven.window, top))?;
    let over = bounds(own)?;
    let browsers: Vec<Browser> = (0..MADE.with_borrow(Vec::len) + WINDOWS.with_borrow(Vec::len))
        .filter_map(browser)
        .collect();
    let mut stack = Vec::new();
    for &top in tops.iter().rev() {
        if top == own {
            stack.push("driven".to_string());
            break;
        }
        let Some(at) = bounds(top) else { continue };
        let input_only = (connection.get_window_attributes(top).ok())
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|a| a.class == xproto::WindowClass::INPUT_ONLY);
        if input_only
            || !viewable(connection, top)
            || at[0] >= over[2]
            || over[0] >= at[2]
            || at[1] >= over[3]
            || over[1] >= at[3]
        {
            continue;
        }
        if let Some(browser) = browsers.iter().find(|b| within(connection, b.window, top)) {
            stack.push(name_of(browser));
            continue;
        }
        let clients = [client_in(connection, top), top];
        let property = |window, name: &str| {
            let reply = connection
                .get_property(false, window, atom(name)?, xproto::AtomEnum::ANY, 0, 256)
                .ok()?
                .reply()
                .ok()?;
            (!reply.value.is_empty()).then_some(reply)
        };
        let title = clients.iter().find_map(|&client| {
            let reply = property(client, "_NET_WM_NAME").or_else(|| property(client, "WM_NAME"))?;
            Some(String::from_utf8_lossy(&reply.value).into_owned())
        });
        let pid = clients
            .iter()
            .find_map(|&client| property(client, "_NET_WM_PID")?.value32()?.next());
        let whose = if pid == Some(std::process::id()) {
            "ilo"
        } else {
            "other"
        };
        stack.push(format!("{whose} {}", title.unwrap_or_default()));
    }
    log!("browser: stack {}", stack.join(", "));
    Some(())
}

fn stacked() -> Option<Vec<Browser>> {
    let x = server()?;
    let (connection, root) = &*x;
    let browsers: Vec<Browser> = (0..MADE.with_borrow(Vec::len) + WINDOWS.with_borrow(Vec::len))
        .filter_map(browser)
        .collect();
    let tops = connection.query_tree(*root).ok()?.reply().ok()?.children;
    Some(
        (tops.iter().rev())
            .filter_map(|&top| {
                browsers
                    .iter()
                    .find(|b| within(connection, b.window, top))
                    .copied()
            })
            .collect(),
    )
}

pub(super) fn over_page(id: bc::bc_id, x: f64, y: f64) -> bool {
    let shell =
        WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.shell.clone()));
    let (Some(shell), Some(cx)) = (shell, CX.with_borrow(Clone::clone)) else {
        return false;
    };
    let at = gpui::point(gpui::px(x as f32), gpui::px(y as f32));
    cx.update(|cx| {
        let Some(shell) = shell.upgrade() else {
            return false;
        };
        shell
            .read(cx)
            .shown_pages()
            .iter()
            .any(|(_, page)| page.contains(&at))
    })
}

pub(super) fn pages(id: bc::bc_id, width: f64, height: f64) -> Option<String> {
    let shell = WINDOWS
        .with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.shell.clone()))?;
    let cx = CX.with_borrow(Clone::clone)?;
    let viewport = gpui::size(gpui::px(width as f32), gpui::px(height as f32));
    let (pages, (_, radius)) = cx.update(|cx| {
        let shell = shell.upgrade()?;
        let shell = shell.read(cx);
        Some((shell.shown_pages_at(viewport), shell.page_frame(viewport)))
    })?;
    let docked = devtools(id);
    let frames = pages.into_iter().flat_map(|(_, page)| {
        let page = [page.left(), page.top(), page.size.width, page.size.height].map(f64::from);
        match docked {
            Some((devtools, beside)) if (0..4).all(|i| (devtools[i] - page[i]).abs() <= 1.) => {
                vec![devtools, beside]
            }
            _ => vec![page],
        }
    });
    let views = frames.map(|[x, top, width, high]| {
        let y = height - (top + high);
        let round = match radius > 0. {
            true => format!(" radius {radius:.0}"),
            false => String::new(),
        };
        format!(", WebContentsViewCocoa {x:.0},{y:.0} {width:.0}x{high:.0}{round}")
    });
    Some(views.collect())
}

fn devtools(id: bc::bc_id) -> Option<([f64; 4], [f64; 4])> {
    let mut devtools = bc::bc_rect {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    };
    let mut page = devtools;
    unsafe { bc::bc_window_devtools(id, &mut devtools, &mut page) }.then_some(())?;
    let frame = |r: bc::bc_rect| [r.x, r.y, r.width, r.height];
    Some((frame(devtools), frame(page)))
}

pub(super) fn ring(id: bc::bc_id, height: f64) -> Option<String> {
    let mut frame = bc::bc_rect {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    };
    unsafe { bc::bc_window_focus_ring(id, &mut frame) }.then_some(())?;
    let bc::bc_rect {
        x,
        y,
        width,
        height: high,
    } = frame;
    let y = height - (y + high);
    Some(format!(
        ", BrowserCoreFocusRing {x:.0},{y:.0} {width:.0}x{high:.0}"
    ))
}

pub(super) fn keyboard_page(id: bc::bc_id, height: f64) -> String {
    let mut page = bc::bc_rect {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    };
    if !unsafe { bc::bc_window_keyboard_page(id, &mut page) } {
        return "none".into();
    }
    let bc::bc_rect {
        x,
        y,
        width,
        height: high,
    } = page;
    format!("{x:.0},{:.0} {width:.0}x{high:.0}", height - (y + high))
}

pub(super) fn dialog(id: bc::bc_id) -> Option<String> {
    let mut frame = bc::bc_rect {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    };
    unsafe { bc::bc_window_dialog(id, &mut frame) }.then_some(())?;
    let bc::bc_rect {
        x,
        y,
        width,
        height,
    } = frame;
    Some(format!("{x:.0},{y:.0} {width:.0}x{height:.0}"))
}

pub(super) fn buttons(id: bc::bc_id) -> Option<String> {
    let shell = WINDOWS
        .with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.shell.clone()))?;
    let cx = CX.with_borrow(Clone::clone)?;
    let drawn = cx.update(|cx| Some(shell.upgrade()?.read(cx).draws_own_window_buttons()))?;
    let each = browser::shell::WINDOW_BUTTONS.map(|(x, _)| match drawn {
        true => format!("{x:.1},{:.1}", browser::tokens::shell::WINDOW_BUTTON_Y),
        false => "hidden".to_string(),
    });
    Some(each.join(" "))
}

fn frame(window: xproto::Window) -> Option<[f64; 4]> {
    let x = server()?;
    let (connection, root) = &*x;
    let geometry = connection.get_geometry(window).ok()?.reply().ok()?;
    let at = connection
        .translate_coordinates(window, *root, 0, 0)
        .ok()?
        .reply()
        .ok()?;
    let scale = scale();
    Some(
        [
            at.dst_x.into(),
            at.dst_y.into(),
            geometry.width.into(),
            geometry.height.into(),
        ]
        .map(|n: f64| n / scale),
    )
}

fn text_property(window: xproto::Window, name: &str) -> Option<String> {
    let x = server()?;
    let (connection, _) = &*x;
    let atom = connection
        .intern_atom(false, name.as_bytes())
        .ok()?
        .reply()
        .ok()?
        .atom;
    let property = (connection.get_property(false, window, atom, xproto::AtomEnum::ANY, 0, 1024))
        .ok()?
        .reply()
        .ok()?;
    String::from_utf8(property.value).ok()
}

fn chromium_focus() -> Option<xproto::Window> {
    let x = server()?;
    let (connection, _) = &*x;
    let pid = connection
        .intern_atom(false, b"_NET_WM_PID")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let focus = input_focus()?;
    let mut window = focus;
    loop {
        let property = connection
            .get_property(false, window, pid, xproto::AtomEnum::CARDINAL, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        if let Some(owner) = property.value32().and_then(|mut values| values.next()) {
            return (owner == std::process::id()).then_some(focus);
        }
        let tree = connection.query_tree(window).ok()?.reply().ok()?;
        if window == tree.root || tree.parent == x11rb::NONE {
            return None;
        }
        window = tree.parent;
    }
}

fn key_title() -> Option<String> {
    if crate::drive_wayland::on() {
        return crate::drive_wayland::key_title();
    }
    Some(match keyboard_window() {
        Some(Keyboard::Overlay(window)) => {
            text_property(window, "_NET_WM_NAME").unwrap_or_default()
        }
        Some(Keyboard::Browser(browser, _))
            if unsafe { bc::bc_window_keyboard_in_child(browser.id) } =>
        {
            child_title(browser.id)
        }
        Some(Keyboard::Browser(browser, _)) => {
            text_property(browser.window, "_NET_WM_NAME").unwrap_or_default()
        }
        None => focus_title()?,
    })
}

pub(super) fn child_title(id: bc::bc_id) -> String {
    let length = unsafe { bc::bc_window_child_title(id, std::ptr::null_mut(), 0) };
    let mut title = vec![0u8; length + 1];
    let (to, capacity) = (title.as_mut_ptr().cast(), title.len());
    unsafe { bc::bc_window_child_title(id, to, capacity) };
    title.truncate(length);
    String::from_utf8_lossy(&title).into_owned()
}

fn await_key_title(n: u64, text: String, tries: u32) {
    let title = key_title().unwrap_or_default();
    if title.contains(&text) {
        log!("browser: key window titled {title}");
    } else if tries > 0 {
        after(100, Box::new(move || await_key_title(n, text, tries - 1)));
        return;
    } else {
        log!("browser: no key window titled {text}, the key window's is {title}");
    }
    settle(n);
}

fn await_focus(n: u64, window: xproto::Window, until: std::time::Instant) {
    let has = server().is_some_and(|x| input_focus().is_some_and(|f| within(&x.0, f, window)));
    if !has && std::time::Instant::now() < until {
        after(100, Box::new(move || await_focus(n, window, until)));
        return;
    }
    if !has {
        log!("browser: drive {n}: the window manager didn't give the window the keyboard");
    }
    settle(n);
}

pub(super) fn resizing(view: usize, width: f64, height: f64) {
    RESIZING.set(Some((view, width, height)));
}

fn await_size(n: u64, gpui: usize, size: (f64, f64), until: std::time::Instant) {
    let has = ui_size(gpui).is_some_and(|(width, height)| {
        (f64::from(width) - size.0).abs() < 1. && (f64::from(height) - size.1).abs() < 1.
    });
    if !has && std::time::Instant::now() < until {
        after(10, Box::new(move || await_size(n, gpui, size, until)));
        return;
    }
    if !has {
        let has = ui_size(gpui).map_or("none".into(), |(w, h)| format!("{w}x{h}"));
        log!(
            "browser: drive {n}: the UI isn't {}x{} yet, it's {has}",
            size.0,
            size.1
        );
    }
    settle(n);
}

fn ui_size(gpui: usize) -> Option<(f32, f32)> {
    let cx = CX.with_borrow(Clone::clone)?;
    cx.update(|cx| {
        cx.windows().into_iter().find_map(|handle| {
            let size = handle.update(cx, |_, window, _| {
                let ours = crate::ns_view(window) as usize == gpui;
                ours.then(|| window.viewport_size())
            });
            size.ok().flatten()
        })
    })
    .map(|size| (f32::from(size.width), f32::from(size.height)))
}

fn focus_title() -> Option<String> {
    let x = server()?;
    let (connection, _) = &*x;
    let mut window = input_focus()?;
    loop {
        if let Some(title) = text_property(window, "_NET_WM_NAME").filter(|t| !t.is_empty()) {
            return Some(title);
        }
        let tree = connection.query_tree(window).ok()?.reply().ok()?;
        if window == tree.root || tree.parent == x11rb::NONE {
            return None;
        }
        window = tree.parent;
    }
}

fn full_screen(window: xproto::Window) -> Option<bool> {
    let x = server()?;
    let (connection, _) = &*x;
    let [state, full] = ["_NET_WM_STATE", "_NET_WM_STATE_FULLSCREEN"].map(|name| {
        connection
            .intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()
            .map(|r| r.atom)
    });
    let property = (connection.get_property(false, window, state?, xproto::AtomEnum::ATOM, 0, 64))
        .ok()?
        .reply()
        .ok()?;
    let full = full?;
    Some(property.value32()?.any(|atom| atom == full))
}

fn maximized(window: xproto::Window) -> Option<bool> {
    let x = server()?;
    let (connection, _) = &*x;
    let [state, vertical, horizontal] = [
        "_NET_WM_STATE",
        "_NET_WM_STATE_MAXIMIZED_VERT",
        "_NET_WM_STATE_MAXIMIZED_HORZ",
    ]
    .map(atom);
    let property = (connection.get_property(false, window, state?, xproto::AtomEnum::ATOM, 0, 64))
        .ok()?
        .reply()
        .ok()?;
    let atoms: Vec<_> = property
        .value32()
        .map(Iterator::collect)
        .unwrap_or_default();
    Some(atoms.contains(&vertical?) && atoms.contains(&horizontal?))
}

fn watch_zoom(window: xproto::Window) {
    static WATCHER: OnceLock<Option<Arc<RustConnection>>> = OnceLock::new();
    let watcher = WATCHER.get_or_init(|| {
        let (connection, _) = x11rb::connect(None).ok()?;
        let connection = Arc::new(connection);
        let reader = connection.clone();
        std::thread::spawn(move || zoom_changes(&reader));
        Some(connection)
    });
    let Some(connection) = watcher else { return };
    let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    if let Ok(cookie) = connection.change_window_attributes(window, &aux) {
        cookie.ignore_error();
    }
    connection.flush().ok();
}

fn zoom_changes(connection: &RustConnection) {
    let atom = |name: &str| {
        let cookie = connection.intern_atom(false, name.as_bytes()).ok()?;
        cookie.reply().ok().map(|reply| reply.atom)
    };
    let names = [
        "_NET_WM_STATE",
        "_NET_WM_STATE_MAXIMIZED_VERT",
        "_NET_WM_STATE_MAXIMIZED_HORZ",
    ];
    let [Some(state), Some(vertical), Some(horizontal)] = names.map(atom) else {
        return;
    };
    let mut zoomed = HashMap::new();
    while let Ok(event) = connection.wait_for_event() {
        let Event::PropertyNotify(notify) = event else {
            continue;
        };
        if notify.atom != state {
            continue;
        }
        let atom_type = xproto::AtomEnum::ATOM;
        let property = connection.get_property(false, notify.window, state, atom_type, 0, 64);
        let Some(property) = property.ok().and_then(|cookie| cookie.reply().ok()) else {
            continue;
        };
        let atoms: Vec<_> = property
            .value32()
            .map(Iterator::collect)
            .unwrap_or_default();
        let now = atoms.contains(&vertical) && atoms.contains(&horizontal);
        if zoomed.insert(notify.window, now).unwrap_or(false) != now {
            log!("browser: window zoomed {}", now as u8);
        }
    }
}

fn popups(browser: xproto::Window) -> Option<Vec<xproto::Window>> {
    let x = server()?;
    let (connection, root) = &*x;
    let client = !connection.setup().resource_id_mask;
    let tops = connection.query_tree(*root).ok()?.reply().ok()?.children;
    Some(
        tops.into_iter()
            .filter(|&top| top != browser && top & client == browser & client)
            .filter(|&top| {
                connection
                    .get_window_attributes(top)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .is_some_and(|a| {
                        a.override_redirect && a.map_state == xproto::MapState::VIEWABLE
                    })
            })
            .collect(),
    )
}

fn menu_item<'a>(menus: &'a [Menu], title: &str) -> Option<&'a MenuItem> {
    let (parent, item_title) = title
        .split_once(" › ")
        .map_or((None, title), |(p, i)| (Some(p), i));
    menus
        .iter()
        .find_map(|menu| find_item(&menu.items, parent, item_title, parent.is_none()))
}

fn find_item<'a>(
    items: &'a [MenuItem],
    parent: Option<&str>,
    title: &str,
    inside: bool,
) -> Option<&'a MenuItem> {
    items.iter().find_map(|item| match item {
        MenuItem::Action { name, .. } if inside && name.as_ref() == title => Some(item),
        MenuItem::Submenu(menu) => {
            let inside = inside || parent == Some(menu.name.as_ref());
            find_item(&menu.items, parent, title, inside)
        }
        _ => None,
    })
}

struct Source {
    window: xproto::Window,
    data: Vec<(xproto::Atom, Vec<u8>)>,
    target: Option<(xproto::Window, xproto::Window)>,
    view: &'static str,
    waiting: Option<Waiting>,
}

#[derive(Clone, Copy)]
enum Waiting {
    Status(bool, std::time::Instant),
    Finished(std::time::Instant),
}

thread_local! {
    static SOURCE: RefCell<Option<Source>> = const { RefCell::new(None) };
    static DRIVER_WINDOW: Cell<Option<xproto::Window>> = const { Cell::new(None) };
    static PASTE_ASKED: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

fn atom(name: &str) -> Option<xproto::Atom> {
    let x = server()?;
    Some(
        x.0.intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

fn desktop_shell(on: bool) -> Option<()> {
    thread_local! {
        static SHELL: Cell<Option<xproto::Window>> = const { Cell::new(None) };
    }
    let x = server()?;
    let (connection, root) = &*x;
    if let Some(window) = SHELL.take() {
        connection.destroy_window(window).ok()?;
    }
    if on {
        let screen = (connection.setup().roots.iter()).find(|screen| screen.root == *root)?;
        let window = connection.generate_id().ok()?;
        (connection.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            *root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &xproto::CreateWindowAux::new().background_pixel(screen.black_pixel),
        ))
        .ok()?;
        let kind = atom("_NET_WM_WINDOW_TYPE")?;
        let desktop = atom("_NET_WM_WINDOW_TYPE_DESKTOP")?;
        (connection.change_property32(
            xproto::PropMode::REPLACE,
            window,
            kind,
            xproto::AtomEnum::ATOM,
            &[desktop],
        ))
        .ok()?;
        connection.map_window(window).ok()?;
        SHELL.set(Some(window));
    }
    connection.flush().ok()
}

fn driver_window() -> Option<xproto::Window> {
    if let Some(window) = DRIVER_WINDOW.get() {
        return Some(window);
    }
    let x = server()?;
    let (connection, root) = &*x;
    let window = connection.generate_id().ok()?;
    (connection.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        *root,
        -1,
        -1,
        1,
        1,
        0,
        xproto::WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &xproto::CreateWindowAux::new(),
    ))
    .ok()?;
    DRIVER_WINDOW.set(Some(window));
    Some(window)
}

fn ask_clipboard() -> Option<()> {
    let x = server()?;
    let (connection, _) = &*x;
    let window = driver_window()?;
    let names = ["CLIPBOARD", "UTF8_STRING", "BROWSER_DRIVE_PASTEBOARD"];
    let [clipboard, utf8, into] = names.map(atom);
    (connection.convert_selection(window, clipboard?, utf8?, into?, x11rb::CURRENT_TIME)).ok()?;
    connection.flush().ok()?;
    PASTE_ASKED.set(Some(std::time::Instant::now()));
    Some(())
}

fn pasted(notify: &xproto::SelectionNotifyEvent) {
    if PASTE_ASKED.get().is_none() || Some(notify.requestor) != DRIVER_WINDOW.get() {
        return;
    }
    PASTE_ASKED.set(None);
    let read = || {
        let x = server()?;
        let (connection, _) = &*x;
        let any = xproto::AtomEnum::ANY;
        let (window, property) = (notify.requestor, notify.property);
        let reply = connection.get_property(true, window, property, any, 0, 1 << 20);
        Some(String::from_utf8_lossy(&reply.ok()?.reply().ok()?.value).into_owned())
    };
    let text = (notify.property != x11rb::NONE).then(read).flatten();
    log!("browser: pasteboard text {}", text.unwrap_or_default());
}

fn paste_waits() -> bool {
    let Some(since) = PASTE_ASKED.get() else {
        return false;
    };
    if since.elapsed() < std::time::Duration::from_secs(4) {
        return true;
    }
    PASTE_ASKED.set(None);
    log!("browser: pasteboard text ");
    false
}

pub(super) fn file_url(path: &str) -> String {
    let mut url = String::from("file://");
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                url.push(byte as char)
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

fn start_drag(kind: &str, value: &str) -> Option<Source> {
    let x = server()?;
    let (connection, _) = &*x;
    let [uris, utf8, plain] =
        ["text/uri-list", "UTF8_STRING", "text/plain;charset=utf-8"].map(atom);
    let data = match kind {
        "url" => vec![
            (uris?, format!("{value}\r\n").into_bytes()),
            (utf8?, value.into()),
        ],
        "file" => vec![(uris?, format!("{}\r\n", file_url(value)).into_bytes())],
        "text" => vec![(utf8?, value.into()), (plain?, value.into())],
        "tab" => vec![(
            atom("application/x-ilo-tab")?,
            format!("{} {value}", std::process::id()).into_bytes(),
        )],
        _ => return None,
    };
    let window = driver_window()?;
    let types: Vec<u32> = data.iter().map(|(kind, _)| *kind).collect();
    (connection.change_property(
        xproto::PropMode::REPLACE,
        window,
        atom("XdndTypeList")?,
        xproto::AtomEnum::ATOM,
        32,
        types.len() as u32,
        &types
            .iter()
            .flat_map(|atom| atom.to_ne_bytes())
            .collect::<Vec<u8>>(),
    ))
    .ok()?;
    (connection.set_selection_owner(window, atom("XdndSelection")?, x11rb::CURRENT_TIME)).ok()?;
    connection.flush().ok()?;
    Some(Source {
        window,
        data,
        target: None,
        view: "nothing",
        waiting: None,
    })
}

fn send_xdnd(to: xproto::Window, named: xproto::Window, kind: &str, data: [u32; 5]) -> Option<()> {
    let x = server()?;
    let message = xproto::ClientMessageEvent::new(32, named, atom(kind)?, data);
    x.0.send_event(false, to, EventMask::NO_EVENT, message)
        .ok()?;
    x.0.flush().ok()
}

fn drag_over(x: f64, y: f64, carried: Option<(&str, &str)>, drop: bool) -> Option<()> {
    let browser = driven()?;
    let at = target_in(browser.window, x, y)?;
    let mut source = match SOURCE.take() {
        Some(source) => source,
        None => {
            let (kind, value) = carried?;
            start_drag(kind, value)?
        }
    };
    let x11 = server()?;
    let (connection, _) = &*x11;
    let child = (connection.translate_coordinates(browser.window, browser.window, at.x, at.y))
        .ok()?
        .reply()
        .ok()?
        .child;
    source.view = match child == browser.ui {
        true => "HostUIView",
        false => "WebContentsViewCocoa",
    };
    let property = |window, name: &str, kind: xproto::AtomEnum| {
        let reply = (connection.get_property(false, window, atom(name)?, kind, 0, 1))
            .ok()?
            .reply()
            .ok()?;
        reply.value32()?.next()
    };
    let named = browser.window;
    let to = property(named, "XdndProxy", xproto::AtomEnum::WINDOW).unwrap_or(named);
    if property(to, "XdndAware", xproto::AtomEnum::ATOM).is_none() {
        log!("browser: drag over {} refused", source.view);
        SOURCE.set(Some(source));
        return Some(());
    }
    if source.target != Some((named, to)) {
        if let Some((named, to)) = source.target {
            send_xdnd(to, named, "XdndLeave", [source.window, 0, 0, 0, 0])?;
        }
        let types = source.data.iter().map(|(kind, _)| *kind);
        let mut offered = [0; 3];
        offered
            .iter_mut()
            .zip(types)
            .for_each(|(each, kind)| *each = kind);
        let [a, b, c] = offered;
        send_xdnd(to, named, "XdndEnter", [source.window, 5 << 24, a, b, c])?;
        source.target = Some((named, to));
    }
    let root = (u32::from(at.root_x as u16) << 16) | u32::from(at.root_y as u16);
    let copy = atom("XdndActionCopy")?;
    send_xdnd(to, named, "XdndPosition", [source.window, 0, root, 0, copy])?;
    source.waiting = Some(Waiting::Status(drop, std::time::Instant::now()));
    SOURCE.set(Some(source));
    Some(())
}

fn drag_leave() {
    if let Some(source) = SOURCE.take()
        && let Some((named, to)) = source.target
    {
        send_xdnd(to, named, "XdndLeave", [source.window, 0, 0, 0, 0]);
    }
    end_drag();
}

fn end_drag() {
    SOURCE.set(None);
    if let Some(x) = server()
        && let Some(selection) = atom("XdndSelection")
    {
        _ =
            x.0.set_selection_owner(x11rb::NONE, selection, x11rb::CURRENT_TIME);
        _ = x.0.flush();
    }
}

fn serve_drag(request: &xproto::SelectionRequestEvent) {
    let Some(x) = server() else { return };
    let (connection, _) = &*x;
    let data = SOURCE.with_borrow(|source| {
        (source.as_ref())
            .filter(|source| source.window == request.owner)
            .map(|source| source.data.clone())
    });
    let property = match request.property {
        x11rb::NONE => request.target,
        property => property,
    };
    let served = data.and_then(|data| {
        if Some(request.target) == atom("TARGETS") {
            let types: Vec<u8> = data
                .iter()
                .flat_map(|(kind, _)| kind.to_ne_bytes())
                .collect();
            let count = data.len() as u32;
            let atoms = xproto::AtomEnum::ATOM;
            (connection.change_property(
                xproto::PropMode::REPLACE,
                request.requestor,
                property,
                atoms,
                32,
                count,
                &types,
            ))
            .ok()
        } else {
            let (kind, bytes) = data.iter().find(|(kind, _)| *kind == request.target)?;
            let count = bytes.len() as u32;
            (connection.change_property(
                xproto::PropMode::REPLACE,
                request.requestor,
                property,
                *kind,
                8,
                count,
                bytes,
            ))
            .ok()
        }
    });
    let notify = xproto::SelectionNotifyEvent {
        response_type: xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: request.time,
        requestor: request.requestor,
        selection: request.selection,
        target: request.target,
        property: if served.is_some() {
            property
        } else {
            x11rb::NONE
        },
    };
    _ = connection.send_event(false, request.requestor, EventMask::NO_EVENT, notify);
    _ = connection.flush();
}

fn drag_answered(message: &xproto::ClientMessageEvent) {
    let Some(mut source) = SOURCE.take() else {
        return;
    };
    let data = message.data.as_data32();
    let kind = Some(message.type_);
    let taken = data[1] & 1 == 1;
    let from_target = source.target.is_some_and(|(named, _)| named == data[0]);
    match source.waiting {
        Some(Waiting::Status(drop, _)) if from_target && kind == atom("XdndStatus") => {
            log!(
                "browser: drag over {} {}",
                source.view,
                if taken { "taken" } else { "refused" }
            );
            source.waiting = None;
            let (named, to) = source.target.unwrap_or_default();
            if drop && taken {
                send_xdnd(to, named, "XdndDrop", [source.window, 0, 0, 0, 0]);
                source.waiting = Some(Waiting::Finished(std::time::Instant::now()));
            } else if drop {
                send_xdnd(to, named, "XdndLeave", [source.window, 0, 0, 0, 0]);
                log!("browser: drag refused");
                return end_drag();
            }
        }
        Some(Waiting::Finished(_)) if from_target && kind == atom("XdndFinished") => {
            log!(
                "browser: drag {}",
                if taken { "dropped" } else { "refused" }
            );
            return end_drag();
        }
        _ => {}
    }
    SOURCE.set(Some(source));
}

fn drag_waits() -> bool {
    let waiting =
        SOURCE.with_borrow(|source| source.as_ref().and_then(|s| s.waiting.map(|w| (w, s.view))));
    let Some((waiting, view)) = waiting else {
        return false;
    };
    let since = match waiting {
        Waiting::Status(_, since) | Waiting::Finished(since) => since,
    };
    if since.elapsed() < std::time::Duration::from_secs(5) {
        return true;
    }
    match waiting {
        Waiting::Status(..) => log!("browser: drag over {view} refused, unanswered"),
        Waiting::Finished(_) => log!("browser: drag refused, unanswered"),
    }
    drag_leave();
    false
}

fn run(line: &str) -> bool {
    run_command(line).is_some()
}

fn run_command(line: &str) -> Option<()> {
    let mut words = line.split_whitespace();
    let action = words.next()?;
    let rest = line.get(action.len() + 1..).unwrap_or("");
    let none = 0;
    if crate::drive_wayland::on()
        && let Some(done) = crate::drive_wayland::run(action, line)
    {
        return done;
    }
    if let Some(done) = crate::woven2::drive::run(line) {
        return done.then_some(());
    }
    match action {
        "clickid" | "rightclickid" | "hoverid" => {
            if crate::drive_wayland::on() {
                return None;
            }
            let id = words.next()?;
            let Some(mark) = crate::woven2::drive::find(id) else {
                if !again() {
                    log!("browser: {action} {id} not painted");
                }
                return None;
            };
            let (x, y) = mark.center();
            let at = target_in(mark.view as xproto::Window, x.into(), y.into())?;
            log!("browser: {action} {} at {x:.0} {y:.0}", mark.id);
            match action {
                "hoverid" => hover(at),
                "rightclickid" => click(at, 3, none, false),
                _ => click(at, 1, none, false),
            }
        }
        "window" => {
            let number: usize = words.next()?.parse().ok()?;
            let browser = browser(number.checked_sub(1)?)?;
            let behind = match words.next() {
                None => false,
                Some("behind") => true,
                Some(_) => return None,
            };
            DRIVEN.set(number - 1);
            log!(
                "browser: drive window {number}{}",
                if behind { " behind" } else { "" }
            );
            if behind {
                return Some(());
            }
            let x = server()?;
            let (connection, root) = &*x;
            let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
            connection.configure_window(browser.window, &above).ok()?;
            let focus = connection.get_input_focus().ok()?.reply().ok()?.focus;
            if !within(connection, focus, browser.window) {
                let data = [2, x11rb::CURRENT_TIME, 0, 0, 0];
                let active = atom("_NET_ACTIVE_WINDOW")?;
                let message = xproto::ClientMessageEvent::new(32, browser.window, active, data);
                let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
                connection.send_event(false, *root, mask, message).ok()?;
                ACTIVATING.set(Some(browser.window));
            }
            connection.flush().ok()
        }
        "click" | "rightclick" | "middleclick" | "doubleclick" => {
            let (x, y) = point(&mut words)?;
            let at = target_at(x, y)?;
            let which = match action {
                "rightclick" => 3,
                "middleclick" => 2,
                _ => 1,
            };
            click(
                at,
                which,
                click_modifiers(words) | walk_control(action),
                false,
            )?;
            if action == "doubleclick" {
                click(at, 1, none, true)?;
            }
            Some(())
        }
        "sideclick" => {
            let (x, y) = point(&mut words)?;
            let at = target_at(x, y)?;
            let which = match words.next()? {
                "back" => 8,
                "forward" => 9,
                _ => return None,
            };
            click(at, which, none, false)
        }
        "clickkey" | "rightclickkey" | "doubleclickkey" => {
            let (x, y) = point(&mut words)?;
            let at = target_in_key(x, y)?;
            click(
                at,
                if action == "rightclickkey" { 3 } else { 1 },
                walk_control(action),
                false,
            )?;
            if action == "doubleclickkey" {
                click(at, 1, none, true)?;
            }
            Some(())
        }
        "dragover" | "dragdrop" => {
            let (x, y) = point(&mut words)?;
            let carried = words.next().map(|kind| {
                let value = line.splitn(5, ' ').nth(4).unwrap_or("");
                (kind, value)
            });
            drag_over(x, y, carried, action == "dragdrop")
        }
        "dragleave" => {
            drag_leave();
            Some(())
        }
        "dragkey" => {
            let (x, y) = point(&mut words)?;
            let (x2, y2) = point(&mut words)?;
            let at = target_in_key(x, y)?;
            let to = target_in_key(x2, y2)?;
            first_press(at, 1, false);
            button(at, 1, true, none)?;
            motion(target_in_key((x + x2) / 2., (y + y2) / 2.)?, button_mask(1))?;
            motion(to, button_mask(1))?;
            button(to, 1, false, button_mask(1))
        }
        "drag" => {
            let (x, y) = point(&mut words)?;
            let (x2, y2) = point(&mut words)?;
            let at = target_at(x, y)?;
            let to = Target {
                window: at.window,
                ..target_in(driven()?.window, x2, y2)?
            };
            let to = relative_to(to, at.window)?;
            watch_crossings(driven()?.window)?;
            MOVE_ASKED.set(false);
            WM_GRAB.set(WmGrab::None);
            first_press(at, 1, false);
            button(at, 1, true, none)?;
            motion(to, button_mask(1))?;
            go_on(Box::new(move |done| release_after_move(to, done)));
            Some(())
        }
        "press" | "dragto" | "release" | "rightpress" | "rightdragto" | "rightrelease" => {
            let (x, y) = point(&mut words)?;
            let (which, step) = match action.strip_prefix("right") {
                Some(step) => (3, step),
                None => (1, action),
            };
            let keys = click_modifiers(words);
            let held = button_mask(which) | keys;
            if step == "press" {
                let at = target_at(x, y)?;
                PRESSED.set(Some(at));
                first_press(at, which, false);
                return button(at, which, true, none | keys);
            }
            let to = target_in(driven()?.window, x, y)?;
            let to = match PRESSED.get() {
                Some(pressed) => relative_to(to, pressed.window)?,
                None => target_at(x, y)?,
            };
            if step == "dragto" {
                return motion(to, held);
            }
            PRESSED.set(None);
            button(to, which, false, held)
        }
        "move" => {
            let (x, y) = point(&mut words)?;
            motion(target_at(x, y)?, none)
        }
        "warp" => {
            let connection = server()?;
            let (connection, root) = &*connection;
            let (x, y) = match point(&mut words) {
                Some((x, y)) => {
                    let at = target_in(driven()?.window, x, y)?;
                    (at.root_x, at.root_y)
                }
                None => {
                    let screen = connection.setup().roots.iter().find(|s| s.root == *root)?;
                    (
                        screen.width_in_pixels as i16 - 1,
                        screen.height_in_pixels as i16 - 1,
                    )
                }
            };
            connection
                .warp_pointer(x11rb::NONE, *root, 0, 0, 0, 0, x, y)
                .ok()?;
            connection.flush().ok()
        }
        "scroll" | "scrollkey" => {
            let (x, y) = point(&mut words)?;
            let dy: f64 = words.next()?.parse().ok()?;
            let count: usize = words.next()?.parse().ok()?;
            let at = match action {
                "scrollkey" => target_in_key(x, y)?,
                _ => target_at(x, y)?,
            };
            if at.window == driven()?.window {
                for _ in 0..count.max(1) {
                    click(at, if dy > 0. { 5 } else { 4 }, none, false)?;
                }
                return Some(());
            }
            motion(at, none)?;
            let logical = |each: i16| px((f64::from(each) / scale()) as f32);
            let position = gpui::point(logical(at.x), logical(at.y));
            for _ in 0..count.max(1) {
                if !gpui_linux::drive_scroll(at.window, position, px(dy as f32)) {
                    click(at, if dy > 0. { 5 } else { 4 }, none, false)?;
                }
            }
            Some(())
        }
        "wheel" => {
            let (x, y) = point(&mut words)?;
            let dx: f64 = words.next()?.parse().ok()?;
            let at = target_at(x, y)?;
            for _ in 0..(dx.abs().round() as usize).max(1) {
                click(at, if dx > 0. { 6 } else { 7 }, none, false)?;
            }
            Some(())
        }
        "pageswipe" => {
            let (x, y) = point(&mut words)?;
            let back = match words.next()? {
                "back" => true,
                "forward" => false,
                _ => return None,
            };
            crate::swiped(driven()?.ui as usize as *mut c_void, x, y, back);
            Some(())
        }
        "key" => {
            let name = words.next()?;
            let words: Vec<_> = words.collect();
            let mut state = modifiers(words.iter().copied());
            let (ctrl, alt) = (u16::from(KeyButMask::CONTROL), u16::from(KeyButMask::MOD1));
            if name == "tab" && words.contains(&"ctrl") && !words.contains(&"cmd") {
                let option = if words.contains(&"alt") { alt } else { 0 };
                state = state & !alt | ctrl | option;
            }
            if words.contains(&"again") {
                let name = name.to_owned();
                press_again(Box::new(move || key(&name, state)));
            }
            key(name, state)
        }
        "keyonreturn" => {
            let key = format!("key {rest}");
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            go_on(Box::new(move |done| key_on_return(key, until, done)));
            Some(())
        }
        "flags" => {
            KEY_FLAGS.set(0);
            WALK.set(false);
            FLAGS.set(modifiers(words));
            hold_modifiers()
        }
        "keydown" => key_events(words.next()?, none, &[xproto::KEY_PRESS_EVENT]),
        "keyup" => key_events(words.next()?, none, &[xproto::KEY_RELEASE_EVENT]),
        "type" => rest.chars().try_for_each(|c| key(&c.to_string(), none)),
        "insert" => insert(rest),
        "ime" => {
            let (on, korean) = match words.next()? {
                "on" => (true, false),
                "ko" => (true, true),
                "off" => (false, false),
                _ => return None,
            };
            if on && crate::drive_wayland::on() {
                crate::drive_wayland::input_method()?;
            }
            IME_ON.set(on);
            KOREAN.set(korean);
            input_method_reset();
            Some(())
        }
        "fullscreen" => {
            unsafe { bc::bc_window_toggle_full_screen(driven_id()?) };
            Some(())
        }
        "maximize" => {
            let browser = driven()?;
            let maximized = maximized(browser.window)?;
            let x = server()?;
            let (connection, root) = &*x;
            let [state, vertical, horizontal] = [
                "_NET_WM_STATE",
                "_NET_WM_STATE_MAXIMIZED_VERT",
                "_NET_WM_STATE_MAXIMIZED_HORZ",
            ]
            .map(atom);
            let data = [u32::from(!maximized), vertical?, horizontal?, 1, 0];
            let message = xproto::ClientMessageEvent::new(32, browser.window, state?, data);
            let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            connection.send_event(false, *root, mask, message).ok()?;
            connection.flush().ok()
        }
        "desktop" => {
            let on = match words.next()? {
                "on" => 1,
                "off" => 0,
                "shell" => return desktop_shell(words.next() != Some("off")),
                _ => return None,
            };
            let showing = atom("_NET_SHOWING_DESKTOP")?;
            let x = server()?;
            let (connection, root) = &*x;
            let message = xproto::ClientMessageEvent::new(32, *root, showing, [on, 0, 0, 0, 0]);
            let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            connection.send_event(false, *root, mask, message).ok()?;
            connection.flush().ok()
        }
        "onscreen" => {
            let browser = driven()?;
            let x = server()?;
            let (connection, _) = &*x;
            let viewable = |window: xproto::Window| {
                connection
                    .get_window_attributes(window)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .is_some_and(|a| a.map_state == xproto::MapState::VIEWABLE)
            };
            let views = overlay_views();
            let on = (views.iter())
                .filter(|&&view| viewable(view as usize as u32))
                .count();
            let keyboard = match keyboard_window() {
                Some(Keyboard::Overlay(_)) => "overlay",
                Some(Keyboard::Browser(..)) => "window",
                None => "none",
            };
            log!(
                "browser: onscreen window {}, overlays {on} of {}, keyboard {keyboard}",
                u8::from(viewable(browser.window)),
                views.len()
            );
            Some(())
        }
        "placement" => {
            let browser = driven()?;
            let state = match maximized(browser.window)? {
                true => "maximized",
                false => "normal",
            };
            let [x, y, width, height] = frame(browser.window)?;
            log!("browser: placement {state} {x:.0} {y:.0} {width:.0} {height:.0}");
            Some(())
        }
        "resize" | "place" => {
            let browser = driven()?;
            let scale = scale();
            let numbers: Vec<f64> = words.map(|w| w.parse().ok()).collect::<Option<_>>()?;
            let aux = match (action, numbers.as_slice()) {
                ("resize", &[_, _]) => ConfigureWindowAux::new(),
                ("place", &[x, y, _, _]) => ConfigureWindowAux::new()
                    .x((x * scale) as i32)
                    .y((y * scale) as i32),
                _ => return None,
            };
            let [width, height] = [numbers[numbers.len() - 2], numbers[numbers.len() - 1]];
            let aux = aux
                .width((width * scale) as u32)
                .height((height * scale) as u32);
            let x = server()?;
            x.0.configure_window(browser.window, &aux).ok()?;
            resizing(browser.gpui as usize, width, height);
            x.0.flush().ok()
        }
        "order" => {
            let stacked = stacked()?;
            let mut order = String::new();
            for browser in &stacked {
                let name = name_of(browser);
                order += &format!(" {name}");
                let [x, y, width, height] = frame(browser.window)?;
                log!("browser: frame {name} {x:.0} {y:.0} {width:.0} {height:.0}");
            }
            let key = match keyboard_window() {
                Some(Keyboard::Browser(browser, _)) => name_of(&browser),
                _ => "none".to_string(),
            };
            log!("browser: order{order}, key {key}");
            Some(())
        }
        "stack" => stack(),
        "refocus" => {
            let browser = driven()?;
            let x = server()?;
            let (connection, _) = &*x;
            let focus = xproto::InputFocus::POINTER_ROOT;
            connection
                .set_input_focus(focus, browser.window, x11rb::CURRENT_TIME)
                .ok()?;
            let above = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
            connection.configure_window(browser.window, &above).ok()?;
            sync();
            log!("browser: drive refocused the browser window");
            Some(())
        }
        "front" => {
            let driven = driven().map(|b| b.id);
            let describe = |browser: Option<Browser>| match browser {
                Some(b) if Some(b.id) == driven => "driven".to_string(),
                Some(b) => name_of(&b),
                None => "none".to_string(),
            };
            let first = describe(stacked()?.first().copied());
            let key = match keyboard_window() {
                Some(Keyboard::Browser(browser, _)) => describe(Some(browser)),
                Some(Keyboard::Overlay(_)) => "none".to_string(),
                None => focused_own_window().unwrap_or_else(|| "none".to_string()),
            };
            log!("browser: front {first}, main {key}, key {key}, ax focused {key}, ax main {key}");
            Some(())
        }
        "layout" => {
            let browser = driven()?;
            let [_, _, width, height] = frame(browser.window)?;
            let pages = pages(browser.id, width, height).unwrap_or_default();
            let ring = ring(browser.id, height).unwrap_or_default();
            log!(
                "browser: layout content {width:.0}x{height:.0}, GPUIView 0,0 {width:.0}x{height:.0}{pages}{ring}"
            );
            log!(
                "browser: layout buttons {}",
                buttons(browser.id).unwrap_or_default()
            );
            if let Some(dialog) = dialog(browser.id) {
                log!("browser: layout child {dialog}");
            }
            let [left, top, ..] = frame(browser.window)?;
            let views = overlay_views().into_iter().map(|view| view as usize as u32);
            for view in views.chain(popups(browser.window).unwrap_or_default()) {
                let [x, y, width, height] = frame(view)?;
                log!(
                    "browser: layout child {:.0},{:.0} {width:.0}x{height:.0}",
                    x - left,
                    y - top
                );
            }
            log!(
                "browser: layout keyboard {}",
                keyboard_page(browser.id, height)
            );
            log!(
                "browser: layout full screen {}",
                full_screen(browser.window)? as u8
            );
            Some(())
        }
        "title" => {
            let title = key_title()?;
            log!("browser: key window titled {title}");
            Some(())
        }
        "pasteboard" => {
            if ask_clipboard().is_some() {
                return Some(());
            }
            let cx = CX.with_borrow(Clone::clone)?;
            let text = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
            log!("browser: pasteboard text {}", text.unwrap_or_default());
            Some(())
        }
        "menu" | "menubar" => {
            let menus = MENUS.with_borrow(|menus| menus.build());
            if action == "menubar" {
                let menu = menus.iter().find(|menu| menu.name.as_ref() == rest)?;
                let mut titles = Vec::new();
                let mut add = |item: &MenuItem, prefix: &str| {
                    if let MenuItem::Action {
                        name,
                        checked,
                        disabled,
                        ..
                    } = item
                    {
                        let mut title = format!("{prefix}{name}");
                        title += if *checked { " (checked)" } else { "" };
                        title += if *disabled { " (disabled)" } else { "" };
                        titles.push(title);
                    }
                };
                for item in &menu.items {
                    match item {
                        MenuItem::Submenu(sub) => {
                            let prefix = format!("{} › ", sub.name);
                            sub.items.iter().for_each(|inner| add(inner, &prefix));
                        }
                        _ => add(item, ""),
                    }
                }
                log!("browser: menu bar {rest}: {}", titles.join(", "));
                return Some(());
            }
            let MenuItem::Action { action, .. } = menu_item(&menus, rest)? else {
                return None;
            };
            let handle = WINDOWS.with_borrow(|windows| {
                let id = driven_id()?;
                windows.iter().find(|w| w.id == id).map(|w| w.handle)
            })?;
            let cx = CX.with_borrow(Clone::clone)?;
            cx.update(|cx| {
                handle.update(cx, |_, window, cx| {
                    window.dispatch_action(action.boxed_clone(), cx)
                })
            })
            .ok()
        }
        "choose" => {
            let title = CString::new(rest).ok()?;
            let in_dialog = || {
                CX.with_borrow(Clone::clone)
                    .is_some_and(|cx| cx.update(|cx| browser::dialog::choose(rest, cx)))
            };
            (menu_window::choose(title.as_ptr())
                || in_dialog()
                || unsafe { platform::host_choose(title.as_ptr()) })
            .then_some(())
        }
        "dismiss" => menu_window::dismiss().then_some(()),
        "agentspace" => {
            let agent = words.next()?;
            let name = rest.get(agent.len() + 1..)?.trim();
            (!name.is_empty()).then_some(())?;
            let (agent_c, name_c) = (CString::new(agent).ok()?, CString::new(name).ok()?);
            let space = unsafe {
                bc::bc_space_create_for_agent(name_c.as_ptr(), agent_c.as_ptr(), name_c.as_ptr(), 0)
            };
            log!("browser: made space {space} for agent {agent}");
            Some(())
        }
        "agentmayact" => {
            let agent = words.next()?;
            let tab: bc::bc_id = words.next()?.parse().ok()?;
            let what = words.next().unwrap_or("navigate");
            let (agent_c, what_c) = (CString::new(agent).ok()?, CString::new(what).ok()?);
            let mut reason = [0 as std::ffi::c_char; 256];
            let mut failure = 0;
            let may = unsafe {
                bc::bc_agent_may_act(
                    agent_c.as_ptr(),
                    tab,
                    what_c.as_ptr(),
                    reason.as_mut_ptr(),
                    reason.len(),
                    &mut failure,
                )
            };
            log!("browser: agent {agent} may act on {tab}: {}", may as u8);
            if !may {
                let reason = unsafe { std::ffi::CStr::from_ptr(reason.as_ptr()) }.to_string_lossy();
                log!("browser: agent {agent} refused {tab}: {reason}");
            }
            Some(())
        }
        "agentopen" => {
            let agent = words.next()?;
            let url = words.next()?;
            let (agent_c, url_c) = (CString::new(agent).ok()?, CString::new(url).ok()?);
            let tab = unsafe { bc::bc_agent_open_tab(agent_c.as_ptr(), 0, url_c.as_ptr()) };
            (tab != 0).then_some(())?;
            log!("browser: agent {agent} opened {tab}");
            Some(())
        }
        "agentnavigate" => {
            let agent = words.next()?;
            let tab: bc::bc_id = words.next()?.parse().ok()?;
            let url = words.next()?;
            let (agent_c, url_c) = (CString::new(agent).ok()?, CString::new(url).ok()?);
            let went = unsafe { bc::bc_agent_navigate(agent_c.as_ptr(), tab, url_c.as_ptr()) };
            log!("browser: agent {agent} navigated {tab}: {}", went as u8);
            Some(())
        }
        "agentrelease" => {
            let agent = words.next()?;
            let tab: bc::bc_id = words.next()?.parse().ok()?;
            let agent_c = CString::new(agent).ok()?;
            let released = unsafe { bc::bc_agent_release_tab(agent_c.as_ptr(), tab) };
            log!("browser: agent {agent} released {tab}: {}", released as u8);
            Some(())
        }
        "agentdisconnect" => {
            let agent = words.next()?;
            let agent_c = CString::new(agent).ok()?;
            let ended = unsafe { bc::bc_agent_disconnected(agent_c.as_ptr()) };
            log!("browser: agent {agent} disconnected, {ended} sessions ended");
            Some(())
        }
        "takeback" => {
            let tab: bc::bc_id = words.next()?.parse().ok()?;
            let took = unsafe { bc::bc_tab_take_back(tab) };
            log!("browser: took back {tab}: {}", took as u8);
            Some(())
        }
        "age" => {
            let seconds: f64 = words.next()?.parse().ok()?;
            unsafe { bc::bc_age_tabs_for_testing(seconds) };
            Some(())
        }
        "battery" => {
            let percent: i32 = words.next()?.parse().ok()?;
            let plugged = match words.next()? {
                "plugged" => true,
                "unplugged" => false,
                _ => return None,
            };
            unsafe { bc::bc_battery_for_testing(percent, plugged) };
            Some(())
        }
        "pair" => {
            let tab: u64 = words.next()?.parse().ok()?;
            let kind = match words.next()? {
                "pin" => bc::BC_PAIR_PIN,
                "confirm" => bc::BC_PAIR_CONFIRM,
                "passkey" => bc::BC_PAIR_PASSKEY,
                _ => return None,
            };
            unsafe { bc::bc_tab_pair_for_testing(tab, kind as i32) };
            Some(())
        }
        "pip" => mini_player_command(words),
        "hold" => {
            let step = words.next()?;
            let (x, y) = point(&mut words)?;
            match step {
                "press" | "dragto" | "release" => hold_window(driven()?.window, "held", step, x, y),
                _ => None,
            }
        }
        _ => None,
    }
}

fn mini_player() -> Option<xproto::Window> {
    let browser = driven()?;
    let x = server()?;
    let (connection, root) = &*x;
    let client = !connection.setup().resource_id_mask;
    let (state, above) = (atom("_NET_WM_STATE")?, atom("_NET_WM_STATE_ABOVE")?);
    let floats = |window: xproto::Window| {
        (connection
            .get_property(false, window, state, xproto::AtomEnum::ATOM, 0, 64)
            .ok())
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|property| Some(property.value32()?.any(|each| each == above)))
        .unwrap_or(false)
    };
    let ours = |window: xproto::Window| {
        window & client == browser.window & client
            && ((text_property(window, "_NET_WM_NAME"))
                .is_some_and(|title| title.eq_ignore_ascii_case("Picture in Picture"))
                || floats(window))
            && (connection.get_window_attributes(window).ok())
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|a| a.map_state == xproto::MapState::VIEWABLE)
    };
    let tops = connection.query_tree(*root).ok()?.reply().ok()?.children;
    (tops.into_iter())
        .map(|top| client_in(connection, top))
        .find(|&window| ours(window))
}

fn mini_player_command<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<()> {
    let Some(window) = mini_player() else {
        log!("browser: pip none");
        return Some(());
    };
    let action = words.next();
    let Some(action) = action else {
        let [x, y, width, height] = frame(window)?;
        log!("browser: pip at {x:.0} {y:.0} {width:.0} {height:.0}");
        watch_mini_player(window);
        return Some(());
    };
    let (x, y) = point(&mut words)?;
    if let "press" | "dragto" | "release" = action {
        return hold_window(window, "pip", action, x, y);
    }
    let at = target_in(window, x, y)?;
    match action {
        "doubleclick" => {
            click(at, 1, 0, false)?;
            click(at, 1, 0, true)
        }
        "wheel" => {
            let notches: i32 = words.next()?.parse().ok()?;
            let state = click_modifiers(words);
            for _ in 0..notches.unsigned_abs() {
                click(at, if notches > 0 { 5 } else { 4 }, state, false)?;
            }
            Some(())
        }
        _ => None,
    }
}

fn hold_window(window: xproto::Window, what: &str, step: &str, x: f64, y: f64) -> Option<()> {
    let server = server()?;
    let (connection, root) = &*server;
    let fake = |kind: u8, button: u8, (x, y): (i16, i16)| xtest_event(kind, button, x, y);
    if step == "press" {
        let at = target_in(window, x, y)?;
        let was = connection.query_pointer(*root).ok()?.reply().ok()?;
        let back = (was.root_x, was.root_y);
        fake(xproto::MOTION_NOTIFY_EVENT, 0, (at.root_x, at.root_y))?;
        let under = connection.query_pointer(*root).ok()?.reply().ok()?.child;
        if !within(connection, window, under) {
            log!("browser: {what} press: another window is over it there");
            return fake(xproto::MOTION_NOTIFY_EVENT, 0, back);
        }
        first_press(at, 1, false);
        let held = HeldPip {
            x,
            y,
            root: (at.root_x, at.root_y),
            back,
            frame: frame(window)?,
        };
        PIP_HELD.set(Some(held));
        return fake(xproto::BUTTON_PRESS_EVENT, 1, (at.root_x, at.root_y));
    }
    let held = PIP_HELD.get()?;
    let scale = scale();
    let to = (
        held.root.0 + ((x - held.x) * scale).round() as i16,
        held.root.1 + ((y - held.y) * scale).round() as i16,
    );
    fake(xproto::MOTION_NOTIFY_EVENT, 0, to)?;
    if step == "dragto" {
        return Some(());
    }
    if to != held.root {
        for _ in 0..20 {
            if frame(window)? != held.frame {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            fake(xproto::MOTION_NOTIFY_EVENT, 0, (to.0 + 1, to.1))?;
            fake(xproto::MOTION_NOTIFY_EVENT, 0, to)?;
        }
    }
    PIP_HELD.set(None);
    fake(xproto::BUTTON_RELEASE_EVENT, 1, to)?;
    for _ in 0..20 {
        if !pointer_held_elsewhere()? {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let [left, top, width, height] = frame(window)?;
    log!("browser: {what} at {left:.0} {top:.0} {width:.0} {height:.0}");
    fake(xproto::MOTION_NOTIFY_EVENT, 0, held.back)
}

fn pointer_held_elsewhere() -> Option<bool> {
    let server = server()?;
    let (connection, root) = &*server;
    let grab = connection.grab_pointer(
        false,
        *root,
        EventMask::NO_EVENT,
        xproto::GrabMode::ASYNC,
        xproto::GrabMode::ASYNC,
        x11rb::NONE,
        x11rb::NONE,
        x11rb::CURRENT_TIME,
    );
    let status = grab.ok()?.reply().ok()?.status;
    if status == xproto::GrabStatus::SUCCESS {
        connection.ungrab_pointer(x11rb::CURRENT_TIME).ok()?;
        connection.flush().ok()?;
    }
    Some(status == xproto::GrabStatus::ALREADY_GRABBED)
}

#[derive(Clone, Copy)]
struct HeldPip {
    x: f64,
    y: f64,
    root: (i16, i16),
    back: (i16, i16),
    frame: [f64; 4],
}

fn watch_mini_player(window: xproto::Window) {
    static WATCHER: OnceLock<Option<Arc<RustConnection>>> = OnceLock::new();
    static SCALE: AtomicU64 = AtomicU64::new(0);
    SCALE.store(scale().to_bits(), Ordering::Relaxed);
    let watcher = WATCHER.get_or_init(|| {
        let (connection, screen) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let connection = Arc::new(connection);
        let reader = connection.clone();
        std::thread::spawn(move || {
            while let Ok(event) = reader.wait_for_event() {
                match event {
                    Event::ConfigureNotify(e) => {
                        let Some(at) = (reader.translate_coordinates(e.window, root, 0, 0).ok())
                            .and_then(|cookie| cookie.reply().ok())
                        else {
                            continue;
                        };
                        let scale = f64::from_bits(SCALE.load(Ordering::Relaxed));
                        let [x, y] = [at.dst_x, at.dst_y].map(|n| f64::from(n) / scale);
                        let [width, height] = [e.width, e.height].map(|n| f64::from(n) / scale);
                        log!("browser: pip at {x:.0} {y:.0} {width:.0} {height:.0}");
                    }
                    Event::UnmapNotify(_) | Event::DestroyNotify(_) => log!("browser: pip gone"),
                    _ => {}
                }
            }
        });
        Some(connection)
    });
    let Some(connection) = watcher else { return };
    let aux = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    if let Ok(cookie) = connection.change_window_attributes(window, &aux) {
        cookie.ignore_error();
    }
    connection.flush().ok();
}

fn relative_to(to: Target, window: xproto::Window) -> Option<Target> {
    let x = server()?;
    let (connection, root) = &*x;
    let at = connection
        .translate_coordinates(*root, window, to.root_x, to.root_y)
        .ok()?
        .reply()
        .ok()?;
    Some(Target {
        window,
        x: at.dst_x,
        y: at.dst_y,
        ..to
    })
}

#[cfg(test)]
mod tests {
    use super::{WmGrab, await_uncovered, wm_grab_after, xproto, xtest_delay, xtest_verdict};
    use std::time::{Duration, Instant};

    #[test]
    fn ime_ko_composes_a_syllable_at_a_time_from_a_2_set_keyboard() {
        use super::{Syllable, korean_key, syllable_text};
        let typed = |keys: &str| {
            let mut committed = String::new();
            let mut syllable: Syllable = [None; 3];
            for key in keys.chars() {
                let (commit, next, taken) = korean_key(syllable, &key.to_string());
                assert!(taken, "{key} wasn't taken");
                committed += &commit.unwrap_or_default();
                syllable = next;
            }
            (committed, syllable)
        };
        let (committed, syllable) = typed("dkssudgktpdy");
        assert_eq!(
            (committed.as_str(), syllable_text(syllable).as_str()),
            ("안녕하세", "요")
        );
        let (committed, syllable) = typed("gksrmf");
        assert_eq!(
            (committed.as_str(), syllable_text(syllable).as_str()),
            ("한", "글")
        );
        let (commit, syllable, taken) = korean_key(syllable, "backspace");
        assert_eq!(
            (commit, syllable_text(syllable).as_str(), taken),
            (None, "그", true)
        );
        let (commit, syllable, taken) = korean_key(syllable, "escape");
        assert_eq!(
            (commit.as_deref(), syllable, taken),
            (Some("그"), [None; 3], false)
        );
        assert_eq!(korean_key([None; 3], "escape"), (None, [None; 3], false));
        assert_eq!(syllable_text(typed("k").1), "ㅏ");
    }

    #[test]
    fn a_press_waits_for_an_input_only_window_over_the_point_to_go() {
        let later = Instant::now() + Duration::from_secs(60);
        let mut pauses = 0;
        let mut answers = [Some(0x20001b), Some(0x20001b), None].into_iter();
        let waited = await_uncovered(later, || answers.next().flatten(), || pauses += 1);
        assert_eq!(waited, Ok(2));
        assert_eq!(pauses, 2);
        let mut pauses = 0;
        assert_eq!(await_uncovered(later, || None, || pauses += 1), Ok(0));
        assert_eq!(pauses, 0);
        let past = Instant::now();
        assert_eq!(
            await_uncovered(past, || Some(0x20001b), || {}),
            Err(0x20001b)
        );
    }

    #[test]
    fn a_window_move_waits_for_the_window_managers_grab_and_its_end() {
        use xproto::{NotifyDetail as Detail, NotifyMode as Mode};
        let (leave, enter) = (true, false);
        let after = |now, leave, mode, detail| wm_grab_after(now, leave, mode, detail);
        let taken = after(WmGrab::None, leave, Mode::GRAB, Detail::VIRTUAL);
        assert!(taken == WmGrab::Taken);
        assert!(after(taken, enter, Mode::UNGRAB, Detail::VIRTUAL) == WmGrab::GivenBack);
        let taken = after(WmGrab::None, leave, Mode::NORMAL, Detail::NONLINEAR);
        assert!(taken == WmGrab::Taken);
        assert!(after(taken, leave, Mode::GRAB, Detail::NONLINEAR) == WmGrab::Taken);
        assert!(after(taken, enter, Mode::NORMAL, Detail::NONLINEAR) == WmGrab::GivenBack);
        assert!(after(WmGrab::None, leave, Mode::NORMAL, Detail::INFERIOR) == WmGrab::None);
        assert!(after(WmGrab::Taken, enter, Mode::NORMAL, Detail::INFERIOR) == WmGrab::Taken);
        assert!(after(WmGrab::None, enter, Mode::UNGRAB, Detail::VIRTUAL) == WmGrab::None);
        assert!(after(WmGrab::None, leave, Mode::UNGRAB, Detail::VIRTUAL) == WmGrab::None);
    }

    fn outputs(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn xtest_presses_never_share_a_millisecond() {
        assert!(xtest_delay(xproto::BUTTON_PRESS_EVENT) >= 1);
        for kind in [
            xproto::BUTTON_RELEASE_EVENT,
            xproto::MOTION_NOTIFY_EVENT,
            xproto::KEY_PRESS_EVENT,
            xproto::KEY_RELEASE_EVENT,
        ] {
            assert_eq!(xtest_delay(kind), 0);
        }
    }

    #[test]
    fn xtest_drives_only_a_checks_own_display() {
        let headless = || Ok(());
        let desktop = || Err("sway's outputs aren't all headless".to_string());
        assert!(xtest_verdict("xvfb", &outputs(&["screen"]), headless).is_ok());
        assert!(xtest_verdict("wayland-1", &outputs(&["HEADLESS-1"]), headless).is_ok());
        assert!(xtest_verdict("wayland-1", &outputs(&["XWAYLAND0"]), headless).is_ok());
        assert!(xtest_verdict("", &outputs(&["screen"]), headless).is_err());
        assert!(xtest_verdict("xvfb", &outputs(&["eDP-1", "HDMI-1"]), headless).is_err());
        assert!(xtest_verdict("xvfb", &outputs(&["XWAYLAND0"]), headless).is_err());
        assert!(xtest_verdict("xvfb", &[], headless).is_err());
        assert!(xtest_verdict("wayland-1", &outputs(&["XWAYLAND0"]), desktop).is_err());
        assert!(xtest_verdict("wayland-1", &outputs(&["DP-1"]), headless).is_err());
    }
}
