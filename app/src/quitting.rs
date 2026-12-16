use super::*;

pub(crate) fn launch_frame_path() -> String {
    format!("{}/launch-frame", profile_dir())
}

pub(crate) fn launch_layout_path() -> String {
    format!("{}/launch-picture-layout", profile_dir())
}

pub(crate) fn quit_because(why: &str) {
    log!("browser: quit for {why}");
    bc_safe::quit();
}

pub(crate) fn restart_because(why: &str) {
    log!("browser: restart for {why}");
    bc_safe::restart();
}

pub(crate) unsafe extern "C" fn quit_going_ahead(_: *mut c_void, restarting: bool) -> bool {
    log!(
        "browser: quit going ahead{}",
        if restarting { ", restarting" } else { "" }
    );
    shell::quit_goes_ahead();
    broom_host::quitting();
    #[cfg(target_os = "linux")]
    gpui_linux::embedder_windows_going();
    restarting && relaunch_into_update()
}

pub(crate) unsafe extern "C" fn private_session_ended(_: *mut c_void, profile: bc::bc_id) {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    crate::temporary::private_ended(profile);
    log!("browser: private session ended {profile}");
}

pub(crate) unsafe extern "C" fn stopping(_: *mut c_void) {
    log!("browser: stopping");
    safe_start_host::stopping();
    #[cfg(not(target_os = "linux"))]
    unsafe {
        platform::host_finish_update()
    };
    unsafe { platform::host_forget_secret() };
    let spaces = WINDOWS.with_borrow(|windows| !windows.is_empty());
    update_app(|cx| {
        if let Some(agents) = browser::agents::global(cx) {
            agents.update(cx, |agents, cx| agents.end_tasks(spaces, cx));
        }
    });
}

pub(crate) fn restart_browser(cx: &mut App) {
    cx.defer(save_launch_picture);
    bc_safe::restart();
}

pub(crate) extern "C" fn launch_picture_on_resigning() {
    update_app_later(|cx| {
        if !shell::quit_gone_ahead() {
            save_launch_picture(cx);
        }
    });
}

#[cfg(target_os = "windows")]
fn sidebar_pixels(
    window: AnyWindowHandle,
    width: f64,
    right: bool,
    cx: &mut App,
) -> Option<(Vec<u8>, usize)> {
    let (image, scale) = cx
        .update_window(window, |_, window, _| {
            (window.render_to_image(), window.scale_factor())
        })
        .ok()?;
    let image = image.ok()?;
    let (across, rows) = (image.width() as usize, image.height() as usize);
    let columns = ((width * f64::from(scale)).round() as usize).min(across);
    if columns == 0 || rows == 0 {
        return None;
    }
    let from = if right { across - columns } else { 0 };
    let mut pixels = Vec::with_capacity(columns * rows * 4);
    for row in image.as_raw().chunks_exact(across * 4) {
        for pixel in row[from * 4..(from + columns) * 4].chunks_exact(4) {
            pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    Some((pixels, columns))
}

pub(crate) fn save_launch_picture(cx: &mut App) {
    let Some(window) = WINDOWS.with_borrow(|windows| windows.iter().find(|w| w.regular()).cloned())
    else {
        return;
    };
    save_launch_frame(window.ui_view);
    if !bc_safe::restore_windows() {
        forget_launch_pictures();
        log!("browser: launch picture not taken");
        return;
    }
    let shell = window.shell.upgrade();
    let width = shell
        .as_ref()
        .map_or(0., |shell| shell.read(cx).card_left());
    let (mut x, mut y, mut frame_width, mut frame_height) = (0., 0., 0., 0.);
    let framed = unsafe {
        platform::host_window_frame(
            window.ui_view,
            &mut x,
            &mut y,
            &mut frame_width,
            &mut frame_height,
        )
    };
    let layout = shell
        .filter(|_| framed)
        .map(|shell| shell.read(cx).launch_picture(frame_width, frame_height));
    let Ok(profile) = CString::new(profile_dir()) else {
        return;
    };
    let profile = profile.as_ptr();
    let right = layout.is_some_and(|layout| layout.right);
    #[cfg(not(target_os = "windows"))]
    let taken =
        unsafe { platform::host_save_launch_picture(window.ui_view, profile, width.into(), right) };
    #[cfg(target_os = "windows")]
    let taken =
        sidebar_pixels(window.handle, width.into(), right, cx).is_some_and(|(pixels, columns)| {
            let rows = pixels.len() / 4 / columns;
            unsafe {
                platform::host_save_launch_pixels(
                    window.ui_view,
                    profile,
                    pixels.as_ptr(),
                    columns,
                    rows,
                )
            }
        });
    if let Some(layout) = layout.filter(|_| taken) {
        _ = std::fs::write(launch_layout_path(), launch_picture::line(&layout));
    }
    log!(
        "browser: launch picture {}",
        if taken { "taken" } else { "not taken" }
    );
}

pub(crate) fn forget_launch_pictures() {
    let Ok(files) = std::fs::read_dir(profile_dir()) else {
        return;
    };
    for file in files.flatten() {
        let name = file.file_name();
        if name.to_string_lossy().starts_with("launch-picture-") {
            _ = std::fs::remove_file(file.path());
        }
    }
}

pub(crate) fn save_launch_frame(ui_view: *mut c_void) {
    let (mut x, mut y, mut width, mut height) = (0., 0., 0., 0.);
    if unsafe { platform::host_window_frame(ui_view, &mut x, &mut y, &mut width, &mut height) } {
        _ = std::fs::write(launch_frame_path(), format!("{x} {y} {width} {height}\n"));
        return;
    }
    #[cfg(target_os = "windows")]
    if unsafe {
        platform::host_window_restored_frame(ui_view, &mut x, &mut y, &mut width, &mut height)
    } {
        _ = std::fs::write(
            launch_frame_path(),
            format!("{x} {y} {width} {height} maximized\n"),
        );
    }
}
