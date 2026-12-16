use super::*;
use browser::bc_safe;

pub(crate) const WINDOW_SIZE: (f64, f64) = (1280., 800.);

pub(crate) fn open_browser_window(
    ui_view: *mut c_void,
    after: Option<*mut c_void>,
    own: Option<Own>,
    saved: Option<usize>,
    at: Option<bc_safe::Rect>,
) -> Option<bc_safe::Id> {
    let frames = if after.is_none() || saved.is_some() {
        saved_frames()
    } else {
        Vec::new()
    };
    let frame = match own {
        Some(Own::Little { .. }) => Some(at.unwrap_or_else(little_frame)),
        _ if at.is_some() => at.map(|at| placed(at).unwrap_or(at)),
        _ => frames.get(saved.unwrap_or(0)).copied().and_then(placed),
    };
    let bounds = frame.unwrap_or_else(|| {
        let (mut width, mut height) = WINDOW_SIZE;
        let (mut x, mut y) = (0., 0.);
        match after {
            Some(after) => unsafe {
                platform::host_cascaded(after, &mut x, &mut y, &mut width, &mut height)
            },
            None => (x, y) = platform::centered(width, height),
        }
        bc_safe::Rect {
            x,
            y,
            width,
            height,
        }
    });
    let window = match (own, saved) {
        (Some(Own::Private(profile)), _) => bc_safe::window_open_private(bounds, ui_view, profile),
        (Some(Own::Little { profile, .. }), _) => {
            bc_safe::window_open_little(bounds, ui_view, profile)
        }
        (Some(Own::Blank(profile) | Own::SignIn(profile)), _) => {
            bc_safe::window_open_blank(bounds, ui_view, profile)
        }
        (None, Some(index)) => bc_safe::window_open_saved(index, bounds, ui_view),
        (None, None) => bc_safe::window_open(bounds, ui_view),
    };
    (window != 0).then_some(window)
}

#[allow(unused_variables)]
fn maximize(id: bc_safe::Id, ui_view: *mut c_void) {
    #[cfg(target_os = "windows")]
    unsafe {
        platform::host_maximize_window(ui_view)
    };
    #[cfg(target_os = "linux")]
    bc_safe::window_toggle_maximized(id);
}

pub(crate) fn saved_frames() -> Vec<bc_safe::Rect> {
    bc_safe::saved_window_frames()
}

pub(crate) fn placed(saved: bc_safe::Rect) -> Option<bc_safe::Rect> {
    let saved = Frame {
        x: saved.x,
        y: saved.y,
        width: saved.width,
        height: saved.height,
    };
    let frame = window_frames::place(saved, &screens())?;
    Some(bc_safe::Rect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    })
}

pub(crate) fn screens() -> Vec<Frame> {
    let count = unsafe { platform::host_screens(std::ptr::null_mut(), 0) };
    let mut screens = vec![0.; count * 4];
    let count = unsafe { platform::host_screens(screens.as_mut_ptr(), count) };
    (screens.as_chunks::<4>().0.iter())
        .take(count)
        .map(|&[x, y, width, height]| Frame {
            x,
            y,
            width,
            height,
        })
        .collect()
}

pub(crate) fn log_frame(id: bc_safe::Id, ui_view: *mut c_void) {
    let (mut x, mut y, mut width, mut height) = (0., 0., 0., 0.);
    if unsafe { platform::host_window_frame(ui_view, &mut x, &mut y, &mut width, &mut height) } {
        log!("browser: window {id} frame {x:.0} {y:.0} {width:.0} {height:.0}");
    }
}

pub(crate) fn open_window_after(id: bc_safe::Id, cx: &mut App) -> Option<bc_safe::Id> {
    let from = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.id == id).cloned())?;
    let private = from
        .private
        .then(|| bc_safe::space_profile(bc_safe::window_space(id)));
    if private == Some(0) {
        return None;
    }
    open_window(Some(from), private.map(Own::Private), cx)
}

thread_local! {
    static DRAWN_BEFORE_SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(crate) fn drawn_before_shown() -> Option<Instant> {
    DRAWN_BEFORE_SHOWN.get()
}

pub(crate) fn open_window(
    from: Option<BrowserWindow>,
    own: Option<Own>,
    cx: &mut App,
) -> Option<bc_safe::Id> {
    open_window_as(from, own, None, None, cx)
}

pub(crate) fn open_window_at(
    from: Option<BrowserWindow>,
    at: Option<bc_safe::Rect>,
    cx: &mut App,
) -> Option<bc_safe::Id> {
    open_window_as(from, None, None, at, cx)
}

pub(crate) fn open_window_as(
    from: Option<BrowserWindow>,
    own: Option<Own>,
    saved: Option<usize>,
    at: Option<bc_safe::Rect>,
    cx: &mut App,
) -> Option<bc_safe::Id> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(Own::Private(profile)) = own
        && crate::temporary::reserved(profile, cx)
    {
        return None;
    }
    #[cfg(not(target_os = "linux"))]
    let ui_view = unsafe { platform::host_ui_view() };
    #[cfg(target_os = "linux")]
    let ui_view = gpui_linux::new_host_window().unwrap_or(0) as usize as *mut c_void;
    let after = from.as_ref().map(|from| from.ui_view);
    let id = open_browser_window(ui_view, after, own, saved, at)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if let Some(Own::Private(profile)) = own {
        crate::temporary::private_opened(profile, id);
    }
    if let Some(index) =
        window_frames::saved_at(from.is_none(), own.is_none() && at.is_none(), saved)
        && bc_safe::saved_window_maximized(index)
    {
        maximize(id, ui_view);
    }
    #[cfg(target_os = "linux")]
    let (ui_view, wayland_size) = {
        let (surface, width, height) = bc_safe::window_wayland_surface(id);
        match surface.is_null() {
            true => (ui_view, None),
            false => (surface, Some(size(px(width as f32), px(height as f32)))),
        }
    };
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    unsafe {
        platform::host_window_opened(ui_view, id)
    };
    #[cfg(target_os = "linux")]
    crate::drive::window_made(id, ui_view);
    let from_shell = from.as_ref().and_then(|from| from.shell.upgrade());
    let own_space = own.map(|own| (bc_safe::window_space(id), own));
    if let Some(from) = from.as_ref().filter(|_| saved.is_none()) {
        let width = bc_safe::window_sidebar_width(from.id);
        bc_safe::window_set_sidebar_width(id, width);
    }
    #[cfg(target_os = "macos")]
    gpui_macos::open_next_window_in(ui_view);
    #[cfg(target_os = "windows")]
    gpui_windows::open_next_window_in(ui_view);
    #[cfg(target_os = "linux")]
    match wayland_size {
        Some(_) => gpui_linux::open_next_window_in_surface(ui_view, 0, 0),
        None => gpui_linux::open_next_window_in(ui_view as usize as u32),
    }
    let options = WindowOptions {
        window_background: WindowBackgroundAppearance::Transparent,
        #[cfg(target_os = "linux")]
        window_bounds: wayland_size
            .map(|size| gpui::WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size))),
        ..Default::default()
    };
    let window = cx.open_window(options, |window, cx| {
        woven_ui::probe::register(window, "browser", cx);
        let shell = cx.new(|cx| {
            cx.observe_window_bounds(window, move |shell: &mut Shell, window, cx| {
                let viewport = window.viewport_size();
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                shell.bounds_changed(cx);
                if let Some(frame) = shell.window_page_frame(viewport) {
                    set_frames(id, shell, frame, viewport);
                    shell.full_screen_step("laid", viewport);
                }
                #[cfg(target_os = "linux")]
                {
                    frames::round_window(ui_view);
                    panels::place(ui_view);
                    overlays::place_dialog(ui_view);
                    menu_window::resized(ui_view);
                    popovers::resized(ui_view);
                    link_preview_window::resized(ui_view);
                    reveal_window::place(ui_view);
                }
            })
            .detach();
            #[cfg(target_os = "linux")]
            system::watch_activation(window, ui_view, wayland_size.is_some(), cx);
            #[cfg(target_os = "linux")]
            if wayland_size.is_none() {
                drops::take(ui_view);
            }
            let engine = Rc::new(Engine {
                window: id,
                ui_view,
                view: ns_view(window),
                videos: RefCell::default(),
            });
            match (&from_shell, own_space) {
                (from, Some((space, Own::Private(profile)))) => {
                    let mut shell =
                        Shell::private_window(engine, space, private_name(profile), profile, cx);
                    if let Some(from) = from {
                        shell.hear_extensions_from(from, cx);
                    }
                    shell
                }
                (_, Some((space, Own::Blank(profile)))) => {
                    Shell::blank_window(engine, space, profile, cx)
                }
                (_, Some((space, Own::SignIn(profile)))) => {
                    Shell::sign_in_window(engine, space, profile, cx)
                }
                (from, Some((space, Own::Little { profile, home }))) => {
                    Shell::little_window(engine, space, home, profile, from.as_ref(), cx)
                }
                (Some(from), None) if saved.is_some() => Shell::seeded_behind(from, engine, cx),
                (Some(from), None) => Shell::seeded_from(from, engine, cx),
                (None, None) => Shell::new(engine, cx),
            }
        });
        window.focus(&shell.focus_handle(cx), cx);
        let little = bc_safe::little_windows();
        shell.update(cx, |shell, cx| shell.set_little_windows(little, cx));
        CX.set(Some(cx.to_async()));
        if let Some(state) = SYNC_STATE.with_borrow_mut(Option::take) {
            settings::sync_changed(state, cx);
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        emoji::keep(cx);
        if saved.is_none() {
            update_app_later(shell::window_became_key(shell.downgrade()));
        }
        WINDOWS.with_borrow_mut(|windows| {
            windows.insert(
                if saved.is_some() { windows.len() } else { 0 },
                BrowserWindow {
                    id,
                    ui_view,
                    #[cfg(target_os = "linux")]
                    view: ns_view(window),
                    shell: shell.downgrade(),
                    handle: Window::window_handle(window),
                    children: Vec::new(),
                    private: matches!(own, Some(Own::Private(_))),
                    blank: matches!(own, Some(Own::Blank(_) | Own::SignIn(_))),
                    little: match own {
                        Some(Own::Little { home, .. }) => Some(home),
                        _ => None,
                    },
                    users_space: 0,
                    link: None,
                },
            )
        });
        if from_shell.is_none() {
            bc_safe::extensions_report();
        }
        let battery = BATTERY_SAVER.get();
        shell.update(cx, |shell, cx| shell.set_battery_saver(battery, cx));
        shell
    });
    let window = match window {
        Ok(window) => window,
        Err(error) => {
            log!("couldn't open the window: {error}");
            if from.is_none() {
                quit_because("the first window didn't open");
            } else {
                bc_safe::window_close(id);
            }
            return None;
        }
    };
    window
        .update(cx, |shell, window, _| {
            let viewport = window.viewport_size();
            set_frames(id, shell, shell.page_frame(viewport), viewport)
        })
        .ok();
    if let Some(from) = from.as_ref().filter(|_| own.is_none()) {
        let space = if saved.is_some() {
            bc_safe::window_space(id)
        } else {
            let space = bc_safe::window_space(from.id);
            bc_safe::window_show_space_empty(id, space);
            space
        };
        window
            .update(cx, |shell, _, cx| shell.set_space(space, cx))
            .ok();
    }
    let first = from.is_none() && !LAUNCHED.replace(true);
    let reopening = from.is_none() && own.is_none() && !first;
    let restored = first && restore_spaces(id, window, cx);
    if reopening {
        reopen_spaces(id);
    }
    #[cfg(target_os = "linux")]
    let full_screen_later =
        restored && wayland_size.is_some() && bc_safe::window_is_full_screen(id);
    #[cfg(not(target_os = "linux"))]
    let full_screen_later = false;
    if full_screen_later {
        bc_safe::window_toggle_full_screen(id);
        log!("browser: window back windowed until its UI shows");
    }
    if let Some(Own::Little { .. }) = own {
        unsafe { platform::host_set_window_little(ui_view, !browser::motion::still(cx)) };
    }
    #[cfg(target_os = "macos")]
    let drawn = !first
        && cx
            .update_window(window.into(), |_, window, cx| window.draw_and_present(cx))
            .is_ok();
    #[cfg(not(target_os = "macos"))]
    let drawn = false;
    match (&from, saved) {
        (Some(from), Some(_)) => unsafe {
            platform::host_show_window_behind(ui_view, from.ui_view)
        },
        _ => unsafe { platform::host_show_window(ui_view) },
    }
    DRAWN_BEFORE_SHOWN.set(drawn.then(Instant::now));
    if first {
        cx.defer(bring_onboarding_to_front);
    }
    log_frame(id, ui_view);
    if !first {
        finish_opening(id, ui_view, window, true, saved.is_none(), own, cx);
        return Some(id);
    }
    log!("browser: window on screen at {:.1} ms", unsafe {
        platform::host_since_launch()
    });
    let open = move |cx: &mut App| {
        finish_opening(id, ui_view, window, false, false, own, cx);
        if restored {
            open_saved_windows(cx);
        }
        start_updates(cx);
    };
    OVERLAYS.set(Some(Box::new(open)));
    let pending = Rc::new(Cell::new(true));
    let finish = {
        let pending = pending.clone();
        move |cx: &mut App| {
            if !pending.replace(false) {
                return;
            }
            cx.spawn(async move |cx| {
                unsafe { platform::host_close_launch_window() };
                log_always!("browser: UI shown at {:.1} ms", unsafe {
                    platform::host_since_launch()
                });
                if full_screen_later && !bc_safe::window_is_full_screen(id) {
                    bc_safe::window_toggle_full_screen(id);
                }
                cx.update(overlays_now);
                cx.update(bring_onboarding_to_front);
                cx.update(agents_core::start);
                if browser::woven2_onboarding::is_open() {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    cx.update(bring_onboarding_to_front);
                }
            })
            .detach();
        }
    };
    let on_frame = finish.clone();
    let handle = window;
    window
        .update(cx, |_, window, _| {
            window.on_next_frame(move |window, _| {
                log!("browser: first frame at {:.1} ms", unsafe {
                    platform::host_since_launch()
                });
                let next = move |window: &mut Window| {
                    window.on_next_frame(move |_, cx| cx.defer(on_frame))
                };
                match FINISHED_LAUNCHING.get() {
                    true => next(window),
                    false => AFTER_LAUNCH.set(Some(Box::new(move |cx| {
                        handle.update(cx, |_, window, _| next(window)).ok();
                    }))),
                }
            })
        })
        .ok();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(500))
            .await;
        cx.update(finish)
    })
    .detach();
    Some(id)
}

thread_local! {
    pub(crate) static FINISHED_LAUNCHING: Cell<bool> = const { Cell::new(false) };
    pub(crate) static AFTER_LAUNCH: RefCell<Option<Box<dyn FnOnce(&mut App)>>> = const { RefCell::new(None) };
    pub(crate) static OVERLAYS: RefCell<Option<Box<dyn FnOnce(&mut App)>>> = const { RefCell::new(None) };
}

thread_local! {
    static LAUNCHED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn keeps_running_without_window() -> bool {
    cfg!(target_os = "macos")
}

pub(crate) fn reopen_window(from: &str, cx: &mut App) {
    let open = WINDOWS.with_borrow(|windows| windows.iter().any(BrowserWindow::regular));
    if open || !keeps_running_without_window() || !LAUNCHED.get() || bc_safe::quitting() {
        return;
    }
    log!("browser: no window left, so {from} opens one with the Spaces as they were");
    open_window(None, None, cx);
}

fn reopen_spaces(window: bc_safe::Id) {
    if bc_safe::window_restore(window) {
        leave_agent_space(window);
        log!("browser: window {window} reopened with the Spaces as they were");
        return;
    }
    log!("browser: window {window} reopened with no Spaces kept");
    let home = bc_safe::spaces()
        .into_iter()
        .find(|&space| bc_safe::space_agent(space).is_empty());
    let space = home.unwrap_or_else(|| create_space("Space 1", 0));
    bc_safe::window_show_space(window, space);
}

pub(crate) fn overlays_now(cx: &mut App) {
    if let Some(open) = OVERLAYS.take() {
        open(cx);
    }
}

pub(crate) fn with_overlays(show: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    match OVERLAYS.with_borrow(Option::is_some) {
        true => cx.defer(move |cx| {
            log!("browser: overlays opened for a shortcut");
            overlays_now(cx);
            show(cx);
        }),
        false => show(cx),
    }
}

fn engine(
    id: bc_safe::Id,
    ui_view: *mut c_void,
    window: WindowHandle<Shell>,
    cx: &mut App,
) -> Rc<Engine> {
    let view = (window.update(cx, |_, window, _| ns_view(window))).unwrap_or(std::ptr::null_mut());
    Rc::new(Engine {
        window: id,
        ui_view,
        view,
        videos: RefCell::default(),
    })
}

pub(crate) fn finish_opening(
    id: bc_safe::Id,
    ui_view: *mut c_void,
    window: WindowHandle<Shell>,
    seeded: bool,
    ui_keyboard: bool,
    own: Option<Own>,
    cx: &mut App,
) {
    let Ok(shell) = window.entity(cx) else {
        return;
    };
    let weak = shell.downgrade();
    let look = move |cx: &App| {
        let shell = weak.upgrade()?;
        Some((shell.read(cx).window_fill(), shell.read(cx).palette()))
    };
    let prompt = offer::open(
        id,
        Rc::new(OfferHost { ui_view }),
        move |cx| look(cx).unwrap_or_default(),
        cx,
    );
    if let Some(view) = prompt.and_then(|prompt| prompt.update(cx, |_, w, _| ns_view(w)).ok()) {
        let (right, top) = (offer::RIGHT.into(), offer::TOP.into());
        unsafe { platform::host_add_offer(ui_view, view, right, top) };
        make_room(view, Level::Popover);
        let selected = shell.read(cx).selected();
        offer::tab_shown(id, selected, cx);
    }
    let woven = woven2::open(
        id,
        shell.clone(),
        engine(id, ui_view, window, cx),
        ui_view,
        cx,
    );
    let children: Vec<AnyWindowHandle> = prompt.map(Into::into).into_iter().chain(woven).collect();
    WINDOWS.with_borrow_mut(|windows| {
        if let Some(window) = windows.iter_mut().find(|window| window.id == id) {
            window.children = children;
        }
    });
    log!("browser: window opened {id}");
    #[cfg(target_os = "linux")]
    crate::active_window::window_opened();
    match own {
        Some(Own::Private(profile)) => {
            log!("browser: private window opened {id} profile {profile}")
        }
        Some(Own::Little { profile, home }) => {
            log!("browser: little window opened {id} profile {profile} home {home}")
        }
        Some(Own::Blank(profile)) => log!("browser: blank window opened {id} profile {profile}"),
        Some(Own::SignIn(profile)) => log!("browser: sign-in window opened {id} profile {profile}"),
        None => {}
    }
    if own.is_some() {
        shell.update(cx, |shell, cx| shell.update_title(cx));
    }
    if seeded {
        if ui_keyboard && let Ok(view) = window.update(cx, |_, window, _| ns_view(window)) {
            focus_ui(id, view, false);
        }
        return;
    }
    unsafe {
        platform::host_take_drops(dragged);
        platform::host_watch_key_window(key_window_changed);
        #[cfg(target_os = "macos")]
        browser::text_input::set_window_has_keyboard(|window| {
            platform::host_window_is_key(ns_view(window))
        });
        platform::host_watch_full_screen(full_screen_changed);
        platform::host_watch_window_main(window_main_changed);
        platform::host_watch_swipes(swiped);
        platform::host_watch_option_taps(option_tapped);
        #[cfg(not(target_os = "linux"))]
        platform::host_watch_ui_keyboard(ui_keyboard_left);
        platform::host_watch_resigning_active(resigning_active);
        platform::host_watch_active(became_active);
        #[cfg(not(target_os = "linux"))]
        platform::host_watch_session_lock(session_locked);
    }
    settings::woven2::restore_mini();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let prefs = browser::shell::quick::Preferences::load();
        #[cfg(target_os = "macos")]
        {
            let (text, modifier) = prefs.watcher();
            unsafe {
                platform::host_selection_actions(text, modifier, text_selected, select_region);
            }
        }
        cx.set_global(prefs);
    }
    follow_reduce_motion(cx);
    if let Some((on, off)) = platform::caret_blink() {
        browser::text_input::set_caret_blink(on, off);
    }
    update_app_later(follow_clock);
    browser::shell::follow_scroll_bars(cx);
    #[cfg(not(target_os = "linux"))]
    unsafe {
        platform::host_watch_reduce_motion(reduce_motion_changed)
    };
    #[cfg(target_os = "linux")]
    {
        reduce_motion::watch(cx);
        session_lock::watch(cx);
    }
    if let Some(view) = woven2::open_modal(cx) {
        make_room(view, Level::Popover);
    }
    use browser::lazy_window::when_asked;
    when_asked::<tab_switcher::TabSwitcher>(
        |cx| {
            if let Some(switcher) = tab_switcher::open(Rc::new(TabSwitcherHost), cx)
                && let Ok(view) = switcher.update(cx, |_, window, _| ns_view(window))
            {
                let radius = tab_switcher::RADIUS.into();
                elevate(TAB_SWITCHER, Level::Modal);
                let dismissed = tab_switcher_dismissed;
                unsafe { platform::host_add_overlay(TAB_SWITCHER, view, radius, dismissed) };
                make_room(view, Level::Modal);
            }
        },
        cx,
    );
    let opener: boost_editor::Opener = Rc::new(|cx| {
        let editor = boost_editor::open(Rc::new(BoostEditorHost), cx)?;
        let view = editor.update(cx, |_, window, _| ns_view(window)).ok()?;
        elevate(BOOST_EDITOR, Level::Modal);
        unsafe {
            platform::host_add_overlay(BOOST_EDITOR, view, 0., boost_editor_dismissed);
            platform::host_set_overlay_shrink(BOOST_EDITOR);
            grows_small(BOOST_EDITOR);
        }
        Some(editor)
    });
    boost_editor::open_when_asked(opener, cx);
    when_asked::<dialog::Dialog>(
        |cx| {
            if let Some(dialog) = dialog::open(Rc::new(DialogHost), cx)
                && let Ok(view) = dialog.update(cx, |_, window, _| ns_view(window))
            {
                unsafe { platform::host_add_dialog(view) };
            }
        },
        cx,
    );
    let look = |cx: &App| {
        let shell = WINDOWS.with_borrow(|windows| windows.first().map(|w| w.shell.clone()));
        let shell = shell?.upgrade()?;
        Some((shell.read(cx).window_fill(), shell.read(cx).palette()))
    };
    let toast_host = Rc::new(ToastHost {
        view: Cell::new(std::ptr::null_mut()),
    });
    when_asked::<toast::Toast>(
        {
            let toast_host = toast_host.clone();
            move |cx| {
                if let Some(toast) = toast::open(
                    toast_host.clone(),
                    move |cx| look(cx).map(|(_, palette)| palette).unwrap_or_default(),
                    cx,
                ) && let Ok(view) = toast.update(cx, |_, window, _| ns_view(window))
                {
                    toast_host.view.set(view);
                    TOAST_VIEW.set(view);
                    unsafe { platform::host_add_toast(view) };
                }
            }
        },
        cx,
    );
    show_archive_note(cx);
    when_asked::<browser::foot_bar::FootBar>(
        |cx| {
            let palette = |window: u64, cx: &App| {
                let shell = WINDOWS.with_borrow(|windows| {
                    (windows.iter().find(|w| w.id == window)).map(|w| w.shell.clone())
                });
                Some(shell?.upgrade()?.read(cx).palette())
            };
            if let Some(foot_bar) = browser::foot_bar::open(
                Rc::new(FootBarHost),
                move |window, cx| palette(window, cx).unwrap_or_default(),
                cx,
            ) && let Ok(view) = foot_bar.update(cx, |_, window, _| ns_view(window))
            {
                unsafe { platform::host_add_foot_bar(view) };
            }
        },
        cx,
    );
    when_asked::<browser::mini_bar::MiniBar>(
        |cx| {
            if let Some(bar) = browser::mini_bar::open(Rc::new(MiniBarHost), cx)
                && let Ok(view) = bar.update(cx, |_, window, _| ns_view(window))
            {
                unsafe { platform::host_add_mini_bar(view, browser::mini_bar::MARGIN.into()) };
            }
        },
        cx,
    );
    when_asked::<capture::Capture>(
        move |cx| {
            if let Some(capture) = capture::open(Rc::new(CaptureHost { toast: toast_host }), cx)
                && let Ok(view) = capture.update(cx, |_, window, _| ns_view(window))
            {
                unsafe { platform::host_add_capture(view, capture_dismissed) };
            }
        },
        cx,
    );
    LINK_PREVIEWS.set(true);
    when_asked::<link_preview::LinkPreview>(
        |cx| {
            let host = Rc::new(LinkPreviewHost {
                holder: Cell::new(std::ptr::null_mut()),
                over: Cell::new(0),
            });
            let mut holder = std::ptr::null_mut();
            if let Some(preview) = link_preview::open(host.clone(), cx)
                && let Ok(view) = preview.update(cx, |_, window, _| ns_view(window))
            {
                holder = unsafe { platform::host_add_link_preview(view, link_preview_dismissed) };
                host.holder.set(holder);
            }
            LINK_PREVIEWS.set(!holder.is_null());
        },
        cx,
    );
    when_asked::<site_controls::SiteControls>(
        |cx| {
            let host = Rc::new(SiteControlsHost {
                view: Cell::new(std::ptr::null_mut()),
            });
            if let Some(panel) = site_controls::open(host.clone(), cx)
                && let Ok(view) = panel.update(cx, |_, window, _| ns_view(window))
            {
                host.view.set(view);
                elevate(SITE_CONTROLS, Level::Popover);
                unsafe { platform::host_add_site_controls(view, site_controls_dismissed) };
            }
        },
        cx,
    );
    when_asked::<menu::ContextMenu>(
        |cx| {
            if let Some(menu) = menu::open(Rc::new(MenuHost), cx)
                && let Ok(view) = menu.update(cx, |_, window, _| ns_view(window))
            {
                unsafe {
                    platform::host_add_menu_window(view, menu_pointer, menu_dismissed, menu_choose)
                };
                #[cfg(target_os = "macos")]
                unsafe {
                    platform::host_menu_window_on_undo(crate::hosts::menu_undo)
                };
            }
        },
        cx,
    );
    let margin = f64::from(browser::elevation::WINDOW_MARGIN);
    when_asked::<tooltip::Tooltip>(
        move |cx| {
            if let Some(tip) = tooltip::open(Rc::new(TooltipHost), cx)
                && let Ok(view) = tip.update(cx, |_, window, _| fading_view(window))
            {
                unsafe { platform::host_add_tooltip(view, margin, tooltip_away) };
            }
        },
        cx,
    );
    when_asked::<link_target::LinkTarget>(
        move |cx| {
            if let Some(target) = link_target::open(
                Rc::new(LinkTargetHost),
                move |cx| look(cx).unwrap_or_default(),
                cx,
            ) && let Ok(view) = target.update(cx, |_, window, _| fading_view(window))
            {
                unsafe { platform::host_add_link_target(view, margin, link_pointer) };
            }
        },
        cx,
    );
    drop_targets::open(cx);
}

pub(crate) fn make_room(view: *mut c_void, level: Level) {
    #[cfg(target_os = "windows")]
    {
        let margin = level.panel_margin();
        let (above, sides, below) = (margin.above, margin.sides, margin.below);
        unsafe { platform::host_set_shadow_margin(view, above.into(), sides.into(), below.into()) };
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (view, level);
}

pub(crate) fn elevate(overlay: c_int, level: Level) {
    let shadow = level.host_shadow();
    unsafe {
        platform::host_set_overlay_elevation(
            overlay,
            shadow.outline_opacity,
            shadow.outline_radius,
            shadow.shadow_opacity,
            shadow.shadow_radius,
            shadow.shadow_drop,
        )
    };
}

pub(crate) unsafe extern "C" fn window_closed(_: *mut c_void, id: bc_safe::Id) {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    crate::temporary::closed(id);
    let (window, left) = WINDOWS.with_borrow_mut(|windows| {
        let index = windows.iter().position(|window| window.id == id);
        (index.map(|index| windows.remove(index)), windows.len())
    });
    let own = window.as_ref().is_some_and(|window| !window.regular());
    let regular = WINDOWS.with_borrow(|windows| windows.iter().any(BrowserWindow::regular));
    if let Some(window) = window {
        if !own && !regular && !bc_safe::quitting() {
            save_launch_frame(window.ui_view);
        }
        let popup = crate::little_ilo::popup_window_closed(id);
        if window.little.is_some() && !popup {
            save_little_size(window.ui_view);
        }
        unsafe { platform::host_forget_window(window.ui_view) };
        woven2::closed(id);
        update_app(|cx| {
            dialog::window_closed(id, cx);
            offer::window_closed(id, cx);
            broom_host::window_closed(id, cx);
            for child in window.children {
                child.update(cx, |_, window, _| window.remove_window()).ok();
            }
            if let Some(front) = WINDOWS.with_borrow(|windows| windows.first().cloned()) {
                front
                    .shell
                    .update(cx, |shell, cx| shell.became_key(cx))
                    .ok();
            } else if !bc_safe::quitting() {
                crate::menu_bar::without_window(cx);
            }
            if browser::woven2_onboarding::is_open() {
                browser::woven2_onboarding::bring_to_front(cx);
            }
        });
    }
    log!("browser: window closed {id}");
    if left == 0 || (!own && !regular) {
        match browser::woven2_onboarding::is_open() {
            true => log!("browser: onboarding is open, so closing the last window doesn't quit"),
            false if keeps_running_without_window() => {
                log!("browser: the last window closed, and the app keeps running without one")
            }
            false => quit_because("the last window closed"),
        }
    }
}

pub(crate) fn bring_onboarding_to_front(cx: &mut App) {
    if !browser::woven2_onboarding::bring_to_front(cx) {
        return;
    }
    #[cfg(target_os = "macos")]
    for window in cx.windows() {
        if let Some(window) = window.downcast::<woven_ui::onboarding::OnboardingView>() {
            _ = window.update(cx, |_, window, _| unsafe {
                platform::host_raise_window(browser_windows::ns_view(window));
            });
        }
    }
}

pub(crate) fn onboarding_ended(cx: &mut App) {
    if bc_safe::quitting() || WINDOWS.with_borrow(|w| w.iter().any(BrowserWindow::regular)) {
        return;
    }
    let left = WINDOWS.with_borrow(|windows| windows.first().map(|window| window.id));
    match (left.and_then(|left| open_window_after(left, cx)))
        .or_else(|| open_window(None, None, cx))
    {
        Some(opened) => log!("browser: onboarding ended without a window, so opened {opened}"),
        None => quit_because("onboarding ended and no window could open"),
    }
}

pub(crate) fn bring_browser_to_front(space: Option<u64>, cx: &mut App) {
    let front = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned());
    let Some(front) = front else {
        return;
    };
    if let Some(space) = space {
        bc_safe::window_show_space(front.id, space);
    }
    unsafe { platform::host_activate(front.ui_view) };
    front
        .shell
        .update(cx, |shell, cx| shell.became_key(cx))
        .ok();
    log!("browser: window {} in front after onboarding", front.id);
}

const PICKER_FROM: f64 = 0.05;

fn grows_small(overlay: c_int) {
    platform::overlay_moves_small(overlay, PICKER_FROM);
}
