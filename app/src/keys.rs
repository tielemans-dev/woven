use super::*;

pub(crate) fn focus_ui(window: bc::bc_id, view: *mut c_void, until_page: bool) {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let tell_core = || {
        if until_page {
            bc_safe::window_ui_holds_keyboard(window)
        } else {
            bc_safe::window_ui_takes_keyboard(window)
        }
    };
    #[cfg(target_os = "windows")]
    tell_core();
    unsafe { platform::host_focus(view) };
    #[cfg(target_os = "linux")]
    tell_core();
    #[cfg(target_os = "macos")]
    let _ = (window, until_page);
}

pub(crate) fn keystroke(key: &bc::bc_key) -> String {
    let text = |text: *const c_char| match text.is_null() {
        true => Default::default(),
        false => unsafe { CStr::from_ptr(text) }.to_string_lossy(),
    };
    shell::page_keystroke(&text(key.key), &text(key.latin_key), key.modifiers)
}

pub(crate) fn run_page_shortcut(tab: bc::bc_id, key: *const bc::bc_key, reserved: bool) -> bool {
    let peeked = match link_preview_key(tab, key, reserved) {
        Some(link_preview::Key::Taken) => return true,
        Some(link_preview::Key::Page) => return false,
        Some(link_preview::Key::Run(command)) => Some(command),
        None => None,
    };
    let key = unsafe { &*key };
    let keystroke = keystroke(key);
    let cx = CX.with_borrow(Clone::clone);
    let command = peeked.or_else(|| {
        cx.and_then(|cx| {
            cx.try_read_global(|keys: &shell::UserKeys, _| keys.command_for(&keystroke, reserved))
        })
        .flatten()
    });
    let Some(command) = command else {
        return reserved
            && !key.editing
            && matches!(keystroke.as_str(), "cmd-z" | "ctrl-z")
            && CX.with_borrow(Clone::clone).is_some_and(|cx| {
                cx.try_read_global(|keys: &shell::UserKeys, _| keys.command_for(&keystroke, false))
                    == Some(Some(Command::Undo))
            })
            && update_tab_window(tab, |shell, cx| {
                shell.undo_offer_visible(cx) && shell.run_for_page(Command::Undo, cx)
            })
            .unwrap_or(false);
    };
    if command.ignores_key_repeat() && unsafe { platform::host_key_repeated() } {
        return true;
    }
    if matches!(command, Command::Undo | Command::Redo) && key.editing {
        return false;
    }
    #[cfg(target_os = "linux")]
    if reserved && command.opens_field() {
        gpui_linux::hold_keys(Some(&held_keystroke(key)));
    }
    update_tab_window(tab, |shell, cx| shell.run_for_page(command, cx)).unwrap_or(false)
}

thread_local! {
    pub(crate) static SECOND_PRESS: RefCell<shell::SecondPress> = RefCell::default();
    #[cfg(target_os = "linux")]
    static ANSWERING: RefCell<Option<gpui::Keystroke>> = const { RefCell::new(None) };
}

#[cfg(target_os = "linux")]
pub(crate) fn hold_keys_for_overlay() {
    ANSWERING.with_borrow(|key| gpui_linux::hold_keys(key.as_ref()));
}

pub(crate) unsafe extern "C" fn tab_key_before_page(
    _: *mut c_void,
    tab: bc::bc_id,
    key: *const bc::bc_key,
) -> bool {
    if browser::agents::pressing_key() {
        return false;
    }
    #[cfg(target_os = "linux")]
    crate::temporary::idle::page_input(tab);
    let cx = CX.with_borrow(Clone::clone);
    shell::page_key_answer(cx.as_ref(), || {
        #[cfg(target_os = "linux")]
        ANSWERING.set(Some(held_keystroke(unsafe { &*key })));
        let (kept, route) = key_before_page(tab, key);
        #[cfg(target_os = "linux")]
        ANSWERING.set(None);
        log_key(key, "before the page", route);
        #[cfg(target_os = "linux")]
        if kept {
            gpui_linux::answered_key(&held_keystroke(unsafe { &*key }));
        }
        #[cfg(target_os = "linux")]
        drive::page_key_answered();
        kept
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn held_keystroke(key: &bc::bc_key) -> gpui::Keystroke {
    let name = unsafe { CStr::from_ptr(key.key) }.to_string_lossy();
    let has = |flag| key.modifiers & flag != 0;
    let modifiers = gpui::Modifiers {
        control: has(bc::BC_MODIFIER_CONTROL),
        alt: has(bc::BC_MODIFIER_ALT),
        shift: has(bc::BC_MODIFIER_SHIFT),
        platform: has(bc::BC_MODIFIER_META),
        function: false,
    };
    shell::web_keystroke(&name, modifiers)
}

#[cfg(target_os = "linux")]
pub(crate) fn give_held_keys(view: *mut c_void) {
    if gpui_linux::give_held_keys(view) {
        bc_safe::drop_held_keys();
        return;
    }
    let mut held: Vec<gpui::Keystroke> = Vec::new();
    bc_safe::give_held_keys(|keys| {
        held.extend(keys.iter().map(held_keystroke));
    });
    let Some(cx) = CX.with_borrow(Clone::clone).filter(|_| !held.is_empty()) else {
        return;
    };
    log!("browser: held {} key events for GPUIPanel", held.len());
    let app = cx.clone();
    cx.foreground_executor()
        .spawn(async move {
            app.update(|cx| {
                let overlay = cx.windows().into_iter().find(|window| {
                    window
                        .update(cx, |_, window, _| ns_view(window) == view)
                        .unwrap_or(false)
                });
                if let Some(overlay) = overlay {
                    let typed = |_: gpui::AnyView, window: &mut Window, cx: &mut App| {
                        for keystroke in held {
                            window.dispatch_keystroke(keystroke, cx);
                        }
                    };
                    overlay.update(cx, typed).ok();
                }
            })
        })
        .detach();
}

pub(crate) unsafe extern "C" fn held_keys_unclaimed(_: *mut c_void) {
    unsafe { platform::host_release_held_keys() };
}

pub(crate) unsafe extern "C" fn tab_key_unhandled(
    _: *mut c_void,
    tab: bc::bc_id,
    key: *const bc::bc_key,
) -> bool {
    if browser::agents::pressing_key() {
        return false;
    }
    let cx = CX.with_borrow(Clone::clone);
    shell::page_key_answer(cx.as_ref(), || {
        SECOND_PRESS.with_borrow_mut(|second| second.declined(&keystroke(unsafe { &*key })));
        let (taken, route) = match run_page_shortcut(tab, key, false) {
            true if link_preview_holds(tab) => (true, "link preview"),
            true => (true, "shortcut"),
            false => (false, "nothing"),
        };
        log_key(key, "the page didn't keep", route);
        taken
    })
}

pub(crate) unsafe extern "C" fn tab_focus_leaving(
    _: *mut c_void,
    tab: bc::bc_id,
    reverse: bool,
) -> bool {
    update_tab_window(tab, |shell, cx| shell.tab_focus_leaving(tab, reverse, cx)).unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn composing_surface(window: bc::bc_id) -> Option<*mut c_void> {
    match window {
        0 => Some(APP_TEXT_SURFACE.get()).filter(|surface| !surface.is_null()),
        window => ui_view_of(window),
    }
}

#[cfg(target_os = "linux")]
pub(crate) unsafe extern "C" fn ui_composed(
    _: *mut c_void,
    window: bc::bc_id,
    text: *const c_char,
) {
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    if let Some(surface) = composing_surface(window) {
        gpui_linux::compose_embedded(surface, &text);
    }
}

#[cfg(target_os = "linux")]
pub(crate) unsafe extern "C" fn ui_committed(
    _: *mut c_void,
    window: bc::bc_id,
    text: *const c_char,
) {
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    if let Some(surface) = composing_surface(window) {
        gpui_linux::commit_embedded(surface, &text);
    }
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_compose(
    hwnd: *mut c_void,
    text: *const c_char,
    start: usize,
    end: usize,
    selected: bool,
) -> bool {
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    gpui_windows::drive_compose(hwnd, &text, selected.then_some(start..end))
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_commit(hwnd: *mut c_void, text: *const c_char) -> bool {
    gpui_windows::drive_commit(hwnd, &unsafe { CStr::from_ptr(text) }.to_string_lossy())
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_marked(
    hwnd: *mut c_void,
    start: *mut usize,
    length: *mut usize,
) -> bool {
    let Some(marked) = gpui_windows::marked_range(hwnd) else {
        return false;
    };
    unsafe {
        *start = marked.start;
        *length = marked.len();
    }
    true
}

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_fingers(
    hwnd: *mut c_void,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    phase: c_int,
) -> bool {
    let phase = match phase {
        0 => gpui::TouchPhase::Started,
        1 => gpui::TouchPhase::Moved,
        _ => gpui::TouchPhase::Ended,
    };
    gpui_windows::drive_fingers(hwnd, x, y, gpui::point(gpui::px(dx), gpui::px(dy)), phase)
}
