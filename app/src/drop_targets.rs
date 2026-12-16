use std::ffi::c_void;

use browser::log;
use browser::shell::Shell;
use gpui::{
    App, Bounds, Context, Global, TitlebarOptions, WeakEntity, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, prelude::*, px, size,
};

use woven_ui::drag::Side;

use crate::platform;

pub struct DropTargets {
    shell: WeakEntity<Shell>,
    zone: Option<Side>,
}

struct DropTargetsWindow(WindowHandle<DropTargets>);

impl Global for DropTargetsWindow {}

pub fn open(cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(100.), px(100.)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: None,
        }),
        kind: WindowKind::Floating,
        show: false,
        focus: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let window = cx.open_window(options, |_, cx| {
        cx.new(|_| DropTargets {
            shell: WeakEntity::new_invalid(),
            zone: None,
        })
    });
    match window {
        Ok(window) => {
            if let Ok(view) = window.update(cx, |_, window, _| crate::ns_view(window)) {
                unsafe { platform::host_add_drop_targets(view) };
                cx.set_global(DropTargetsWindow(window));
            }
        }
        Err(error) => log!("couldn't open the drop targets' window: {error}"),
    }
}

pub fn zone(side: Option<Side>, ui_view: *mut c_void, cx: &mut App) {
    let Some(window) = cx
        .try_global::<DropTargetsWindow>()
        .map(|targets| targets.0)
    else {
        return;
    };
    window
        .update(cx, |targets, _, cx| {
            targets.zone = side;
            if side.is_some() {
                targets.shell = crate::shell_with_view(ui_view);
            }
            cx.notify();
        })
        .ok();
}

pub fn show(shown: bool, ui_view: *mut c_void, cx: &mut App) {
    let Some(window) = cx
        .try_global::<DropTargetsWindow>()
        .map(|targets| targets.0)
    else {
        return;
    };
    if shown {
        window
            .update(cx, |targets, _, cx| {
                targets.shell = crate::shell_with_view(ui_view);
                cx.notify();
            })
            .ok();
        unsafe { platform::host_show_drop_targets(ui_view) };
    } else {
        unsafe { platform::host_hide_drop_targets() };
    }
}

impl Render for DropTargets {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match (self.shell.upgrade(), self.zone) {
            (Some(shell), Some(side)) => shell.read(cx).drop_zone(side, window, cx),
            (Some(shell), None) => shell.read(cx).over_page(window, cx),
            (None, _) => div().into_any_element(),
        }
    }
}
