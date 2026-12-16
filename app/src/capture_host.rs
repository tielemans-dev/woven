use super::*;

pub(crate) struct CaptureHost {
    pub(crate) toast: Rc<ToastHost>,
}

impl capture::Host for CaptureHost {
    fn show(&self, frame: Bounds<Pixels>) {
        let (left, top) = (f64::from(frame.origin.x), f64::from(frame.origin.y));
        let (width, height) = (f64::from(frame.size.width), f64::from(frame.size.height));
        unsafe { platform::host_show_capture(front().1, left, top, width, height) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_capture() };
    }

    fn camera(&self, camera: bool) {
        unsafe { platform::host_capture_camera(camera) };
    }

    fn element_at(&self, tab: u64, at: Point<Pixels>) {
        bc_safe::tab_element_at(tab, f64::from(at.x), f64::from(at.y));
    }

    fn capture(&self, tab: u64, request: u64, full_page: bool, rect: Option<Bounds<Pixels>>) {
        let rect = rect.map_or(
            bc::bc_rect {
                x: 0.,
                y: 0.,
                width: 0.,
                height: 0.,
            },
            |rect| bc::bc_rect {
                x: f64::from(rect.origin.x),
                y: f64::from(rect.origin.y),
                width: f64::from(rect.size.width),
                height: f64::from(rect.size.height),
            },
        );
        bc_safe::tab_capture(tab, request, full_page, rect);
    }

    fn end(&self, tab: u64) {
        bc_safe::tab_capture_end(tab);
    }

    fn copy(&self, png: &[u8]) {
        #[cfg(target_os = "linux")]
        system::copy_png(png);
        #[cfg(not(target_os = "linux"))]
        unsafe {
            platform::host_copy_png(png.as_ptr(), png.len())
        };
    }

    fn save(&self, png: &[u8]) {
        #[cfg(not(feature = "prod"))]
        if capture::test_save(png) {
            return;
        }
        #[cfg(target_os = "linux")]
        system::save_png(png);
        #[cfg(not(target_os = "linux"))]
        unsafe {
            platform::host_save_png(front().1, png.as_ptr(), png.len())
        };
    }

    fn save_to_library(&self, png: &[u8]) {
        let (name, png) = (capture_name(), png.to_vec());
        update_app_later(move |cx| {
            let saved = cx.background_spawn(async move { save_capture(&name, &png) });
            cx.spawn(async move |cx| {
                if saved.await {
                    cx.update(list_captures);
                }
            })
            .detach();
        });
    }

    fn share(&self, png: &[u8], share: capture::Share) {
        let (view, at, messages) = match share {
            capture::Share::Menu(at) => (front().1, at, false),
            capture::Share::Toast(at) => (
                self.toast.view.get(),
                Bounds::new(at, size(px(1.), px(1.))),
                false,
            ),
            capture::Share::Messages => (std::ptr::null_mut(), Bounds::default(), true),
        };
        let (x, y) = (f64::from(at.origin.x), f64::from(at.origin.y));
        let (width, height) = (f64::from(at.size.width), f64::from(at.size.height));
        unsafe {
            platform::host_share_png(png.as_ptr(), png.len(), view, x, y, width, height, messages)
        };
    }

    fn desktop_picture(&self) -> Option<Vec<u8>> {
        let mut png = Vec::new();
        let context = std::ptr::from_mut(&mut png).cast::<c_void>();
        let found = unsafe { platform::host_desktop_picture(context, desktop_png) };
        (found && !png.is_empty()).then_some(png)
    }

    fn read_boards(&self, tab: u64) {
        let Some(folder) = bar_picks_host::folder(bc_safe::tab_profile(tab)) else {
            return;
        };
        update_app_later(move |cx| {
            let listed = cx.background_spawn(async move { browser::boards::list(&folder) });
            cx.spawn(async move |cx| {
                let boards = (listed.await.into_iter())
                    .map(|board| capture::Board {
                        id: board.id,
                        name: board.name.into(),
                    })
                    .collect();
                cx.update(|cx| capture::boards_listed(tab, boards, cx));
            })
            .detach();
        });
    }

    fn new_board(&self, _: u64, id: &str, png: &[u8]) {
        let (id, png) = (id.to_owned(), png.to_vec());
        update_app_later(move |cx| {
            if let Some(shell) = front_shell() {
                shell
                    .update(cx, |shell, cx| shell.new_board_with(id, Some(png), cx))
                    .ok();
            }
        });
    }

    fn add_to_board(&self, tab: u64, board: &capture::Board, png: &[u8]) -> bool {
        put_on_board(bc_safe::tab_profile(tab), &board.id, png)
    }

    fn open_board(&self, id: &str) {
        let id = id.to_owned();
        update_app_later(move |cx| {
            if let Some(shell) = front_shell() {
                shell.update(cx, |shell, cx| shell.open_board(&id, cx)).ok();
            }
        });
    }
}

fn front_shell() -> Option<WeakEntity<Shell>> {
    WINDOWS.with_borrow(|windows| windows.first().map(|window| window.shell.clone()))
}

pub(crate) fn put_on_board(profile: u64, id: &str, png: &[u8]) -> bool {
    bc_safe::board_add_capture(profile, id, png)
}

pub(crate) unsafe extern "C" fn board_capture_added(
    _: *mut c_void,
    _: bc::bc_id,
    id: *const c_char,
    arrived: bool,
) {
    let id = unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned();
    update_app_later(move |cx| {
        capture::board_answered(capture::BoardAnswer { id: &id, arrived }, cx)
    });
}

extern "C" fn desktop_png(context: *mut c_void, data: *const u8, size: usize) {
    let out = unsafe { &mut *context.cast::<Vec<u8>>() };
    out.extend_from_slice(unsafe { std::slice::from_raw_parts(data, size) });
}

pub(crate) fn media_dir() -> PathBuf {
    PathBuf::from(profile_dir()).join("Media")
}

pub(crate) fn save_capture(name: &str, png: &[u8]) -> bool {
    let media = media_dir();
    let stem = name.trim_end_matches(".png");
    let path = (1..)
        .map(|n| match n {
            1 => media.join(name),
            n => media.join(format!("{stem} ({n}).png")),
        })
        .find(|path| !path.exists())
        .unwrap_or_default();
    match std::fs::create_dir_all(&media).and_then(|_| std::fs::write(&path, png)) {
        Ok(()) => {
            log!("browser: saved to library {}", path.display());
            true
        }
        Err(error) => {
            log!(
                "couldn't save to the library at {}: {error}",
                path.display()
            );
            false
        }
    }
}

pub(crate) fn list_captures(cx: &mut App) {
    let listed = cx.background_spawn(async {
        let entries = std::fs::read_dir(media_dir())
            .into_iter()
            .flatten()
            .flatten();
        let mut captures: Vec<_> = entries
            .filter_map(|entry| {
                let modified = entry.metadata().ok()?.modified().ok()?;
                let saved = modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_millis();
                let name = entry.file_name().into_string().ok()?;
                let path = entry.path().into_os_string().into_string().ok()?;
                Some(shell::Captured {
                    path: path.into(),
                    name: name.into(),
                    saved: saved as f64,
                })
            })
            .collect();
        captures.sort_by(|a, b| b.saved.total_cmp(&a.saved));
        captures
    });
    cx.spawn(async move |_| {
        let captures = listed.await;
        log!("browser: library captures {}", captures.len());
        update_shells(|shell, cx| shell.set_captures(captures.clone(), cx));
    })
    .detach();
}

pub(crate) fn capture_name() -> String {
    let mut name = [0 as c_char; 64];
    unsafe { platform::host_capture_name(name.as_mut_ptr(), name.len()) };
    unsafe { CStr::from_ptr(name.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

pub(crate) extern "C" fn capture_dismissed() {
    update_app(capture::dismissed);
}

pub(crate) unsafe extern "C" fn tab_element_box(
    _: *mut c_void,
    tab: bc::bc_id,
    x: f64,
    y: f64,
    box_: bc::bc_rect,
) {
    let at = point(px(x as f32), px(y as f32));
    let found = (box_.width > 0. && box_.height > 0.).then(|| {
        Bounds::new(
            point(px(box_.x as f32), px(box_.y as f32)),
            size(px(box_.width as f32), px(box_.height as f32)),
        )
    });
    update_app_later(move |cx| capture::element_box(tab, at, found, cx));
}

pub(crate) unsafe extern "C" fn tab_captured(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    png: *const u8,
    size: usize,
    width: i32,
    height: i32,
) {
    log!("browser: tab {tab} captured {request}: {width}x{height}, {size} bytes");
    let png = (!png.is_null()).then(|| unsafe { std::slice::from_raw_parts(png, size) }.to_vec());
    update_app_later(move |cx| capture::captured(tab, request, png, cx));
}

pub(crate) unsafe extern "C" fn trace_recorded(_: *mut c_void, json: *const c_char, size: usize) {
    log!("browser: trace recorded {size} bytes");
    let json = (!json.is_null()).then(|| unsafe { std::slice::from_raw_parts(json.cast(), size) });
    let json = json.map(<[u8]>::to_vec);
    update_app_later(move |cx| shell::trace_recorded(json, cx));
}

pub(crate) unsafe extern "C" fn tab_pictured(
    _: *mut c_void,
    tab: bc::bc_id,
    request: u64,
    bgra: *const u8,
    width: i32,
    height: i32,
) {
    log!("browser: tab {tab} pictured {request}: {width}x{height}");
    browser::log_handover("picture in", &format!("tab {tab}, {width}x{height}"));
    let (width, height) = (width.max(0) as u32, height.max(0) as u32);
    let size = width as usize * height as usize * 4;
    let picture = (!bgra.is_null() && size > 0)
        .then(|| unsafe { std::slice::from_raw_parts(bgra, size) }.to_vec())
        .and_then(|bgra| PagePicture::from_bgra(bgra, width, height));
    if let Some(cx) = CX.with_borrow(Clone::clone) {
        let shells = WINDOWS
            .with_borrow(|windows| windows.iter().map(|window| window.shell.clone()).collect());
        shell::picture_answered(shells, request, picture, &cx);
    }
}

#[derive(Clone, Copy)]
struct PagePress {
    tab: bc::bc_id,
    at: Point<Pixels>,
    dragging: bool,
}

thread_local! {
    static PAGE_PRESS: Cell<Option<PagePress>> = const { Cell::new(None) };
}

fn page_point(x: f64, y: f64) -> Point<Pixels> {
    point(px(x as f32), px(y as f32))
}

pub(crate) unsafe extern "C" fn tab_press_before_page(
    _: *mut c_void,
    tab: bc::bc_id,
    modifiers: u32,
    x: f64,
    y: f64,
) -> bool {
    #[cfg(target_os = "linux")]
    crate::temporary::idle::page_input(tab);
    let command = match shell::OFF_THE_MAC {
        true => bc::BC_MODIFIER_CONTROL,
        false => bc::BC_MODIFIER_META,
    };
    if modifiers != bc::BC_MODIFIER_SHIFT | command {
        return false;
    }
    let at = page_point(x, y);
    PAGE_PRESS.set(Some(PagePress {
        tab,
        at,
        dragging: false,
    }));
    true
}

pub(crate) unsafe extern "C" fn tab_press_moved(_: *mut c_void, tab: bc::bc_id, x: f64, y: f64) {
    let Some(press) = PAGE_PRESS.get().filter(|press| press.tab == tab) else {
        return;
    };
    let at = page_point(x, y);
    if !press.dragging {
        if (at - press.at).magnitude() < f64::from(capture::DRAG) {
            return;
        }
        PAGE_PRESS.set(Some(PagePress {
            dragging: true,
            ..press
        }));
        let from = Some(press.at);
        update_tab_window(tab, |shell, cx| shell.capture_pane(tab, None, from, cx));
    }
    update_app(|cx| capture::page_dragged(tab, at, cx));
}

pub(crate) unsafe extern "C" fn tab_press_released(
    _: *mut c_void,
    tab: bc::bc_id,
    x: f64,
    y: f64,
) -> bool {
    let Some(press) = PAGE_PRESS.take().filter(|press| press.tab == tab) else {
        return false;
    };
    if press.dragging {
        update_app(|cx| {
            capture::page_dragged(tab, page_point(x, y), cx);
            capture::page_released(tab, cx);
        });
    }
    press.dragging
}
