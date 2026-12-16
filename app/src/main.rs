#![cfg_attr(target_os = "windows", allow(non_snake_case))]

#[cfg(engine_header_mismatch)]
compile_error!(env!("ENGINE_HEADER_MISMATCH"));

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use browser::bc_safe;
#[cfg(target_os = "linux")]
use browser::flatpak;
use browser::little_launch;
use browser::shell::{
    self, Archived, BarTab, Browser, Command, Download, DownloadAction, DownloadState, Extension,
    ExtensionAction, ExtensionCommand, FilePreview, Folders, MediaAction, MenuEntry, Page,
    PagePicture, Shell, SidePanel, Split, Trouble, Volume, WindowButton,
};
use browser::theme::Appearance;
use browser::widevine::Widevine;
use browser::window_frames::{self, Frame};
use browser::{
    account, boost_editor, capture, dialog, elevation::Level, launch, launch_picture, link_preview,
    link_target, log, log_always, log_in, menu, offer, passwords, site_controls, tab_switcher,
    toast, tooltip, updates, zoom_hud,
};
use gpui::{
    AnyWindowHandle, App, ApplicationHandle, AsyncApp, Bounds, Context, Focusable, Image,
    ImageFormat, KeyBinding, Menu, Pixels, Point, SharedString, Size, WeakEntity, Window,
    WindowBackgroundAppearance, WindowHandle, WindowOptions, point, prelude::*, px, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "linux")]
#[path = "../platform/linux/active_window.rs"]
mod active_window;
mod agents_core;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/awake.rs"]
mod awake;
mod awake_host;
mod bar_picks_host;
mod bc_api;
mod browser_windows;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/clock.rs"]
mod clock;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/corners.rs"]
mod corners;
mod daily_count_host;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/drive.rs"]
mod drive;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/drive_drags.rs"]
mod drive_drags;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/drive_menus.rs"]
mod drive_menus;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/drive_wayland.rs"]
mod drive_wayland;
mod drop_targets;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/drops.rs"]
mod drops;
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[path = "../platform/linux/emoji.rs"]
mod emoji;
#[cfg(target_os = "windows")]
#[path = "../platform/windows/fade.rs"]
mod fade;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/first_run_window.rs"]
mod first_run_window;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/floats.rs"]
mod floats;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/frames.rs"]
mod frames;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/held_escape.rs"]
mod held_escape;
mod import_host;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/link_preview_window.rs"]
mod link_preview_window;
mod link_rules_host;
mod little_sites_host;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/menu_outside.rs"]
mod menu_outside;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/menu_window.rs"]
mod menu_window;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/motion.rs"]
mod motion;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/needs_you.rs"]
mod needs_you;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/overlays.rs"]
mod overlays;
#[cfg(target_os = "linux")]
#[cfg(target_os = "linux")]
#[path = "../platform/linux/panels.rs"]
mod panels;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/popovers.rs"]
mod popovers;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/previews.rs"]
mod previews;
mod recent_host;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/reduce_motion.rs"]
mod reduce_motion;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/reveal_window.rs"]
mod reveal_window;
mod safe_start_host;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/session_lock.rs"]
mod session_lock;
mod settings;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/shadows.rs"]
mod shadows;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/system.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "../platform/linux/window_buttons.rs"]
mod window_buttons;
use browser_windows::*;
mod window_opening;
mod woven2;
use window_opening::*;
mod engine;
use engine::*;
mod tabs;
use tabs::*;
mod spaces;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod temporary;
use spaces::*;
mod pages;
use pages::*;
mod downloads;
use downloads::*;
mod extensions;
use extensions::*;
mod profile_data;
use profile_data::*;
mod agent_events;
use agent_events::*;
mod links;
use links::*;
mod link_cards;
mod little_ilo;
mod sign_in_close;
use little_ilo::*;
mod keys;
use keys::*;
mod menu_bar;
use menu_bar::*;
mod hosts;
use hosts::*;
mod bar_host;
#[cfg(not(target_os = "linux"))]
mod drive_events_host;
mod needs_you_host;
use bar_host::*;
mod link_preview_host;
use link_preview_host::*;
mod capture_host;
use capture_host::*;
mod updates_host;
use updates_host::*;
mod quitting;
mod scripting_host;
use quitting::*;
mod ad_block_host;
mod battery_saver_host;
use battery_saver_host::*;
mod translate_host;
use translate_host::{tab_language, tab_translate_texts};
mod boosts_host;
mod broom_host;
use boosts_host::{tab_boost_zap_ended, tab_boost_zapped};

use browser::bc;

mod platform;

thread_local! {
    static CX: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
    static APP: RefCell<Option<ApplicationHandle>> = const { RefCell::new(None) };
    static WINDOWS: RefCell<Vec<BrowserWindow>> = const { RefCell::new(Vec::new()) };
    static LAUNCH_LINKS: RefCell<Option<Vec<String>>> = const { RefCell::new(Some(Vec::new())) };
    static UPDATE_NOTES: RefCell<Option<String>> = const { RefCell::new(None) };
    static SYNC_STATE: RefCell<Option<account::State>> = const { RefCell::new(None) };
    static MENUS: RefCell<Menus> = RefCell::default();
    static MENUS_HELD: Cell<bool> = const { Cell::new(false) };
    static WAYLAND: Cell<bool> = const { Cell::new(false) };
    static APP_TEXT_SURFACE: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
    #[cfg(target_os = "linux")]
    static ONBOARDING_ON_ACTIVATION: RefCell<Option<(bc::bc_id, Rc<dyn shell::Browser>)>> =
        const { RefCell::new(None) };
}

fn log_key(key: *const bc::bc_key, when: &str, route: &str) {
    if !browser::logging::on("keys") {
        return;
    }
    let key = unsafe { &*key };
    let name = match key.key.is_null() {
        true => Default::default(),
        false => unsafe { CStr::from_ptr(key.key) }.to_string_lossy(),
    };
    log_in!(
        "keys",
        "{} {when}: {route}",
        browser::logging::chord(&name, key.modifiers)
    );
}

fn link_card_key(tab: bc::bc_id, key: &bc::bc_key) -> Option<bool> {
    let name = unsafe { CStr::from_ptr(key.key) };
    if name == c"Shift" && key.modifiers & !bc::BC_MODIFIER_SHIFT == 0 && !key.editing {
        update_tab_window(tab, |shell, cx| shell.ask_link_card(tab, cx));
    }
    let cx = CX.with_borrow(Clone::clone)?;
    (name == c"Escape" && cx.update(link_target::close_card)).then_some(true)
}

fn key_before_page(tab: bc::bc_id, key: *const bc::bc_key) -> (bool, &'static str) {
    #[cfg(target_os = "linux")]
    let repeated_here = held_escape::page_key_repeated(&keystroke(unsafe { &*key }));
    #[cfg(not(target_os = "linux"))]
    let repeated_here = false;
    #[cfg(target_os = "linux")]
    if held_escape::keeps_from_page(unsafe { &*key }) {
        return (true, "held escape");
    }
    update_tab_window(tab, |shell, cx| shell.leave_keys("page", cx));
    if let Some(kept) = link_card_key(tab, unsafe { &*key }) {
        return (kept, "link card");
    }
    let pressed = keystroke(unsafe { &*key });
    if (pressed == "escape" || pressed.ends_with("-escape"))
        && update_tab_window(tab, |shell, cx| shell.cancel_walk(cx)).unwrap_or(false)
    {
        return (true, "cancel tab switch");
    }
    if pressed == "escape"
        && update_tab_window(tab, |shell, cx| {
            tab == shell.selected() && shell.question_key("escape", cx)
        })
        .unwrap_or(false)
    {
        return (true, "permission card");
    }
    let peeking = link_preview_holds(tab);
    if run_page_shortcut(tab, key, true) {
        return (
            true,
            if peeking {
                "link preview"
            } else {
                "reserved shortcut"
            },
        );
    }
    let keystroke = pressed;
    if !peeking
        && keystroke == "escape"
        && update_tab_window(tab, |shell, cx| {
            (shell.zapping(tab) || shell.arranging(tab) || shell.block_picking(tab))
                && shell.escape_boost(cx)
        })
        .unwrap_or(false)
    {
        return (true, "zap or arrange");
    }
    if !peeking
        && update_tab_window(tab, |shell, cx| shell.run_arrange_key(tab, &keystroke, cx))
            .unwrap_or(false)
    {
        return (true, "arrange");
    }
    if !peeking
        && update_tab_window(tab, |shell, cx| {
            shell.run_extension_key(&keystroke, "page", cx)
        })
        .unwrap_or(false)
    {
        return (true, "extension");
    }
    let repeat = repeated_here || unsafe { platform::host_key_repeated() };
    let cx = CX.with_borrow(Clone::clone);
    let shortcut = cx.as_ref().and_then(|cx| {
        cx.try_read_global(|keys: &shell::UserKeys, _| keys.command_for(&keystroke, false))
    });
    let now = Instant::now();
    if !peeking
        && keystroke == "escape"
        && update_tab_window(tab, |shell, cx| {
            shell.escape_in_full_screen(repeat, now, cx)
        })
        .unwrap_or(false)
    {
        SECOND_PRESS.with_borrow_mut(|second| second.declined(&keystroke));
        return (true, "escape in full screen");
    }
    let shortcut = shortcut.flatten().is_some()
        || (peeking && link_preview::key_action(&keystroke, false).is_some());
    if SECOND_PRESS.with_borrow_mut(|second| second.press(tab, &keystroke, shortcut, repeat, now)) {
        log!("browser: second press {keystroke}");
        return (run_page_shortcut(tab, key, false), "second press");
    }
    let holds = cx
        .and_then(|cx| cx.try_read_global(|keys: &shell::UserKeys, _| keys.holds_keys(&keystroke)));
    if holds == Some(true) {
        bc_safe::hold_keys(cfg!(target_os = "linux"));
        unsafe { platform::host_hold_keys() };
        #[cfg(target_os = "linux")]
        gpui_linux::hold_keys(Some(&held_keystroke(unsafe { &*key })));
        return (false, "page, holding the keys after it");
    }
    (false, "page")
}

fn open_saved_windows(cx: &mut App) {
    for index in 1..saved_frames().len() {
        let Some(above) = WINDOWS.with_borrow(|windows| windows.last().cloned()) else {
            return;
        };
        open_window_as(Some(above), None, Some(index), None, cx);
    }
}

fn leave_agent_space(window: bc::bc_id) {
    let shown = bc_safe::window_space(window);
    if shown == 0 || bc_safe::space_agent(shown).is_empty() {
        return;
    }
    let profile = bc_safe::space_profile(shown);
    let home = bc_safe::spaces().into_iter().find(|&space| {
        bc_safe::space_agent(space).is_empty() && bc_safe::space_profile(space) == profile
    });
    if let Some(home) = home {
        log!("browser: window {window} left space {shown} of an agent for space {home}");
        bc_safe::window_show_space(window, home);
    }
}

fn restore_spaces(window: bc::bc_id, shell: WindowHandle<Shell>, cx: &mut App) -> bool {
    let start = Instant::now();
    let restored = bc_safe::window_restore(window);
    if restored {
        log!(
            "browser: restored in {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
        leave_agent_space(window);
    } else {
        bc_safe::window_show_space(window, create_space("Space 1", 0));
    }
    link_rules_host::read();
    let links = LAUNCH_LINKS.take().unwrap_or_default();
    let notes = UPDATE_NOTES.take().or_else(first_launch_notes);
    let notes = browser::updates::notes_to_open(notes, std::path::Path::new(&profile_dir()));
    let onboarding = std::env::var("BROWSER_ONBOARDING").ok();
    let url = std::env::var("BROWSER_URL").ok();
    let choices = browser::woven2_onboarding::choices_file();
    match (url, browser::woven2_onboarding::due(restored, &choices)) {
        (Some(url), _) => open_tab(window, &url),
        (None, true) if links.is_empty() && notes.is_none() => {
            let browser = shell
                .update(cx, |shell, _, _| {
                    (onboarding.as_deref() != Some("skip")).then(|| shell.browser())
                })
                .ok()
                .flatten();
            if let Some(browser) = browser {
                open_launch_onboarding(window, browser, cx);
            }
        }
        _ => {}
    }
    if let Some(url) = notes {
        let (window, tab, space) = open_link_in(window, &url, 0);
        log!("browser: update notes {url}: tab {tab} in space {space} of window {window}");
    }
    open_links_in(window, &links);
    restored
}

fn open_launch_onboarding(window: bc::bc_id, browser: Rc<dyn shell::Browser>, cx: &mut App) {
    #[cfg(target_os = "linux")]
    if WAYLAND.get() {
        log!("browser: onboarding waits for window {window} to be activated");
        ONBOARDING_ON_ACTIVATION.set(Some((window, browser)));
        return;
    }
    open_woven_onboarding(window, browser, cx);
}

#[cfg(target_os = "linux")]
pub(crate) fn open_onboarding_on_activation(window: bc::bc_id, cx: &mut App) {
    let waiting = ONBOARDING_ON_ACTIVATION
        .with_borrow_mut(|waiting| waiting.take_if(|(id, _)| *id == window));
    if let Some((window, browser)) = waiting {
        open_woven_onboarding(window, browser, cx);
    }
}

pub(crate) fn open_woven_onboarding(
    window: bc::bc_id,
    browser: Rc<dyn shell::Browser>,
    cx: &mut App,
) {
    use browser::woven2_onboarding::{self, Shelled};
    let popup = Rc::new(move |url: &str, cx: &mut App| {
        little_ilo::open_links_in_little(window, vec![url.to_string()], cx)
    });
    let backend = Rc::new(Shelled {
        browser: browser.clone(),
        popup,
    });
    let done = move |finished: woven2_onboarding::Finished, cx: &mut App| {
        let prefs = woven2_onboarding::ui2_prefs_of(
            &finished.state,
            browser::woven2_settings::ui2_prefs(cx),
        );
        browser::woven2_settings::save_ui2_prefs(prefs, cx);
        let space = bc_safe::window_space(window);
        let name = finished.space.trim();
        if space != 0 && !name.is_empty() {
            browser.rename_space(space, name, cx);
        }
        let imported = (finished.imported).map(|imported| {
            let found = woven2_onboarding::kept(imported.found, &finished.state);
            (imported.source, found)
        });
        log!("browser: onboarding finished");
        cx.defer(move |cx| {
            window_opening::onboarding_ended(cx);
            let shown = imported.and_then(|(source, found)| {
                let host = Rc::new(import_host::CoreImport);
                browser::import::place(host, &source, found, cx)
            });
            window_opening::bring_browser_to_front(shown, cx);
        });
    };
    let closed = |cx: &mut App| window_opening::onboarding_ended(cx);
    if let Some(onboarding) = woven2_onboarding::open_onboarding_window(backend, done, closed, cx) {
        cx.defer(move |cx| {
            _ = onboarding.update(cx, |_, window, _| window.activate_window());
            log!("browser: onboarding window in front");
        });
    }
}

unsafe extern "C" fn tab_top_bar_changed(
    _: *mut c_void,
    tab: bc::bc_id,
    top_center_occupied: bool,
    header_height: f64,
) {
    update_app_later(move |cx| {
        woven2::top_bar_changed(tab, top_center_occupied, header_height, cx)
    });
}

unsafe extern "C" fn started(_: *mut c_void) {
    boosts_host::set_arrange_lift();
    #[cfg(target_os = "windows")]
    gpui_windows::embed();
    #[cfg(target_os = "linux")]
    let wayland = {
        extern "C" fn dispatched() {
            gpui_linux::dispatch_embedded_after_read();
        }
        fn window_in(surface: *mut c_void) -> Option<bc::bc_id> {
            WINDOWS.with(|windows| {
                let windows = windows.try_borrow().ok()?;
                windows.iter().find(|w| w.ui_view == surface).map(|w| w.id)
            })
        }
        let keyboard = gpui_linux::EmbeddedKeyboard {
            pressed: |surface, right| {
                menu_outside::pressed_elsewhere();
                if !right && let Some(window) = window_in(surface) {
                    bc_safe::window_ui_takes_keyboard(window);
                }
            },
            page_pressed: |surface| {
                menu_outside::pressed_elsewhere();
                if let Some(window) = window_in(surface) {
                    ui_keyboard_left_in(window);
                }
            },
            is_ui: |surface| window_in(surface).is_some_and(bc_safe::window_keyboard_is_ui),
            text_input: |surface, caret| {
                let caret = caret.map(|caret| {
                    (
                        f32::from(caret.origin.x),
                        f32::from(caret.origin.y),
                        f32::from(caret.size.height),
                    )
                });
                let (x, y, height) = caret.unwrap_or_default();
                let (x, y, height) = (x as f64, y as f64, height as f64);
                match window_in(surface) {
                    Some(window) => {
                        bc_safe::window_ui_text_input(window, caret.is_some(), x, y, height)
                    }
                    None => {
                        if caret.is_some() {
                            APP_TEXT_SURFACE.set(surface);
                        }
                        bc_safe::app_window_text_input(surface, caret.is_some(), x, y, height);
                        if caret.is_none() && APP_TEXT_SURFACE.get() == surface {
                            APP_TEXT_SURFACE.set(std::ptr::null_mut());
                        }
                    }
                }
            },
            text_input_ended: |surface| {
                bc_safe::app_window_text_input_end(surface);
                if APP_TEXT_SURFACE.get() == surface {
                    APP_TEXT_SURFACE.set(std::ptr::null_mut());
                }
            },
        };
        let display = bc_safe::wayland_display(dispatched);
        match display.is_null() {
            true => {
                fn pressed(view: *mut c_void, right: bool) {
                    menu_outside::pressed_elsewhere();
                    if right {
                        return;
                    }
                    let window = WINDOWS.with(|windows| {
                        let windows = windows.try_borrow().ok()?;
                        windows.iter().find(|w| w.view == view).map(|w| w.id)
                    });
                    if let Some(window) = window {
                        bc_safe::window_ui_takes_keyboard(window);
                    }
                }
                gpui_linux::embed_x11(bc_safe::display_scale() as f32, pressed);
                gpui_linux::answer_clipboard_reads_with(bc_safe::answer_clipboard_requests);
            }
            false => {
                gpui_linux::embed_wayland(display, keyboard);
                gpui_linux::watch_embedder_swipes(system::swiped);
                browser::clipboard::read_through(system::read_through_core);
                browser::clipboard::held_through(gpui_linux::held_clipboard_text);
            }
        }
        WAYLAND.set(!display.is_null());
        !display.is_null()
    };
    let application = gpui_platform::application().with_assets(shell::Assets);
    #[cfg(target_os = "linux")]
    let application = match wayland {
        true => application,
        false => application.with_windowing(gpui::WindowingRequest::Windowed(
            gpui::GraphicalEnvironment {
                wayland_display: None,
                ..gpui::GraphicalEnvironment::detect()
            },
        )),
    };
    let app = application.run_embedded(move |cx| {
        browser::face::register(cx);
        browser::woven2_settings::RuntimeEvent::Started.record(cx);
        settings::read_shortcuts(cx);
        shell::follow_layout(cx);
        settings::read_look(cx);
        settings::read_portrait_background(cx);
        settings::read_new_note(cx);
        settings::read_clean_links(cx);
        translate_host::initialize(cx);
        give_host_appearance(shell::app_appearance(cx));
        shell::bind_keys(cx);
        browser::key_trace::watch(cx);
        browser::text_input::bind_keys(cx);
        woven_ui::skin::init(cx);
        #[cfg(target_os = "linux")]
        held_escape::watch(wayland, cx);
        let show_over: Rc<menu::ShowOver> = Rc::new(|window, request, cx| {
            let browser = WINDOWS.with_borrow(|windows| {
                windows
                    .iter()
                    .find(|each| each.handle == window)
                    .map(|each| each.ui_view)
            });
            let view = browser.map_or_else(
                || cx.update_window(window, |_, window, _| ns_view(window)),
                Ok,
            );
            if let Ok(view) = view {
                let menu::Request {
                    items,
                    at,
                    look,
                    chosen,
                    ..
                } = request;
                show_menu(view, items, at, false, look, chosen, cx);
            }
        });
        cx.set_global(menu::field_menu(show_over.clone()));
        cx.set_global(menu::entries_menu(show_over));
        browser::over_host::bridge(hosts::prepare_over, cx);
        cx.on_action(|run: &shell::Run, cx| {
            if run.0.ignores_key_repeat() && unsafe { platform::host_key_repeated() } {
                return cx.stop_propagation();
            }
            if WINDOWS.with_borrow(|windows| windows.is_empty())
                && matches!(run.0, Command::Settings | Command::NewTab)
            {
                cx.stop_propagation();
                if run.0 == Command::Settings {
                    settings::woven2::open(None, cx);
                } else {
                    window_opening::reopen_window("the New Tab command", cx);
                }
                return;
            }
            if !matches!(run.0, Command::NewWindow | Command::Quit)
                || WINDOWS.with_borrow(|windows| windows.iter().any(BrowserWindow::regular))
            {
                return cx.propagate();
            }
            cx.stop_propagation();
            if run.0 == Command::NewWindow {
                window_opening::reopen_window("the New Window command", cx)
            } else {
                quit_because("the user's Quit, with no window to ask in")
            }
        });
        menu_bar::bind_preferences(cx);
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        let window_button = |button| {
            let view = if cfg!(target_os = "macos") {
                std::ptr::null_mut()
            } else {
                front().1
            };
            unsafe { platform::host_press_window_button(view, button) };
        };
        cx.on_action(move |_: &Minimize, _| window_button(1));
        cx.on_action(move |_: &Zoom, _| window_button(3));
        cx.on_action(|_: &BringAllToFront, _| unsafe {
            platform::host_press_window_button(front().1, 4)
        });
        cx.on_action(|_: &CheckForUpdates, cx| check_for_updates(cx));
        cx.bind_keys([
            KeyBinding::new("cmd-h", Hide, Some(shell::KEY_CONTEXT)),
            KeyBinding::new("alt-cmd-h", HideOthers, Some(shell::KEY_CONTEXT)),
            KeyBinding::new("cmd-m", Minimize, Some(shell::KEY_CONTEXT)),
        ]);
        menu_bar::install_menus(
            cx,
            menus(
                &shell::MenuBar::default(),
                None,
                None,
                false,
                updates_available(),
                true,
            ),
        );
        log!("browser: started at {:.1} ms", unsafe {
            platform::host_since_launch()
        });
        settings::read_switches(cx);
        browser::transparency::level(cx);
        if let (Ok(title), Ok(switch)) = (
            CString::new(little_launch::NEW_LITTLE_WINDOW),
            CString::new(little_launch::NEW_LITTLE_SWITCH),
        ) {
            unsafe { platform::host_set_little_task(title.as_ptr(), switch.as_ptr()) };
        }
        needs_you_host::start(cx);
        awake_host::start(cx);
        daily_count_host::start(cx);
        safe_start_host::start(cx);
        open_window(None, None, cx);
        if launch_asks_private_window() {
            cx.defer(|cx| new_window_in_front(true, "launch", cx));
        }
        if little_launch::asks_for_little(std::env::args()) {
            cx.defer(|cx| new_little_window("command line", cx));
        }
    });
    #[cfg(target_os = "linux")]
    if wayland {
        std::mem::forget(app);
    } else {
        APP.set(Some(app));
    }
    #[cfg(not(target_os = "linux"))]
    APP.set(Some(app));
    #[cfg(target_os = "linux")]
    if let Some(fd) = gpui_linux::embedded_fd() {
        extern "C" fn ready() {
            gpui_linux::dispatch_embedded();
        }
        unsafe { platform::host_watch_fd(fd, ready) };
    }
}

extern "C" fn finished_launching() {
    unsafe { platform::host_add_dock_items(dock_little, dock_chosen) };
    scripting_host::answer_scripts();
    if little_in_menu_bar() && bc_safe::little_windows() {
        unsafe { platform::host_set_little_status_item(Some(status_item_clicked)) };
    }
    if !FINISHED_LAUNCHING.replace(true)
        && let Some(then) = AFTER_LAUNCH.take()
    {
        update_app(then);
    }
}

unsafe extern "C" fn agent_download(_: *mut c_void, d: *const bc::bc_agent_download) {
    use browser::agents::{Download, DownloadEnd};
    let d = unsafe { &*d };
    let text = |text: *const c_char| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    };
    let (id, name) = (d.download, text(d.name));
    let (tab, request, state, bytes) = (d.tab, d.request, d.state, d.bytes);
    log!("browser: agent download {id} {tab} {request} state {state} {bytes} bytes: {name}");
    let end = match d.state as u32 {
        bc::BC_DOWNLOAD_PAUSED => None,
        bc::BC_DOWNLOAD_DONE => Some(DownloadEnd::Done {
            name,
            bytes: d.bytes,
            path: text(d.path),
        }),
        bc::BC_DOWNLOAD_CANCELLED => Some(DownloadEnd::Cancelled),
        _ => Some(DownloadEnd::Failed),
    };
    let Some(end) = end else {
        let download = Download {
            agent: text(d.agent),
            tab: d.tab,
            request: d.request,
            id,
            name: text(d.name),
            url: text(d.url),
            tab_empty: d.tab_empty,
        };
        return agents_core::update(move |agents, cx| agents.download_started(download, cx));
    };
    agents_core::update(move |agents, cx| agents.download_ended(id, end, cx));
}

unsafe extern "C" fn agent_close_answered(_: *mut c_void, tab: u64, answer: c_int) {
    use browser::agents::Closed;
    let closed = match answer as u32 {
        bc::BC_AGENT_CLOSED => Closed::Closed,
        bc::BC_AGENT_CLOSE_ASKS => Closed::Asks,
        _ => Closed::Stays,
    };
    agents_core::update(move |agents, cx| agents.close_answered(tab, closed, cx));
}

unsafe extern "C" fn tab_page_in_field(_: *mut c_void, tab: u64, in_field: bool) {
    agents_core::update(move |agents, cx| agents.page_in_field(tab, in_field, cx));
}

unsafe extern "C" fn agent_request_done(
    _: *mut c_void,
    request: u64,
    response: *const bc::bc_agent_response,
) {
    let response = unsafe { &*response };
    let text = |text: *const c_char| {
        (!text.is_null()).then(|| {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        })
    };
    let body = match response.size {
        0 => Vec::new(),
        size => unsafe { std::slice::from_raw_parts(response.body.cast::<u8>(), size) }.to_vec(),
    };
    let response = browser::agents::request::Response {
        status: u16::try_from(response.status).unwrap_or(0),
        kind: text(response.type_).unwrap_or_default(),
        body,
        cut: response.cut,
        error: text(response.error),
    };
    log!(
        "browser: agent request {request} answered {} {}",
        response.status,
        response.body.len()
    );
    agents_core::update(move |agents, cx| agents.request_done(request, response, cx));
}

unsafe extern "C" fn launching(_: *mut c_void) {
    safe_start_host::launching();
    ad_block_host::launching();
    #[cfg(target_os = "linux")]
    if !browser::launch::exits_at_lock(std::path::Path::new(&profile_dir())) {
        gpui_wgpu::WgpuContext::make_instance_early();
    }
    #[cfg(target_os = "windows")]
    if !browser::launch::exits_at_lock(std::path::Path::new(&profile_dir())) {
        gpui_windows::make_early();
    }
    unsafe { platform::host_watch_finished_launching(finished_launching) };
    let Ok(profile) = CString::new(profile_dir()) else {
        return;
    };
    let saved = std::fs::read_to_string(launch_frame_path())
        .ok()
        .and_then(|text| {
            let numbers: Vec<f64> = text
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            let [x, y, width, height] = numbers[..] else {
                return None;
            };
            let maximized = text.split_whitespace().any(|word| word == "maximized");
            Some((
                placed(bc::bc_rect {
                    x,
                    y,
                    width,
                    height,
                })?,
                maximized,
            ))
        });
    let (
        bc::bc_rect {
            x,
            y,
            width,
            height,
        },
        maximized,
    ) = saved.unwrap_or_else(|| {
        let (width, height) = WINDOW_SIZE;
        let (x, y) = platform::centered(width, height);
        (
            bc::bc_rect {
                x,
                y,
                width,
                height,
            },
            false,
        )
    });
    let taken = std::fs::read_to_string(launch_layout_path())
        .ok()
        .and_then(|line| launch_picture::read(&line));
    if let Some(taken) = taken {
        log!(
            "browser: launch picture taken at {:.0}x{:.0}",
            taken.width,
            taken.height
        );
    }
    let right = settings::sidebar_right_kept();
    let picture =
        taken.filter(|taken| !maximized && launch_picture::shows(taken, width, height, right));
    let (taken_width, taken_height, foot_top) = picture.map_or((0., 0., 0.), |taken| {
        (taken.width, taken.height, taken.foot_top)
    });
    unsafe {
        platform::host_show_launch_window(
            profile.as_ptr(),
            x,
            y,
            width,
            height,
            maximized,
            taken_width,
            taken_height,
            foot_top,
            right,
        )
    };
    let state = if maximized { " maximized" } else { "" };
    log!("browser: launch window frame {x:.0} {y:.0} {width:.0} {height:.0}{state}");
    log!("browser: launch window at {:.1} ms", unsafe {
        platform::host_since_launch()
    });
}

extern "C" fn resigning_active() {
    quitting::launch_picture_on_resigning();
    update_app_later(|cx| browser::toast::app_away(true, cx));
}

#[cfg(not(target_os = "linux"))]
extern "C" fn session_locked() {
    update_app_later(browser::woven2_settings::lock_private_stores);
}

extern "C" fn became_active() {
    update_app_later(|cx| {
        browser::toast::app_away(false, cx);
        settings::check_default_browser(cx);
        import_host::became_active(cx);
        daily_count_host::became_active(cx);
        if let Some(a) = browser::agents::global(cx) {
            a.update(cx, |agents, cx| agents.check_routines(cx));
        }
        browser::shell::follow_scroll_bars(cx);
        #[cfg(target_os = "linux")]
        follow_reduce_motion(cx);
        follow_clock(cx);
    });
}

fn follow_clock(cx: &mut App) {
    #[cfg(not(target_os = "linux"))]
    browser::clock::set_twelve_hour(unsafe { platform::host_twelve_hour_clock() });
    #[cfg(target_os = "linux")]
    clock::read(cx);
    let _ = cx;
}

fn follow_reduce_motion(cx: &mut App) {
    #[cfg(not(target_os = "linux"))]
    set_reduce_motion(unsafe { platform::host_reduce_motion() }, cx);
    #[cfg(target_os = "linux")]
    reduce_motion::read(cx);
}

#[cfg(not(target_os = "linux"))]
extern "C" fn reduce_motion_changed() {
    update_app_later(follow_reduce_motion);
}

fn set_reduce_motion(reduce: bool, cx: &mut App) {
    let reduce = reduce && std::env::var_os("BROWSER_MOTION").is_none_or(|motion| motion != "full");
    if reduce != cx.reduce_motion() {
        log!(
            "browser: reduce motion {}",
            if reduce { "on" } else { "off" }
        );
        cx.set_reduce_motion(reduce);
        unsafe { platform::host_set_overlays_still(reduce) };
    }
}

fn profile_dir() -> String {
    browser::profile_dir()
}

fn carry_over_profile() -> bool {
    use browser::carry_over::{self, FROM};
    use browser::product::PRODUCT;
    let Some(from) = carry_over::source() else {
        return true;
    };
    let to = std::path::PathBuf::from(profile_dir());
    while carry_over::due(&from, &to) {
        let (title, message) = if carry_over::in_use(&from) {
            (
                format!("Quit {FROM} to bring it over to {PRODUCT}"),
                format!(
                    "{PRODUCT} brings your tabs, sign-ins and settings over from {FROM}, which is \
                     still open. Quit {FROM}, then try again."
                ),
            )
        } else if !carry_keychain_key(&from) {
            (
                format!("{PRODUCT} needs {FROM}'s key in your Keychain"),
                format!(
                    "{FROM} keeps the key to your cookies and saved passwords in your Keychain, \
                     as \"{FROM} Safe Storage\". Without it, websites would sign you out. When \
                     macOS asks, enter your password and choose Always Allow."
                ),
            )
        } else {
            match carry_over::carry(&from, &to) {
                Ok(()) => {
                    log!("browser: profile carried over from {}", from.display());
                    return true;
                }
                Err(error) => {
                    log!("browser: the profile couldn't be carried over: {error}");
                    (
                        format!("{PRODUCT} couldn't bring {FROM}'s profile over"),
                        format!(
                            "Your tabs, sign-ins and settings in {FROM} are as they were. \
                             {error}."
                        ),
                    )
                }
            }
        };
        if !ask_to_try_again(&title, &message) {
            return false;
        }
    }
    true
}

fn carry_keychain_key(from: &std::path::Path) -> bool {
    #[cfg(target_os = "macos")]
    if cfg!(feature = "prod")
        && std::env::var_os("BROWSER_PROFILE_DIR").is_none()
        && let Some(name) = from
            .file_name()
            .and_then(|name| CString::new(name.as_encoded_bytes()).ok())
    {
        return unsafe { platform::host_carry_keychain_key(name.as_ptr()) } != platform::KEY_FAILED;
    }
    _ = from;
    true
}

#[cfg(target_os = "macos")]
fn ask_to_try_again(title: &str, message: &str) -> bool {
    let (Ok(title), Ok(message)) = (CString::new(title), CString::new(message)) else {
        return false;
    };
    unsafe { platform::host_ask_to_try_again(title.as_ptr(), message.as_ptr()) }
}

#[cfg(target_os = "windows")]
fn ask_to_try_again(title: &str, message: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL, MessageBoxW,
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, message) = (wide(title), wide(message));
    let style = MB_RETRYCANCEL | MB_ICONWARNING;
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            style,
        ) == IDRETRY
    }
}

#[cfg(target_os = "linux")]
fn ask_to_try_again(title: &str, message: &str) -> bool {
    log!("browser: {title}. {message}");
    false
}

fn switches_and_host(given: Vec<String>) -> (Vec<CString>, bc::bc_host) {
    browser::palette::set_window_material(unsafe { platform::host_has_window_material() });
    #[cfg(target_os = "macos")]
    browser::glass::set_host(|window, plate| {
        let (at, size) = (plate.bounds.origin, plate.bounds.size);
        unsafe {
            platform::host_set_glass(
                browser_windows::ns_view(window),
                f64::from(at.x),
                f64::from(at.y),
                f64::from(size.width),
                f64::from(size.height),
                f64::from(plate.radius),
                f64::from(plate.opacity),
                plate.light,
            )
        }
    });
    let profile = profile_dir();
    #[cfg(target_os = "linux")]
    let portal_camera = flatpak::in_flatpak();
    #[cfg(not(target_os = "linux"))]
    let portal_camera = false;
    let mut args: Vec<String> = vec![
        format!("--user-data-dir={profile}"),
        concat!(
            "--disable-features=MacAppCodeSignClone,TabHoverCardImages,SettingsGlowupJourneys,",
            "LinkCopiedToast,ImageCopiedToast,VideoFrameCopiedToast,LinkToHighlightCopiedToast,",
            "ReadingListToast,TranslateToast"
        )
        .into(),
        "--disable-stack-profiler".into(),
        format!(
            "--enable-features=PartitionAllocAdaptiveMemoryReclaimInterval{}",
            if cfg!(target_os = "macos") {
                ",AperitifHelpers"
            } else if cfg!(target_os = "windows") {
                ",TabModalUsesDesktopWidget"
            } else if portal_camera {
                ",WebRtcPipeWireCamera"
            } else {
                ""
            }
        ),
    ];
    if !cfg!(feature = "prod") {
        args.push("--use-mock-keychain".into());
        if cfg!(target_os = "linux") {
            args.push("--password-store=basic".into());
        }
    }
    const TEST_HOST: &str = "--streaming-test-host";
    if !cfg!(feature = "prod")
        && let Ok(host) = std::env::var("BROWSER_STREAMING_TEST_HOST")
    {
        args.push(format!("{TEST_HOST}={host}"));
    }
    if std::env::var("BROWSER_STACK_TRACES").is_ok_and(|traces| traces.trim() == "off") {
        args.push("--disable-in-process-stack-traces".into());
    }
    const CRASH_TEST: &str = "--crash-after-start";
    let collector = include_str!("../branding/crash-reports").trim();
    if cfg!(feature = "prod") && !collector.is_empty() {
        args.push(format!("--crash-upload-url={collector}"));
        #[cfg(not(target_os = "linux"))]
        let nightly = unsafe { platform::host_nightly_build() };
        #[cfg(target_os = "linux")]
        let nightly = false;
        args.push(format!("--crash-release={}", browser::build_info::VERSION));
        args.push(format!(
            "--crash-channel={}",
            browser::build_info::channel(nightly)
        ));
    }
    if let Some(switch) = daily_count_host::prepare(&given) {
        args.push(switch);
    }
    let sync_server = env!("SYNC_SERVER");
    if !sync_server.is_empty() && !given.iter().any(|arg| arg.starts_with("--sync-url=")) {
        args.push(format!("--sync-url={sync_server}"));
    }
    args.push(safe_start_host::prepare());
    let ad_blocker = ad_block_host::prepare(&given, &profile);
    args.extend(ad_blocker.switches());
    args.extend(launch::quiet_log_level(browser::checked(), &given));
    let given = given.into_iter().filter(|arg| {
        !arg.starts_with(browser::safe_start::SWITCH)
            && ad_blocker.passes(arg)
            && (!cfg!(feature = "prod")
                || !(arg.starts_with(TEST_HOST) || arg.starts_with(CRASH_TEST)))
    });
    let chromium_started = cfg!(any(target_os = "windows", target_os = "linux"));
    let args = launch::chromium_args(given.collect(), args, chromium_started);
    let args: Vec<CString> = args
        .into_iter()
        .filter_map(|arg| CString::new(arg).ok())
        .collect();
    ad_block_host::keep_cache_in(&args);
    if std::env::var_os("BROWSER_DRIVE").is_some() {
        woven_ui::probe::enable();
        #[cfg(target_os = "linux")]
        drive::start();
        #[cfg(not(target_os = "linux"))]
        unsafe {
            platform::drive_start()
        };
        #[cfg(target_os = "windows")]
        unsafe {
            platform::drive_watch_menus(drive_menus::run, drive_menus::choose)
        };
    }
    let host = bc::bc_host {
        size: std::mem::size_of::<bc::bc_host>() as u32,
        launching: Some(launching),
        started: Some(started),
        stopping: Some(stopping),
        window_closed: Some(window_closed),
        private_session_ended: Some(private_session_ended),
        window_open_link: Some(window_open_link),
        window_open_little: Some(window_open_little),
        window_reopen_little: Some(window_reopen_little),
        space_changed: Some(space_changed),
        spaces_changed: Some(spaces_changed),
        favorites_changed: Some(favorites_changed),
        window_space_shown: Some(window_space_shown),
        window_selected: Some(window_selected),
        window_page_elsewhere: Some(window_page_elsewhere),
        tab_opened: Some(tab_opened),
        tab_popup: Some(tab_popup),
        tab_closed: Some(tab_closed),
        tab_loaded: Some(tab_loaded),
        tab_state_changed: Some(tab_state_changed),
        tab_title_changed: Some(tab_title_changed),
        tab_favicon_changed: Some(tab_favicon_changed),
        tab_background_color_changed: Some(tab_background_color_changed),
        tab_history: Some(tab_history),
        archive_changed: Some(archive_changed),
        page_favicon: Some(page_favicon),
        downloads_changed: Some(downloads_changed),
        download_icon: Some(download_icon),
        window_show_downloads: Some(window_show_downloads),
        extensions_changed: Some(extensions_changed),
        sidebar_backups_changed: Some(sidebar_backups_changed),
        window_extension_popup: Some(window_extension_popup),
        window_extension_actions: Some(window_extension_actions),
        window_extension_question: Some(window_extension_question),
        window_side_panel: Some(window_side_panel),
        tab_fullscreen_changed: Some(tab_fullscreen_changed),
        tab_find_changed: Some(tab_find_changed),
        tab_permission_asked: Some(tab_permission_asked),
        tab_cast: Some(tab_cast),
        tab_chooser: Some(tab_chooser),
        tab_pair: Some(tab_pair),
        tab_site_controls: Some(tab_site_controls),
        tab_element_box: Some(tab_element_box),
        tab_link_target: Some(tab_link_target),
        tab_captured: Some(tab_captured),
        board_capture_added: Some(board_capture_added),
        trace_recorded: Some(trace_recorded),
        tab_pictured: Some(tab_pictured),
        window_suggestions: Some(window_suggestions),
        tab_key_before_page: Some(tab_key_before_page),
        link_card_fetched: Some(link_cards::link_card_fetched),
        tab_key_unhandled: Some(tab_key_unhandled),
        tab_focus_leaving: Some(tab_focus_leaving),
        tab_press_before_page: Some(tab_press_before_page),
        tab_press_moved: Some(tab_press_moved),
        tab_press_released: Some(tab_press_released),
        tab_page_pressed: None,
        tab_page_in_field: Some(tab_page_in_field),
        tab_boost_zapped: Some(tab_boost_zapped),
        tab_boost_zap_ended: Some(tab_boost_zap_ended),
        tab_arrange_state: Some(boosts_host::tab_arrange_state),
        tab_arrange_ended: Some(boosts_host::tab_arrange_ended),
        tab_arrange_saved: Some(boosts_host::tab_arrange_saved),
        tab_arrangement_fits: Some(boosts_host::tab_arrangement_fits),
        held_keys_unclaimed: Some(held_keys_unclaimed),
        tab_media_unsupported: Some(tab_media_unsupported),
        widevine_changed: Some(widevine_changed),
        tab_page_menu: Some(tab_page_menu),
        tab_offer_changed: Some(tab_offer_changed),
        tab_passwords_changed: Some(tab_passwords_changed),
        profile_logins_changed: Some(profile_logins_changed),
        profile_autofill_changed: Some(profile_autofill_changed),
        passwords_imported: Some(passwords_imported),
        open_links: Some(open_links),
        launched_again: Some(launched_again),
        quit_going_ahead: Some(quit_going_ahead),
        agent_activity: Some(agent_activity),
        #[cfg(target_os = "linux")]
        window_resized: Some(window_resized),
        agent_session_ended: Some(agent_session_ended),
        tab_dialog: Some(tab_dialog),
        tab_dialog_filled: Some(tab_dialog_filled),
        tab_link_to_site: Some(tab_link_to_site),
        tab_link_to_preview: Some(tab_link_to_preview),
        tab_link_dragged: Some(tab_link_dragged),
        crash_report_offered: Some(crash_report_offered),
        #[cfg(target_os = "linux")]
        ui_composed: Some(ui_composed),
        #[cfg(target_os = "linux")]
        ui_committed: Some(ui_committed),
        history_added: Some(history_added),
        history_deleted: Some(history_deleted),
        history_listed: Some(history_listed),
        sync_changed: Some(sync_changed),
        sync_pairing_asked: Some(sync_pairing_asked),
        sync_devices_changed: Some(sync_devices_changed),
        settings_synced: Some(settings_synced),
        tab_text: Some(tab_text),
        tab_language: Some(tab_language),
        tab_translate_texts: Some(tab_translate_texts),
        agent_page_done: Some(agent_page_done),
        agent_page_element: Some(agent_page_element),
        agent_download: Some(agent_download),
        agent_request_done: Some(agent_request_done),
        profile_read_done: Some(agents_core::profile_read_done),
        profile_picked: Some(agents_core::profile_picked),
        agent_close_answered: Some(agent_close_answered),
        window_downloads_question: Some(window_downloads_question),
        archive_note_changed: Some(archive_note_changed),
        #[cfg(target_os = "linux")]
        window_activated: Some(window_activated),
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        window_option_tapped: Some(window_option_tapped),
        addresses_added: Some(addresses_added),
        battery_saver_changed: Some(battery_saver_changed),
        tab_frozen: None,
        other_tabs_changed: None,
        app_new_window: Some(app_new_window),
        ad_block_use: Some(ad_block_host::ad_block_use),
        ad_block_request: Some(ad_block_host::ad_block_request),
        ad_block_response: Some(ad_block_host::ad_block_response),
        ad_block_page: Some(ad_block_host::ad_block_page),
        ad_block_hide: Some(ad_block_host::ad_block_hide),
        tab_shown_in: Some(tab_shown_in),
        tab_recent_answered: Some(recent_host::tab_recent_answered),
        folder_live_answered: Some(spaces::folder_live_answered),
        file_field_done: Some(agents_core::file_field_done),
        pdf_read_done: Some(agents_core::pdf_read_done),
        held_page: Some(held_page),
        held_files_chosen: Some(held_files_chosen),
        tab_top_bar_changed: Some(tab_top_bar_changed),
        tab_popups_blocked: Some(pages::tab_popups_blocked),
        tab_has_draft: Some(spaces::tab_has_draft),
        archive_with_profiles: Some(spaces::archive_with_profiles),
        agent_permission: Some(agents_core::agent_permission),
        product: CString::new(browser::product::PRODUCT)
            .unwrap_or_default()
            .into_raw(),
        ..Default::default()
    };
    (args, host)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn main() {
    if std::env::var_os("BROWSER_PREWARM").is_some() {
        return;
    }
    log!("browser: main at {:.1} ms", unsafe {
        platform::host_since_launch()
    });
    if !carry_over_profile() {
        return;
    }
    if cfg!(feature = "prod") {
        if !unsafe { platform::host_keep_keychain_key() } {
            return;
        }
    }
    unsafe { platform::host_take_update_notes(keep_update_notes) };
    let (args, host) = switches_and_host(std::env::args().collect());
    let code = bc_safe::main(&args, &host);
    log!("browser: quit: chromium returned {code}");
    std::process::exit(code);
}

#[cfg(target_os = "windows")]
#[allow(dead_code)]
fn main() {
    log!("browser: on Windows, run chrome.exe beside Browser.dll, which windows/ builds");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
#[allow(dead_code)]
fn main() {
    log!("browser: on Linux, run chrome beside libBrowser.so, which linux/ builds");
    std::process::exit(1);
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[unsafe(no_mangle)]
pub extern "C" fn bc_app_host(
    argc: *mut c_int,
    argv: *mut *const *const c_char,
) -> *const bc::bc_host {
    let given = match unsafe { (*argc, *argv) } {
        (count, given) if count > 0 && !given.is_null() => unsafe {
            std::slice::from_raw_parts(given, count as usize)
        },
        _ => &[],
    };
    let given = (given.iter()).map(|&arg| unsafe { CStr::from_ptr(arg) }.to_string_lossy().into());
    #[cfg(target_os = "linux")]
    if std::env::var_os("CHROME_DESKTOP").is_none_or(|desktop| desktop.is_empty()) {
        let desktop = format!("{}.desktop", include_str!("../branding/id").trim());
        unsafe { std::env::set_var("CHROME_DESKTOP", desktop) };
    }
    if !carry_over_profile() {
        std::process::exit(1);
    }
    let (args, host) = switches_and_host(given.collect());
    let pointers: Vec<*const c_char> = args.leak().iter().map(|arg| arg.as_ptr()).collect();
    unsafe {
        *argc = pointers.len() as c_int;
        *argv = pointers.leak().as_ptr();
    }
    Box::leak(Box::new(host))
}
