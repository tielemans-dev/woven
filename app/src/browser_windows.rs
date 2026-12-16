use super::*;

#[derive(Clone)]
pub(crate) struct BrowserWindow {
    pub(crate) id: bc::bc_id,
    pub(crate) ui_view: *mut c_void,
    #[cfg(target_os = "linux")]
    pub(crate) view: *mut c_void,
    pub(crate) shell: WeakEntity<Shell>,
    pub(crate) handle: AnyWindowHandle,
    pub(crate) children: Vec<AnyWindowHandle>,
    pub(crate) private: bool,
    pub(crate) little: Option<bc::bc_id>,
    pub(crate) blank: bool,
    pub(crate) users_space: bc::bc_id,
    pub(crate) link: Option<String>,
}

impl BrowserWindow {
    pub(crate) fn regular(&self) -> bool {
        !self.private && self.little.is_none() && !self.blank
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Own {
    Private(bc::bc_id),
    Little { profile: bc::bc_id, home: bc::bc_id },
    Blank(bc::bc_id),
    SignIn(bc::bc_id),
}

pub(crate) fn front() -> (bc::bc_id, *mut c_void) {
    WINDOWS.with_borrow(|windows| {
        windows.first().map_or((0, std::ptr::null_mut()), |window| {
            (window.id, window.ui_view)
        })
    })
}

pub(crate) fn ui_view_of(window: bc::bc_id) -> Option<*mut c_void> {
    WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == window).map(|w| w.ui_view))
}

pub(crate) extern "C" fn full_screen_changed(ui_view: *mut c_void, entered: bool) {
    let id = window_with_view(ui_view);
    update_app_later(move |cx| {
        update_window_in(id, cx, |shell, cx| shell.set_full_screen(entered, cx));
    });
}

pub(crate) extern "C" fn swiped(ui_view: *mut c_void, x: f64, y: f64, back: bool) -> bool {
    let at = point(px(x as f32), px(y as f32));
    update_window(window_with_view(ui_view), |shell, cx| {
        shell.swiped(at, back, cx)
    })
    .unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub(crate) extern "C" fn edit_field(
    view: *mut c_void,
    action: *const c_char,
    perform: bool,
) -> bool {
    use woven_text_input::EditCommand::*;
    if action.is_null() || view.is_null() {
        return false;
    }
    // SAFETY: AppKit supplies the NUL-terminated name of the menu selector for this call.
    let command = match unsafe { CStr::from_ptr(action) }.to_bytes() {
        b"undo:" => Undo,
        b"redo:" => Redo,
        b"cut:" => Cut,
        b"copy:" => Copy,
        b"paste:" => Paste,
        b"pasteAndMatchStyle:" => PasteAndMatchStyle,
        b"delete:" => Delete,
        b"selectAll:" => SelectAll,
        b"uppercaseWord:" => Uppercase,
        b"lowercaseWord:" => Lowercase,
        b"capitalizeWord:" => Capitalize,
        _ => return false,
    };
    try_update_app(|cx| {
        cx.windows().into_iter().any(|handle| {
            if let Some(settings) = handle.downcast::<woven_ui::settings::SettingsView>() {
                settings
                    .update(cx, |settings, window, cx| {
                        ns_view(window) == view
                            && (command.route(perform, window, cx)
                                || settings.edit_field(command, perform, window, cx))
                    })
                    .unwrap_or(false)
            } else {
                handle
                    .update(cx, |_, window, cx| {
                        ns_view(window) == view && command.route(perform, window, cx)
                    })
                    .unwrap_or(false)
            }
        })
    })
    .unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub(crate) extern "C" fn find_selection(ui_view: *mut c_void, perform: bool) -> bool {
    let window = window_with_view(ui_view);
    try_update_app(|cx| woven2::find_selection(window, perform, cx)).unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub(crate) extern "C" fn text_selected(ui_view: *mut c_void, x: f64, y: f64) {
    let at = point(px(x as f32), px(y as f32));
    let window = window_with_view(ui_view);
    update_app_later(move |cx| {
        update_window_in(window, cx, |me, cx| me.selection_menu(at, cx));
    });
}
#[cfg(target_os = "macos")]
pub(crate) extern "C" fn select_region(ui_view: *mut c_void) {
    let window = window_with_view(ui_view);
    update_app_later(move |cx| {
        update_window_in(window, cx, |me, cx| me.lasso_hotkey(cx));
    });
}

pub(crate) extern "C" fn option_tapped(ui_view: *mut c_void) {
    update_window(window_with_view(ui_view), |shell, cx| {
        shell.option_tapped(cx)
    });
}

pub(crate) fn window_with_view(ui_view: *mut c_void) -> bc::bc_id {
    WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|window| window.ui_view == ui_view)
            .map_or(0, |window| window.id)
    })
}

pub(crate) fn shell_with_view(ui_view: *mut c_void) -> WeakEntity<Shell> {
    WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|window| window.ui_view == ui_view)
            .map_or_else(WeakEntity::new_invalid, |window| window.shell.clone())
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn handle_with_view(ui_view: *mut c_void) -> Option<AnyWindowHandle> {
    WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|window| window.ui_view == ui_view)
            .map(|window| window.handle)
    })
}

pub(crate) extern "C" fn key_window_changed(ui_view: *mut c_void) {
    let moved = WINDOWS.with_borrow_mut(|windows| {
        let index = windows
            .iter()
            .position(|window| window.ui_view == ui_view)?;
        (index > 0).then(|| {
            let window = windows.remove(index);
            windows.insert(0, window.clone());
            window
        })
    });
    if let Some(window) = moved {
        log!("browser: key window {}", window.id);
        update_app_later(shell::window_became_key(window.shell));
    }
}

pub(crate) extern "C" fn window_main_changed(ui_view: *mut c_void, main: bool) {
    update_app_later(move |cx| {
        let id = window_with_view(ui_view);
        if id == 0 {
            return;
        }
        log!("browser: window {id} main {main}");
        #[cfg(target_os = "linux")]
        if main {
            crate::temporary::idle::input(id);
        }
        _ = shell_with_view(ui_view).update(cx, |shell, cx| shell.set_window_main(main, cx));
        let handle = WINDOWS.with_borrow(|windows| {
            let window = windows.iter().find(|window| window.ui_view == ui_view)?;
            Some(window.handle)
        });
        if let Some(handle) = handle {
            _ = handle.update(cx, |_, window, _| {
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |_, _| log!("browser: window {id} drew main {main}"));
                    window.refresh();
                });
            });
        }
    });
}

pub(crate) extern "C" fn ui_keyboard_left(ui_view: *mut c_void) {
    ui_keyboard_left_in(window_with_view(ui_view));
}

pub(crate) fn ui_keyboard_left_in(id: bc::bc_id) {
    let opened = crate::shell::fields_opened();
    #[cfg(target_os = "windows")]
    let to_page = unsafe { crate::platform::host_app_active() };
    #[cfg(not(target_os = "windows"))]
    let to_page = true;
    let Some((handle, shell)) = WINDOWS.with(|windows| {
        let windows = windows.try_borrow().ok()?;
        let window = windows.iter().find(|window| window.id == id)?;
        Some((window.handle, window.shell.clone()))
    }) else {
        return;
    };
    update_app_later(move |cx| {
        crate::woven2::dismiss_popover(id, cx);
        handle
            .update(cx, |_, window, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.keyboard_left(opened, to_page, window, cx)
                    })
                    .ok()
            })
            .ok();
    });
}

pub(crate) fn update_shells(change: impl Fn(&mut Shell, &mut Context<Shell>)) {
    let Some(cx) = CX.with_borrow(Clone::clone) else {
        return;
    };
    cx.update(|cx| update_shells_in(cx, change));
}

pub(crate) fn update_shells_in(cx: &mut App, change: impl Fn(&mut Shell, &mut Context<Shell>)) {
    let shells: Vec<_> =
        WINDOWS.with_borrow(|windows| windows.iter().map(|window| window.shell.clone()).collect());
    for shell in shells {
        shell.update(cx, &change).ok();
    }
}

pub(crate) fn update_window<R>(
    id: bc::bc_id,
    change: impl FnOnce(&mut Shell, &mut Context<Shell>) -> R,
) -> Option<R> {
    let shell = WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|window| window.id == id)
            .map(|window| window.shell.clone())
    })?;
    let cx = CX.with_borrow(Clone::clone)?;
    cx.update(|cx| shell.update(cx, change).ok())
}

pub(crate) fn update_window_in<R>(
    id: bc::bc_id,
    cx: &mut App,
    change: impl FnOnce(&mut Shell, &mut Context<Shell>) -> R,
) -> Option<R> {
    let shell = WINDOWS.with_borrow(|windows| {
        windows
            .iter()
            .find(|window| window.id == id)
            .map(|window| window.shell.clone())
    })?;
    shell.update(cx, change).ok()
}

pub(crate) fn tab_window(tab: u64, cx: &App) -> Option<BrowserWindow> {
    let core = bc_safe::tab_window(tab);
    WINDOWS.with_borrow(|windows| {
        let shows = |window: &&BrowserWindow| {
            window
                .shell
                .upgrade()
                .is_some_and(|shell| shell.read(cx).shows(tab))
        };
        windows
            .iter()
            .find(|window| window.id == core)
            .or_else(|| windows.iter().find(shows))
            .or(windows.first())
            .cloned()
    })
}

pub(crate) fn update_tab_window<R>(
    tab: u64,
    change: impl FnOnce(&mut Shell, &mut Context<Shell>) -> R,
) -> Option<R> {
    let cx = CX.with_borrow(Clone::clone)?;
    cx.update(|cx| tab_window(tab, cx)?.shell.update(cx, change).ok())
}

pub(crate) fn update_app(change: impl FnOnce(&mut App)) {
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        cx.update(change);
    }
}

pub(crate) fn try_update_app(change: impl FnOnce(&mut App) -> bool) -> Option<bool> {
    let cx = CX.with_borrow(Clone::clone)?;
    if cx.is_updating() {
        return None;
    }
    Some(cx.update(change))
}

pub(crate) fn update_app_later(change: impl FnOnce(&mut App) + 'static) {
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        let executor = cx.foreground_executor().clone();
        executor.spawn(async move { cx.update(change) }).detach();
    }
}

pub(crate) fn fading_view(window: &mut Window) -> *mut c_void {
    let view = ns_view(window);
    #[cfg(target_os = "windows")]
    fade::attach(window, view);
    view
}

pub(crate) fn ns_view(window: &Window) -> *mut c_void {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::AppKit(handle)) => handle.ns_view.as_ptr(),
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as *mut c_void,
        Ok(RawWindowHandle::Xcb(handle)) => handle.window.get() as usize as *mut c_void,
        Ok(RawWindowHandle::Wayland(handle)) => handle.surface.as_ptr(),
        _ => panic!("the window has no native view"),
    }
}

pub(crate) fn set_page_frame(window: bc::bc_id, (frame, radius): (Bounds<Pixels>, f32)) {
    bc_safe::window_set_page_frame(window, rect(frame), f64::from(radius));
}

pub(crate) fn set_frames(
    window: bc::bc_id,
    shell: &Shell,
    page: (Bounds<Pixels>, f32),
    viewport: Size<Pixels>,
) {
    set_page_frame(window, page);
    let panel = shell.side_panel_page(viewport).unwrap_or_default();
    bc_safe::window_set_side_panel_frame(window, rect(panel));
}

pub(crate) fn rect(bounds: Bounds<Pixels>) -> bc::bc_rect {
    bc::bc_rect {
        x: f64::from(bounds.origin.x),
        y: f64::from(bounds.origin.y),
        width: f64::from(bounds.size.width),
        height: f64::from(bounds.size.height),
    }
}

#[cfg(target_os = "linux")]
pub(crate) unsafe extern "C" fn window_resized(
    _: *mut c_void,
    window: bc::bc_id,
    width: f64,
    height: f64,
) {
    let Some(ui_view) = ui_view_of(window).filter(|_| width >= 1. && height >= 1.) else {
        return;
    };
    let again = frames::size_of(ui_view) == Some([width, height]);
    gpui_linux::resize_embedded(ui_view, width as f32, height as f32);
    frames::sized(ui_view, [width, height]);
    if again {
        let viewport = gpui::size(gpui::px(width as f32), gpui::px(height as f32));
        update_app_later(move |cx| {
            update_window_in(window, cx, |shell, cx| {
                shell.bounds_changed(cx);
                if let Some(frame) = shell.window_page_frame(viewport) {
                    set_frames(window, shell, frame, viewport);
                    shell.full_screen_step("laid", viewport);
                }
            });
        });
    }
}

#[cfg(target_os = "linux")]
pub(crate) unsafe extern "C" fn window_activated(_: *mut c_void, window: bc::bc_id) {
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        let app = cx.clone();
        let later = async move {
            if let Some(ui_view) = ui_view_of(window) {
                link_preview_window::took_keyboard(ui_view);
                key_window_changed(ui_view);
            }
            app.update(|cx| open_onboarding_on_activation(window, cx));
        };
        cx.foreground_executor().spawn(later).detach();
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) unsafe extern "C" fn window_option_tapped(_: *mut c_void, window: bc::bc_id) {
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        let later = async move { update_window(window, |shell, cx| shell.option_tapped(cx)) };
        cx.foreground_executor().spawn(later).detach();
    }
}
