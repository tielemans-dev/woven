use std::ffi::{CStr, c_char, c_int, c_void};

use browser::log;
use browser::shell::Command;
use browser::theme::Appearance;
use gpui::{AnyWindowHandle, App, WindowAppearance};
use serde_json::json;
use woven_ui::Mode;
use woven_ui::probe::{self, Mark};

use crate::{BrowserWindow, WINDOWS, try_update_app, update_app_later};

pub(crate) fn run(line: &str) -> Option<bool> {
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    match verb {
        "state" => Some(try_update_app(state).unwrap_or(true)),
        "elements" => Some(elements()),
        "theme" => Some(theme_now(rest)),
        "run" => Some(run_command_now(rest)),
        _ => None,
    }
}

pub(crate) fn find(id: &str) -> Option<Mark> {
    probe::find(id).filter(|mark| mark.view != 0 && shown(mark.view))
}

#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_ui2(line: *const c_char) -> c_int {
    let line = unsafe { CStr::from_ptr(line) }.to_string_lossy();
    match run(&line) {
        None => 0,
        Some(true) => 1,
        Some(false) => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn browser_drive_probe_find(
    id: *const c_char,
    view: *mut *mut c_void,
    x: *mut f64,
    y: *mut f64,
) -> bool {
    let id = unsafe { CStr::from_ptr(id) }.to_string_lossy();
    let Some(mark) = find(&id) else {
        return false;
    };
    let (at_x, at_y) = mark.center();
    unsafe {
        *view = mark.view as *mut c_void;
        *x = at_x.into();
        *y = at_y.into();
    }
    true
}

fn theme_now(word: &str) -> bool {
    let Some(appearance) = parse_theme(word) else {
        return false;
    };
    let word = word.to_owned();
    match try_update_app(|cx| apply_theme(appearance, &word, cx)) {
        Some(done) => done,
        None => {
            update_app_later(move |cx| _ = apply_theme(appearance, &word, cx));
            true
        }
    }
}

fn run_command_now(name: &str) -> bool {
    let Some(command) = Command::named(name) else {
        log!("browser: ui2 run {name}: no such command");
        return false;
    };
    match try_update_app(|cx| run_command(command, cx)) {
        Some(done) => done,
        None => {
            update_app_later(move |cx| _ = run_command(command, cx));
            true
        }
    }
}

fn driven() -> Option<BrowserWindow> {
    WINDOWS.with_borrow(|windows| {
        (windows.iter().find(|window| window.regular()))
            .or_else(|| windows.first())
            .cloned()
    })
}

#[cfg(not(target_os = "linux"))]
fn shown(view: usize) -> bool {
    unsafe { crate::platform::drive_view_shown(view as *mut c_void) }
}

#[cfg(target_os = "linux")]
fn shown(view: usize) -> bool {
    crate::drive::view_shown(view)
}

fn appearance(cx: &App) -> &'static str {
    match cx.window_appearance() {
        WindowAppearance::Light | WindowAppearance::VibrantLight => "light",
        WindowAppearance::Dark | WindowAppearance::VibrantDark => "dark",
    }
}

#[cfg(not(target_os = "linux"))]
fn key(view: usize, _: &AnyWindowHandle, _: &mut App) -> bool {
    unsafe { crate::platform::drive_view_key(view as *mut c_void) }
}

#[cfg(target_os = "linux")]
fn key(_: usize, handle: &AnyWindowHandle, cx: &mut App) -> bool {
    (handle.update(cx, |_, window, _| window.is_window_active())).unwrap_or(false)
}

fn key_window(cx: &mut App) -> &'static str {
    let handles = cx.windows();
    for (id, role, view) in probe::windows() {
        let Some(handle) = handles.iter().find(|handle| handle.window_id() == id) else {
            continue;
        };
        if shown(view) && key(view, handle, cx) {
            return role;
        }
    }
    "none"
}

fn state(cx: &mut App) -> bool {
    let Some(window) = driven() else {
        log!("browser: ui2 state {{\"window\":\"none\"}}");
        return true;
    };
    let Some(shell) = window.shell.upgrade() else {
        log!("browser: ui2 state {{\"window\":\"none\"}}");
        return true;
    };
    let snapshot = super::snapshot_of(window.id, cx).unwrap_or_default();
    let rail = super::woven_of(window.id).map(|woven| {
        let woven = woven.read(cx);
        (woven.mode(), woven.panel_width())
    });
    let rail_mode = match rail {
        None => "none",
        Some((Mode::Collapsed, _)) => "collapsed",
        Some((Mode::Expanded, _)) => "expanded",
    };
    let rail_width = rail.map_or(0., |(_, width)| width);
    let (modal, field_mode, field_placement) = super::modal::shown_now(cx);
    let settings_room = browser::woven2_settings::settings_room(cx).map(|room| room.name());
    let settings_typing = browser::woven2_settings::settings_typing(cx).map(|typing| {
        json!({
            "text": typing.text,
            "composing": typing.composing,
            "results": typing.results,
        })
    });
    let key_window = key_window(cx);
    let shell = shell.read(cx);
    let tabs: Vec<_> = (snapshot.tabs.iter())
        .map(|tab| {
            json!({
                "id": tab.id,
                "title": tab.title.as_ref(),
                "url": tab.url.as_ref(),
                "pinned": tab.pinned,
                "favicon": snapshot.favicons.contains_key(&tab.id),
            })
        })
        .collect();
    let state = json!({
        "appearance": appearance(cx),
        "surface": format!("{:?}", snapshot.surface).to_lowercase(),
        "rail_mode": rail_mode,
        "rail_width": rail_width,
        "space_id": shell.space(),
        "space": snapshot.space.as_ref(),
        "selected": shell.selected(),
        "favorites": shell.favorites(),
        "pinned": shell.pinned(),
        "tabs": tabs,
        "favicons_loaded": snapshot.favicons.len(),
        "empty_field_hidden": shell.empty_field_hidden(),
        "modal": modal,
        "field_mode": field_mode,
        "field_placement": field_placement,
        "settings_room": settings_room,
        "settings_typing": settings_typing,
        "key_window": key_window,
    });
    log!("browser: ui2 state {state}");
    true
}

fn elements() -> bool {
    let shown_marks: Vec<Mark> = (probe::marks().into_iter())
        .filter(|mark| mark.view != 0 && shown(mark.view))
        .collect();
    for mark in &shown_marks {
        let (at, size) = (mark.bounds.origin, mark.bounds.size);
        log!(
            "browser: element {} {} {:.0} {:.0} {:.0} {:.0} {}",
            mark.role,
            mark.id,
            f32::from(at.x),
            f32::from(at.y),
            f32::from(size.width),
            f32::from(size.height),
            mark.label
        );
    }
    log!("browser: elements {}", shown_marks.len());
    true
}

fn parse_theme(word: &str) -> Option<Appearance> {
    Some(match word {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        "system" => Appearance::Automatic,
        _ => return None,
    })
}

fn apply_theme(appearance: Appearance, word: &str, cx: &mut App) -> bool {
    cx.set_global(browser::shell::AppAppearance(appearance));
    crate::menu_bar::give_host_appearance(appearance);
    log!("browser: ui2 theme {word}");
    true
}

fn run_command(command: Command, cx: &mut App) -> bool {
    let Some(shell) = driven().and_then(|window| window.shell.upgrade()) else {
        return false;
    };
    shell.update(cx, |shell, cx| shell.run(command, "drive", cx));
    true
}
