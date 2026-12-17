use std::{
    cell::{Cell, RefCell},
    ffi::{c_int, c_void},
    time::Instant,
};

use gpui::{App, Bounds, Pixels, Point, point, px, size};

use crate::{
    bc,
    motion::{self, Curve, LINEAR, Motion, Track},
    shadows,
};

const GROW: f32 = 0.2;
const GROW_FADE: f32 = 0.1;
const GROW_CURVE: Curve = Curve(0.15, 0.75, 0.35, 1.);
const SHRINK: f32 = 0.11;
const SHRUNK: f32 = 0.05;

struct Overlay {
    view: *mut c_void,
    over: *mut c_void,
    radius: f64,
    dismissed: extern "C" fn(),
    height: Option<Pixels>,
    growth: Option<Point<Pixels>>,
    shrinks: bool,
    motion: Growth,
    shrinking: Option<Instant>,
    shown: Option<Shown>,
    after_hide: Option<Box<dyn FnOnce(&mut App)>>,
}

#[derive(Clone, Copy)]
struct Growth {
    from: f32,
    seconds: f32,
    fade: f32,
    out: Option<f32>,
    grow_curve: Curve,
    fade_curve: Curve,
    out_curve: Curve,
}

const POPOVER: Growth = Growth {
    from: SHRUNK,
    seconds: GROW,
    fade: GROW_FADE,
    out: None,
    grow_curve: GROW_CURVE,
    fade_curve: LINEAR,
    out_curve: motion::EASE_IN,
};

struct Shown {
    window: bc::bc_id,
    bounds: Bounds<Pixels>,
}

thread_local! {
    static OVERLAYS: RefCell<[Option<Overlay>; 6]> =
        const { RefCell::new([None, None, None, None, None, None]) };
    static LENT: RefCell<Vec<(bc::bc_id, usize)>> = const { RefCell::new(Vec::new()) };
    static STILL: Cell<bool> = const { Cell::new(false) };
}

fn shrunk(from: f32) -> f32 {
    if STILL.get() { 1. } else { from }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlays_still(still: bool) {
    STILL.set(still);
}

pub(crate) fn lend_keyboard(window: bc::bc_id, view: *mut c_void, takes: bool) {
    let entry = (window, view as usize);
    let (before, after) = LENT.with_borrow_mut(|lent| {
        let before = lent.iter().any(|&(each, _)| each == window);
        lent.retain(|&each| each != entry);
        if takes {
            lent.push(entry);
        }
        (before, lent.iter().any(|&(each, _)| each == window))
    });
    if before != after {
        unsafe { bc::bc_window_overlay_takes_keyboard(window, after) };
    }
    if takes {
        crate::give_held_keys(view);
        crate::ui_keyboard_left_in(window);
    }
}

pub(crate) fn keyboard_lent_to_another(window: bc::bc_id, view: *mut c_void) -> bool {
    LENT.with_borrow(|lent| {
        lent.iter()
            .any(|&(each, other)| each == window && other != view as usize)
    })
}

const PICKERS: [c_int; 3] = [1, 2, 4];

const NAMES: [&str; 6] = [
    "command bar",
    "icon picker",
    "theme picker",
    "folder preview",
    "boost editor",
    "tab switcher",
];

fn with_overlay<R>(overlay: c_int, f: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    OVERLAYS.with_borrow_mut(|overlays| overlays.get_mut(overlay as usize)?.as_mut().map(f))
}

/// A hidden keyboard overlay still has to hand focus back to its parent on
/// GPUI's display loop. Opening a new window before that can strand its keys
/// on the page behind it. Wait only for that outstanding handoff.
pub(crate) fn after_command_bar(action: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let mut now = Some(action);
    with_overlay(crate::COMMAND_BAR, |o| {
        if o.shown.is_none()
            && LENT.with_borrow(|held| held.iter().any(|&(_, view)| view == o.view as usize))
        {
            o.after_hide = now.take().map(|action| Box::new(action) as _);
        }
    });
    if let Some(action) = now {
        action(cx);
    }
}

pub(crate) fn show_over(
    view: *mut c_void,
    ui_view: *mut c_void,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    keyboard: bool,
    left: fn(*mut c_void),
) {
    if !browser::shell::quit_gone_ahead() {
        gpui_linux::show_overlay(view, ui_view, bounds, radius, keyboard, left);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_add_overlay(
    overlay: c_int,
    view: *mut c_void,
    radius: f64,
    dismissed: extern "C" fn(),
) {
    OVERLAYS.with_borrow_mut(|overlays| {
        if let Some(slot) = overlays.get_mut(overlay as usize) {
            *slot = Some(Overlay {
                view,
                over: std::ptr::null_mut(),
                radius,
                dismissed,
                height: None,
                growth: None,
                shrinks: false,
                motion: POPOVER,
                shrinking: None,
                shown: None,
                after_hide: None,
            });
        }
    });
    shadows::attach(overlay, view);
    motion::attach(view);
    if PICKERS.contains(&overlay) {
        motion::blur(view);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlay_radius(overlay: c_int, radius: f64) {
    with_overlay(overlay, |o| o.radius = radius);
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlay_shape(overlay: c_int, corners: *const f64, count: usize) {
    if corners.is_null() {
        return;
    }
    // SAFETY: the caller passes `count` corners of three numbers each.
    let numbers = unsafe { std::slice::from_raw_parts(corners, count * 3) };
    let corners: Vec<gpui_linux::Corner> = (numbers.chunks_exact(3))
        .map(|corner| (corner[0] as f32, corner[1] as f32, corner[2] as f32))
        .collect();
    if let Some(view) = with_overlay(overlay, |o| o.view) {
        gpui_linux::set_overlay_outline(view, &corners);
        shadows::set_shape(overlay, &corners);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlay_growth(overlay: c_int, x: f64, y: f64) {
    with_overlay(overlay, |o| {
        o.growth = Some(point(px(x as f32), px(y as f32)))
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlay_shrink(overlay: c_int) {
    with_overlay(overlay, |o| o.shrinks = true);
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn host_set_overlay_motion(
    overlay: c_int,
    from: f64,
    seconds: f64,
    out: f64,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
) {
    let (from, seconds, out) = (from as f32, seconds as f32, out as f32);
    let out = (out > 0.).then_some(out);
    let curve = Curve(x1 as f32, y1 as f32, x2 as f32, y2 as f32);
    with_overlay(overlay, |o| {
        o.motion = Growth {
            from,
            seconds,
            fade: seconds,
            out,
            grow_curve: curve,
            fade_curve: curve,
            out_curve: curve,
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn host_show_overlay(
    overlay: c_int,
    ui_view: *mut c_void,
    centered: bool,
    left: f64,
    top: f64,
    width: f64,
) {
    for other in (0..NAMES.len() as c_int).filter(|&other| other != overlay) {
        if hide(other) {
            with_overlay(other, |other| later(other.dismissed));
        }
    }
    let Some(content) = gpui_linux::embedder_size(ui_view) else {
        return;
    };
    if with_overlay(overlay, |o| o.over != ui_view) == Some(true) {
        hide_at_once(overlay);
    }
    let (content_width, content_height) = (f64::from(content.width), f64::from(content.height));
    let (left, top, width) = match centered {
        true => (
            (content_width - width) / 2.,
            content_height / 2. - top,
            width,
        ),
        false => (left, top, width.min(content_width - left - 8.)),
    };
    let window = crate::window_with_view(ui_view);
    let shown = with_overlay(overlay, |o| {
        let height = (o.height)
            .or_else(|| gpui_linux::overlay_size(o.view).map(|size| size.height))
            .unwrap_or_default();
        let bounds = Bounds::new(
            point(px(left as f32), px(top as f32)),
            size(px(width as f32), height),
        );
        o.over = ui_view;
        let was_shown = o.shown.replace(Shown { window, bounds }).is_some();
        let grows = o
            .growth
            .filter(|_| !was_shown && gpui_linux::overlays_blend());
        let shrinking = o.shrinking.take().is_some();
        (
            o.view,
            px(o.radius as f32),
            bounds,
            was_shown,
            grows,
            shrinking,
            o.motion,
        )
    });
    let Some((view, radius, bounds, was_shown, grows, shrinking, growth)) = shown else {
        return;
    };
    if !was_shown {
        lend_keyboard(window, view, true);
    }
    if shrinking {
        gpui_linux::hide_overlay(view, || {});
        gpui_linux::set_overlay_pointer(view, None);
    }
    let Growth {
        from,
        seconds,
        fade,
        grow_curve,
        fade_curve,
        ..
    } = growth;
    let scale = Track {
        from: shrunk(from),
        to: 1.,
        seconds,
        curve: grow_curve,
    };
    if let Some(origin) = grows {
        let opacity = Track {
            from: 0.,
            to: 1.,
            seconds: fade,
            curve: fade_curve,
        };
        motion::start(
            view,
            Motion {
                scale,
                origin,
                opacity,
            },
        );
    }
    shadows::show(overlay, ui_view, bounds, f32::from(radius));
    if let Some(origin) = grows {
        let opacity = Track {
            from: 0.,
            to: 1.,
            seconds,
            curve: fade_curve,
        };
        shadows::follow(
            overlay,
            Motion {
                scale,
                origin,
                opacity,
            },
        );
    }
    show_over(view, ui_view, bounds, radius, true, left_overlay);
    let (origin, size) = (bounds.origin, bounds.size);
    let name = NAMES[overlay as usize];
    let at = [origin.x, origin.y, size.width, size.height].map(f32::from);
    browser::log!("browser: {name} at {} {} {} {}", at[0], at[1], at[2], at[3]);
    if !was_shown {
        browser::log!("browser: {name} shown");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_overlay_height(overlay: c_int, height: f64) {
    let moved = with_overlay(overlay, |o| {
        o.height = Some(px(height as f32));
        let shown = o.shown.as_mut()?;
        shown.bounds.size.height = px(height as f32);
        Some((o.view, shown.bounds, px(o.radius as f32)))
    });
    if let Some(Some((view, bounds, radius))) = moved {
        gpui_linux::move_overlay(view, bounds, radius);
        shadows::moved(overlay, bounds, f32::from(radius));
        browser::log!("browser: {} height {height}", NAMES[overlay as usize]);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_hide_overlay(overlay: c_int) {
    hide(overlay);
}

#[unsafe(no_mangle)]
pub extern "C" fn host_dismiss_overlay(overlay: c_int) {
    if hide(overlay) {
        with_overlay(overlay, |o| later(o.dismissed));
    }
}

// Wayland keeps the GPUI surfaces alive while they are hidden. Their old
// controls must not be presented as targets by the in-app test driver.
pub(crate) fn hidden_overlay(view: *mut c_void) -> bool {
    OVERLAYS.with_borrow(|overlays| {
        overlays
            .iter()
            .flatten()
            .any(|o| o.view == view && o.shown.is_none())
    })
}

pub(crate) fn shown() -> Vec<*mut c_void> {
    let mut views: Vec<_> = OVERLAYS.with_borrow(|overlays| {
        (overlays.iter().flatten())
            .filter(|o| o.shown.is_some())
            .map(|o| o.view)
            .collect()
    });
    views.extend(DIALOG.with_borrow(|dialog| dialog.over.map(|_| dialog.view)));
    views
}

pub(crate) fn placed(view: *mut c_void) -> Option<(*mut c_void, Bounds<Pixels>)> {
    let overlay = OVERLAYS.with_borrow(|overlays| {
        (overlays.iter().flatten())
            .find(|o| o.view == view)
            .and_then(|o| o.shown.as_ref().map(|shown| (shown.window, shown.bounds)))
    });
    if let Some((window, bounds)) = overlay {
        let ui_view = crate::WINDOWS.with_borrow(|windows| {
            windows
                .iter()
                .find(|each| each.id == window)
                .map(|each| each.ui_view)
        })?;
        return Some((ui_view, bounds));
    }
    let dialog = DIALOG.with_borrow(|dialog| {
        (dialog.over.filter(|_| dialog.view == view)).map(|(ui_view, _)| (ui_view, dialog.insets))
    });
    if let Some((ui_view, insets)) = dialog {
        return dialog_bounds(ui_view, insets).map(|(bounds, _)| (ui_view, bounds));
    }
    crate::panels::placed(view)
        .or_else(|| crate::popovers::placed(view))
        .or_else(|| crate::reveal_window::placed(view))
}

pub(crate) fn shown_at(overlay: c_int) -> Option<(*mut c_void, Bounds<Pixels>)> {
    with_overlay(overlay, |o| {
        o.shown.as_ref().map(|shown| (o.view, shown.bounds))
    })
    .flatten()
}

pub(crate) fn restack(overlay: c_int) {
    let shown = with_overlay(overlay, |o| {
        o.shown
            .as_ref()
            .map(|shown| (o.view, shown.bounds, px(o.radius as f32)))
    });
    if let Some(Some((view, bounds, radius))) = shown {
        gpui_linux::move_overlay(view, bounds, radius);
    }
}

fn hide(overlay: c_int) -> bool {
    hide_shrinking(overlay, true)
}

fn hide_shrinking(overlay: c_int, may_shrink: bool) -> bool {
    crate::floats::overlay_hiding(overlay);
    let Some(Some((view, window, shrinks, growth))) = with_overlay(overlay, |o| {
        let shown = o.shown.take()?;
        let goes = may_shrink && (o.shrinks || o.motion.out.is_some());
        let shrinks = o.growth.filter(|_| goes && gpui_linux::overlays_blend());
        o.shrinking = shrinks.map(|_| Instant::now());
        Some((
            o.view,
            shown.window,
            shrinks.zip(o.shrinking),
            (o.shrinks, o.motion),
        ))
    }) else {
        return false;
    };
    browser::log!("browser: {} hidden", NAMES[overlay as usize]);
    let Some((origin, started)) = shrinks else {
        gpui_linux::hide_overlay(view, move || {
            lend_keyboard(window, view, false);
            if let Some(Some(open)) = with_overlay(overlay, |o| o.after_hide.take()) {
                crate::update_app_later(open);
            }
        });
        shadows::hide(overlay);
        return true;
    };
    gpui_linux::set_overlay_pointer(view, Some(&[]));
    gpui_linux::set_overlay_keyboard(view, false, left_overlay);
    lend_keyboard(window, view, false);
    let (
        shrinks,
        Growth {
            from,
            out,
            out_curve,
            ..
        },
    ) = growth;
    let (to, seconds) = (
        if shrinks { shrunk(from) } else { 1. },
        out.unwrap_or(SHRINK),
    );
    let scale = Track {
        from: 1.,
        to,
        seconds,
        curve: out_curve,
    };
    let opacity = Track {
        from: 1.,
        to: 0.,
        seconds,
        curve: out_curve,
    };
    motion::start(
        view,
        Motion {
            scale,
            origin,
            opacity,
        },
    );
    let opacity = Track {
        from: 1.,
        to: 0.,
        seconds,
        curve: out_curve,
    };
    shadows::follow(
        overlay,
        Motion {
            scale,
            origin,
            opacity,
        },
    );
    motion::after(seconds, move || {
        let gone = with_overlay(overlay, |o| {
            o.shrinking
                .take_if(|shrinking| *shrinking == started)
                .is_some()
        });
        if gone == Some(true) {
            gpui_linux::hide_overlay(view, || {});
            gpui_linux::set_overlay_pointer(view, None);
            shadows::hide(overlay);
        }
    });
    true
}

fn hide_at_once(overlay: c_int) -> bool {
    let hidden = hide_shrinking(overlay, false);
    if let Some(Some(view)) = with_overlay(overlay, |o| o.shrinking.take().map(|_| o.view)) {
        gpui_linux::hide_overlay(view, || {});
        gpui_linux::set_overlay_pointer(view, None);
        shadows::hide(overlay);
    }
    hidden
}

fn left_overlay(view: *mut c_void) {
    if crate::menu_window::keep_over(view, left_overlay) {
        return;
    }
    let overlay = OVERLAYS.with_borrow(|overlays| {
        overlays
            .iter()
            .position(|o| o.as_ref().is_some_and(|o| o.view == view))
    });
    if let Some(overlay) = overlay
        && hide(overlay as c_int)
        && let Some(dismissed) = with_overlay(overlay as c_int, |o| o.dismissed)
    {
        dismissed();
    }
}

pub(crate) fn update_window(
    view: *mut c_void,
    cx: &mut App,
    f: impl FnOnce(&mut gpui::Window, &mut App),
) {
    let mut f = Some(f);
    for window in cx.windows() {
        let done = window.update(cx, |_, window, cx| {
            if crate::ns_view(window) != view {
                return false;
            }
            if let Some(f) = f.take() {
                f(window, cx);
            }
            true
        });
        if let Ok(true) = done {
            return;
        }
    }
}

pub(crate) fn later(dismissed: extern "C" fn()) {
    if let Some(cx) = crate::CX.with_borrow(Clone::clone) {
        cx.foreground_executor()
            .spawn(async move { dismissed() })
            .detach();
    }
}

struct Dialog {
    view: *mut c_void,
    over: Option<(*mut c_void, bc::bc_id)>,
    insets: [f64; 4],
    leaving: bool,
    rests: bool,
    after_menu: bool,
}

thread_local! {
    static DIALOG: RefCell<Dialog> = const {
        RefCell::new(Dialog {
            view: std::ptr::null_mut(),
            over: None,
            insets: [0.; 4],
            leaving: false,
            rests: false,
            after_menu: false,
        })
    };
}

fn dialog_bounds(ui_view: *mut c_void, insets: [f64; 4]) -> Option<(Bounds<Pixels>, Pixels)> {
    let content = gpui_linux::embedder_size(ui_view)?;
    let [left, top, right, bottom] = insets.map(|inset| px(inset as f32));
    let bounds = Bounds::new(
        point(left, top),
        size(content.width - left - right, content.height - top - bottom),
    );
    let card = insets != [0.; 4];
    Some((
        bounds,
        px(if card {
            browser::shell::CARD_RADIUS
        } else {
            0.
        }),
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn host_add_dialog(dialog_view: *mut c_void) {
    DIALOG.with_borrow_mut(|dialog| dialog.view = dialog_view);
    gpui_linux::set_overlay_managed(dialog_view);
}

#[unsafe(no_mangle)]
pub extern "C" fn host_show_dialog(
    ui_view: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    keyboard: bool,
) {
    let Some(content) = gpui_linux::embedder_size(ui_view) else {
        return;
    };
    let insets = match width > 0. {
        true => [
            x,
            y,
            f64::from(content.width) - x - width,
            f64::from(content.height) - y - height,
        ],
        false => [0.; 4],
    };
    let (view, over) = DIALOG.with_borrow_mut(|dialog| {
        if dialog.over.is_none_or(|(over, _)| over == ui_view) {
            dialog.insets = insets;
        }
        (dialog.view, dialog.over)
    });
    if view.is_null() {
        return;
    }
    if let Some((over, window)) = over {
        place_dialog(ui_view);
        let changed = DIALOG.with_borrow_mut(|dialog| {
            let changed = over == ui_view && !dialog.leaving && dialog.rests == keyboard;
            if changed {
                dialog.rests = !keyboard;
            }
            changed
        });
        if changed {
            gpui_linux::set_overlay_keyboard(view, keyboard, left_dialog);
            lend_keyboard(window, view, keyboard);
        }
        return;
    }
    let Some((bounds, radius)) = dialog_bounds(ui_view, insets) else {
        return;
    };
    let window = crate::window_with_view(ui_view);
    DIALOG.with_borrow_mut(|dialog| {
        dialog.over = Some((ui_view, window));
        dialog.leaving = false;
        dialog.rests = !keyboard;
        dialog.after_menu = false;
    });
    if keyboard {
        lend_keyboard(window, view, true);
    }
    gpui_linux::set_overlay_pointer(view, None);
    show_over(view, ui_view, bounds, radius, keyboard, left_dialog);
    let rests = if keyboard { "" } else { " at rest" };
    browser::log!("browser: dialog window shown{rests}");
}

#[unsafe(no_mangle)]
pub extern "C" fn host_hide_dialog() {
    let (view, over) = DIALOG.with_borrow_mut(|dialog| (dialog.view, dialog.over.take()));
    let Some((_, window)) = over else {
        return;
    };
    gpui_linux::hide_overlay(view, move || {
        if DIALOG.with_borrow(|dialog| dialog.over.is_none()) {
            lend_keyboard(window, view, false);
        }
    });
    browser::log!("browser: dialog window hidden");
}

pub(crate) fn dialog_leaving() {
    let left = DIALOG.with_borrow_mut(|dialog| {
        let (_, window) = dialog.over.filter(|_| !dialog.leaving)?;
        dialog.leaving = true;
        Some((dialog.view, window))
    });
    let Some((view, window)) = left else {
        return;
    };
    gpui_linux::set_overlay_pointer(view, Some(&[]));
    gpui_linux::set_overlay_keyboard(view, false, left_dialog);
    lend_keyboard(window, view, false);
    browser::log!("browser: dialog gives the keyboard back");
}

pub(crate) fn menu_hidden() {
    let back = DIALOG.with_borrow_mut(|dialog| {
        let after_menu = std::mem::take(&mut dialog.after_menu);
        let (_, window) = dialog.over.filter(|_| after_menu && !dialog.leaving)?;
        Some((dialog.view, window))
    });
    if let Some((view, window)) = back
        && !keyboard_lent_to_another(window, view)
    {
        gpui_linux::take_overlay_keyboard(view, left_dialog);
    }
}

pub(crate) fn place_dialog(ui_view: *mut c_void) {
    let (view, over, insets) =
        DIALOG.with_borrow(|dialog| (dialog.view, dialog.over, dialog.insets));
    if over.is_some_and(|(over, _)| over == ui_view)
        && let Some((bounds, radius)) = dialog_bounds(ui_view, insets)
    {
        gpui_linux::move_overlay(view, bounds, radius);
    }
}

pub(crate) fn forget_window(ui_view: *mut c_void) {
    for overlay in 0..NAMES.len() as c_int {
        if with_overlay(overlay, |o| o.over == ui_view) == Some(true) && hide_at_once(overlay) {
            with_overlay(overlay, |o| later(o.dismissed));
        }
    }
    if DIALOG.with_borrow(|dialog| dialog.over.is_some_and(|(over, _)| over == ui_view)) {
        host_hide_dialog();
    }
}

fn left_dialog(view: *mut c_void) {
    if DIALOG.with_borrow(|dialog| dialog.leaving || dialog.rests) {
        return;
    }
    if crate::menu_window::keep_over(view, left_dialog) {
        return;
    }
    if crate::menu_window::shown().is_some() {
        DIALOG.with_borrow_mut(|dialog| dialog.after_menu = true);
        gpui_linux::set_overlay_keyboard(view, true, left_dialog);
        return;
    }
    if DIALOG.with_borrow(|dialog| dialog.over.is_some()) {
        gpui_linux::take_overlay_keyboard(view, left_dialog);
    }
}
