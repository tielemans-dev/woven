use std::{cell::RefCell, ffi::c_void};

use gpui::{Bounds, Pixels, point, px, size};

thread_local! {
    static REVEALS: RefCell<Vec<(*mut c_void, *mut c_void, bool)>> =
        const { RefCell::new(Vec::new()) };
    static RIGHT: RefCell<Vec<*mut c_void>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn host_set_sidebar_right(ui_view: *mut c_void, right: bool) {
    RIGHT.with_borrow_mut(|all| {
        all.retain(|&each| each != ui_view);
        if right {
            all.push(ui_view);
        }
    });
    place(ui_view);
}

pub(crate) fn sidebar_right(ui_view: *mut c_void) -> bool {
    RIGHT.with_borrow(|all| all.contains(&ui_view))
}

fn reveal_x(ui_view: *mut c_void, content: Pixels, width: Pixels) -> Pixels {
    match sidebar_right(ui_view) {
        true => content - width,
        false => px(0.),
    }
}

fn ignore(_: *mut c_void) {}

#[unsafe(no_mangle)]
pub extern "C" fn host_add_reveal(
    ui_view: *mut c_void,
    reveal_view: *mut c_void,
    _pointer_moved: extern "C" fn(ui_view: *mut c_void, x: f64),
) {
    gpui_linux::set_overlay_panel(reveal_view, ignore);
    REVEALS.with_borrow_mut(|all| {
        all.retain(|&(each, ..)| each != ui_view);
        all.push((ui_view, reveal_view, false));
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn host_show_reveal(ui_view: *mut c_void, width: f64) {
    let Some((view, was_shown)) = REVEALS.with_borrow_mut(|all| {
        let reveal = all.iter_mut().find(|(each, ..)| *each == ui_view)?;
        Some((reveal.1, std::mem::replace(&mut reveal.2, true)))
    }) else {
        return;
    };
    let Some(content) = gpui_linux::embedder_size(ui_view) else {
        return;
    };
    let width = px(width as f32);
    let bounds = Bounds::new(
        point(reveal_x(ui_view, content.width, width), px(0.)),
        size(width, content.height),
    );
    crate::overlays::show_over(view, ui_view, bounds, px(0.), false, ignore);
    if !was_shown {
        browser::log!("browser: reveal window shown");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn host_hide_reveal(ui_view: *mut c_void) {
    let view = REVEALS.with_borrow_mut(|all| {
        let reveal = all.iter_mut().find(|(each, ..)| *each == ui_view)?;
        std::mem::replace(&mut reveal.2, false).then_some(reveal.1)
    });
    if let Some(view) = view {
        gpui_linux::hide_overlay(view, || {});
    }
}

pub(crate) fn shown() -> Vec<*mut c_void> {
    REVEALS.with_borrow(|all| {
        (all.iter())
            .filter(|&&(.., shown)| shown)
            .map(|&(_, view, _)| view)
            .collect()
    })
}

pub(crate) fn placed(view: *mut c_void) -> Option<(*mut c_void, Bounds<Pixels>)> {
    let ui_view = REVEALS.with_borrow(|all| {
        (all.iter())
            .find(|&&(_, each, shown)| each == view && shown)
            .map(|&(ui_view, ..)| ui_view)
    })?;
    let own = gpui_linux::overlay_size(view)?;
    let content = gpui_linux::embedder_size(ui_view)?;
    let x = reveal_x(ui_view, content.width, own.width);
    Some((ui_view, Bounds::new(point(x, px(0.)), own)))
}

pub(crate) fn place(ui_view: *mut c_void) {
    let view = REVEALS.with_borrow(|all| {
        (all.iter())
            .find(|&&(each, _, shown)| each == ui_view && shown)
            .map(|&(_, view, _)| view)
    });
    if let Some(view) = view
        && let (Some(content), Some(own)) = (
            gpui_linux::embedder_size(ui_view),
            gpui_linux::overlay_size(view),
        )
    {
        let x = reveal_x(ui_view, content.width, own.width);
        let bounds = Bounds::new(point(x, px(0.)), size(own.width, content.height));
        gpui_linux::move_overlay(view, bounds, px(0.));
    }
}

pub(crate) fn forget_window(ui_view: *mut c_void) {
    host_hide_reveal(ui_view);
    REVEALS.with_borrow_mut(|all| all.retain(|&(each, ..)| each != ui_view));
    RIGHT.with_borrow_mut(|all| all.retain(|&each| each != ui_view));
}
