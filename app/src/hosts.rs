use super::*;
use browser::bc_safe;

pub(crate) const COMMAND_BAR: c_int = 0;

pub(crate) const FOLDER_PREVIEW: c_int = 3;

pub(crate) const BOOST_EDITOR: c_int = 4;

pub(crate) const TAB_SWITCHER: c_int = 5;

pub(crate) const SITE_CONTROLS: c_int = 7;

pub(crate) fn show_menu(
    ui_view: *mut c_void,
    items: Vec<MenuEntry>,
    at: Point<Pixels>,
    in_reveal: bool,
    look: menu::Look,
    chosen: menu::Chosen,
    cx: &mut App,
) {
    with_overlays(
        move |cx| {
            MENU_OVER.set((ui_view, in_reveal));
            let area = menu_area(ui_view, in_reveal);
            menu::show(
                menu::Request {
                    items,
                    at,
                    area,
                    look,
                    chosen,
                    reorder: None,
                },
                cx,
            );
        },
        cx,
    );
}

pub(crate) fn menu_area(ui_view: *mut c_void, in_reveal: bool) -> Bounds<Pixels> {
    let mut area = [0f64; 4];
    unsafe { platform::host_menu_area(ui_view, in_reveal, area.as_mut_ptr()) };
    let [left, top, right, bottom] = area.map(|edge| px(edge as f32));
    Bounds::from_corners(point(left, top), point(right, bottom))
}

pub(crate) fn prepare_over(ui_view: *mut c_void, cx: &mut App) -> Bounds<Pixels> {
    with_overlays(
        move |cx| {
            MENU_OVER.set((ui_view, false));
            browser::lazy_window::ready::<menu::ContextMenu>(cx);
        },
        cx,
    );
    menu_area(ui_view, false)
}

pub(crate) struct DialogHost;

impl dialog::Host for DialogHost {
    fn show(&self, window: Option<u64>, over: Option<Bounds<Pixels>>, keyboard: bool) {
        let view = window.and_then(ui_view_of).unwrap_or(front().1);
        let over = rect(over.unwrap_or_default());
        unsafe {
            platform::host_show_dialog(view, over.x, over.y, over.width, over.height, keyboard)
        };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_dialog() };
    }

    fn hold_keys(&self) {
        #[cfg(target_os = "linux")]
        crate::overlays::dialog_leaving();
        #[cfg(not(target_os = "linux"))]
        unsafe {
            platform::host_hold_keys()
        };
    }

    fn let_go(&self) {
        #[cfg(target_os = "macos")]
        unsafe {
            platform::host_dialog_leaving()
        };
    }

    fn give_held_keys(&self) {
        unsafe { platform::host_release_held_keys() };
    }
}

pub(crate) struct SiteControlsHost {
    pub(crate) view: Cell<*mut c_void>,
}

pub(crate) fn set_site_controls_shape(corners: &[(f32, f32, f32)]) {
    let flat: Vec<f64> = (corners.iter())
        .flat_map(|&(x, y, radius)| [f64::from(x), f64::from(y), f64::from(radius)])
        .collect();
    unsafe { platform::host_set_site_controls_shape(flat.as_ptr(), corners.len()) };
}

impl site_controls::Host for SiteControlsHost {
    fn show(&self, at: Point<Pixels>, size: gpui::Size<Pixels>, corners: &[(f32, f32, f32)]) {
        set_site_controls_shape(corners);
        let (left, top) = (f64::from(at.x), f64::from(at.y));
        let (width, height) = (f64::from(size.width), f64::from(size.height));
        unsafe { platform::host_show_site_controls(front().1, left, top, width, height) };
    }

    fn set_height(&self, height: f32, corners: &[(f32, f32, f32)]) {
        set_site_controls_shape(corners);
        unsafe { platform::host_set_site_controls_height(f64::from(height)) };
    }

    fn drew(&self, scale: f32, opacity: f32, origin: Point<Pixels>) {
        let (x, y) = (f64::from(origin.x), f64::from(origin.y));
        unsafe { platform::host_site_controls_drew(scale.into(), opacity.into(), x, y) };
    }

    fn release(&self) {
        unsafe { platform::host_release_site_controls() };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_site_controls() };
    }

    fn read(&self, tab: u64) {
        bc_safe::tab_site_controls(tab);
    }

    fn stop_reading(&self) {
        bc_safe::site_controls_close();
    }

    fn set_permission(&self, tab: u64, kind: i32, value: site_controls::Value) {
        let value = match value {
            site_controls::Value::Allow => bc::BC_SITE_ALLOW,
            site_controls::Value::Block => bc::BC_SITE_BLOCK,
            site_controls::Value::Ask => bc::BC_SITE_ASK,
        };
        bc_safe::tab_set_site_permission(tab, kind, value as i32);
    }

    fn reset_permissions(&self, tab: u64) {
        bc_safe::tab_reset_site_permissions(tab);
    }

    fn remove_device(&self, tab: u64, index: usize) {
        bc_safe::tab_remove_site_device(tab, index);
    }

    fn set_system_engine(&self, tab: u64, on: bool) {
        match on {
            true => use_system_engine(tab),
            false => leave_system_engine(tab),
        }
    }

    fn allow_saving(&self, tab: u64, login: &passwords::Login) {
        remove_login(bc_safe::tab_profile(tab), login);
    }

    fn set_developer_mode(&self, tab: u64, on: bool) {
        bc_safe::tab_set_developer_mode(tab, on);
    }

    fn set_boost(&self, tab: u64, on: bool) {
        update_app_later(move |cx| {
            if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
                shell.update(cx, |shell, cx| shell.set_tab_boost_on(tab, on, cx));
            }
        });
    }

    fn set_recent(&self, tab: u64, on: bool, cx: &mut App) {
        let shell = tab_window(tab, cx).and_then(|window| window.shell.upgrade());
        if let Some(site) = shell.and_then(|shell| shell.read(cx).recent_site(tab)) {
            crate::settings::set_recent_site(site, on, cx);
        }
    }

    fn turn_on_arrangement(&self, tab: u64) {
        update_app_later(move |cx| {
            if let Some(shell) = tab_window(tab, cx).and_then(|window| window.shell.upgrade()) {
                shell.update(cx, |shell, cx| shell.turn_on_arrangement(tab, cx));
            }
        });
    }

    fn set_ad_blocking(&self, tab: u64, on: bool) {
        bc_safe::tab_set_ad_blocking(tab, on);
        update_app_later(settings::refresh);
    }

    fn run(&self, run: site_controls::Run, tab: u64, cx: &mut App) {
        let Some(window) = tab_window(tab, cx) else {
            return;
        };
        match run {
            site_controls::Run::Command(command) => {
                window
                    .shell
                    .update(cx, |shell, cx| shell.run(command, "site-controls", cx))
                    .ok();
            }
            site_controls::Run::Share(frame) => {
                let Some((url, title)) = window.shell.upgrade().map(|shell| {
                    let shell = shell.read(cx);
                    (shell.page(tab).url.clone(), shell.title(tab))
                }) else {
                    return;
                };
                share_page(&window, &url, &title, frame);
            }
            site_controls::Run::Sensitive(on) => {
                crate::agents_core::update(move |agents, cx| {
                    agents.mark_tab_sensitive(tab, on, cx)
                });
            }
            site_controls::Run::SiteSettings => {
                let url = window
                    .shell
                    .upgrade()
                    .map(|shell| shell.read(cx).page(tab).url.clone());
                let settings = url.and_then(|url| site_controls::site_settings_url(&url));
                open_tab(
                    window.id,
                    settings.as_deref().unwrap_or("chrome://settings/content"),
                );
            }
            site_controls::Run::Extension(id, tile) => {
                window
                    .shell
                    .update(cx, |shell, cx| shell.run_extension_from(&id, tile, cx))
                    .ok();
            }
            site_controls::Run::OpenInProfile(profile) => {
                window
                    .shell
                    .update(cx, |shell, cx| shell.open_in_profile(tab, profile, cx))
                    .ok();
            }
            site_controls::Run::NewSpaceInProfile(profile) => {
                window
                    .shell
                    .update(cx, |shell, cx| shell.new_space_in_profile(profile, cx))
                    .ok();
            }
            site_controls::Run::Certificate => bc_safe::tab_show_certificate(tab),
            site_controls::Run::RemoveLogin(login) => {
                let profile = bc_safe::tab_profile(tab);
                let (message, detail) = passwords::question(&login);
                let confirmed = Box::new(move |_: &mut App| remove_login(profile, &login));
                dialog::ask(None, message, detail, "Remove", confirmed, cx);
            }
            site_controls::Run::Passwords => {
                let profile = bc_safe::tab_profile(tab);
                settings::show_passwords(Some(profile).filter(|&profile| profile != 0), cx);
            }
            site_controls::Run::ExtensionItem(id, item) => {
                window
                    .shell
                    .update(cx, |shell, cx| shell.extension_item(&id, item, cx))
                    .ok();
            }
        }
    }

    fn menu(
        &self,
        items: Vec<MenuEntry>,
        position: Point<Pixels>,
        look: menu::Look,
        chosen: Box<dyn FnOnce(Option<usize>, &mut App)>,
        cx: &mut App,
    ) {
        let chosen = menu::picked(chosen);
        show_menu(self.view.get(), items, position, false, look, chosen, cx);
    }

    fn tooltip(&self, tip: Option<(SharedString, tooltip::Anchor)>, cx: &mut App) {
        match tip {
            Some((text, anchor)) => {
                tooltip::hover(front().0, tooltip::Tip::named(text), anchor, cx)
            }
            None => tooltip::dismiss(cx),
        }
    }

    fn has_share_sheet(&self) -> bool {
        has_share_sheet()
    }
}

thread_local! {
    pub(crate) static MENU_OVER: Cell<(*mut c_void, bool)> = const { Cell::new((std::ptr::null_mut(), false)) };
}

pub(crate) struct MenuHost;

impl menu::Host for MenuHost {
    fn show(&self, frame: Bounds<Pixels>, panels: &[Bounds<Pixels>]) {
        #[cfg(target_os = "linux")]
        menu_window::set_panels(panels);
        #[cfg(not(target_os = "linux"))]
        let _ = panels;
        let (ui_view, in_reveal) = MENU_OVER.get();
        let (left, top) = (f64::from(frame.origin.x), f64::from(frame.origin.y));
        let (width, height) = (f64::from(frame.size.width), f64::from(frame.size.height));
        unsafe { platform::host_show_menu_window(ui_view, in_reveal, left, top, width, height) };
        #[cfg(target_os = "linux")]
        crate::menu_outside::exclude_panels(panels);
    }

    #[cfg(target_os = "macos")]
    fn glass(&self, panels: &[(Bounds<Pixels>, f32)], light: bool) {
        let flat: Vec<f64> = (panels.iter())
            .flat_map(|(at, radius)| {
                [at.origin.x, at.origin.y, at.size.width, at.size.height]
                    .map(f64::from)
                    .into_iter()
                    .chain([f64::from(*radius)])
            })
            .collect();
        unsafe { platform::host_set_menu_glass(flat.as_ptr(), panels.len(), light) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_menu_window() };
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn press_under(&self, at: Point<Pixels>, cx: &mut App) -> bool {
        let (ui_view, in_reveal) = MENU_OVER.get();
        if ui_view.is_null() || in_reveal {
            return false;
        }
        press_right_under(ui_view, at, cx)
    }

    #[cfg(target_os = "linux")]
    fn blends(&self) -> bool {
        gpui_linux::overlays_blend()
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn press_right_under(ui_view: *mut c_void, at: Point<Pixels>, cx: &mut App) -> bool {
    let over = handle_with_view(ui_view).or_else(|| {
        cx.windows().into_iter().find(|window| {
            (window.update(cx, |_, window, _| ns_view(window) == ui_view)).unwrap_or(false)
        })
    });
    let Some(over) = over else {
        return false;
    };
    cx.defer(move |cx| {
        (over.update(cx, |_, window, cx| {
            let press = gpui::MouseDownEvent {
                button: gpui::MouseButton::Right,
                position: at,
                modifiers: window.modifiers(),
                click_count: 1,
                first_mouse: false,
            };
            window.dispatch_event(gpui::PlatformInput::MouseDown(press), cx);
        }))
        .ok();
    });
    true
}

pub(crate) extern "C" fn menu_pointer(kind: i32, x: f64, y: f64) -> bool {
    let event = match kind {
        0 => menu::Pointer::Moved,
        1 => menu::Pointer::Pressed,
        2 => menu::Pointer::RightPressed,
        3 => menu::Pointer::Released,
        _ => menu::Pointer::Scrolled,
    };
    let mut taken = false;
    update_app(|cx| taken = menu::pointer(event, point(px(x as f32), px(y as f32)), cx));
    taken
}

pub(crate) extern "C" fn menu_dismissed() {
    update_app(menu::dismissed);
}

#[cfg(target_os = "macos")]
pub(crate) extern "C" fn menu_undo() -> bool {
    let mut undone = false;
    update_app(|cx| undone = menu::undo_reorder(cx));
    undone
}

pub(crate) extern "C" fn menu_choose(title: *const c_char) -> bool {
    let title = unsafe { CStr::from_ptr(title) }
        .to_string_lossy()
        .into_owned();
    let mut chosen = false;
    update_app(|cx| chosen = menu::choose(&title, cx));
    chosen
}

pub(crate) extern "C" fn site_controls_dismissed() {
    update_app(site_controls::dismissed);
}

thread_local! {
    pub(crate) static TOAST_VIEW: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
}

pub(crate) struct MiniBarHost;

impl browser::mini_bar::Host for MiniBarHost {
    fn show(&self, window: u64, place: Bounds<Pixels>) {
        let Some(view) = ui_view_of(window) else {
            return;
        };
        let (x, y) = (place.origin.x.into(), place.origin.y.into());
        let (width, height) = (place.size.width.into(), place.size.height.into());
        unsafe { platform::host_show_mini_bar(view, x, y, width, height) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_mini_bar() };
    }
}

pub(crate) struct ToastHost {
    pub(crate) view: Cell<*mut c_void>,
}

impl toast::Host for ToastHost {
    fn show(&self) {
        unsafe { platform::host_show_toast(front().1) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_toast() };
    }

    fn take_clicks(&self, takes: bool) {
        unsafe { platform::host_toast_takes_clicks(takes) };
    }

    fn plate(&self, bounds: Bounds<Pixels>) {
        let (x, y) = (bounds.origin.x.into(), bounds.origin.y.into());
        let (width, height) = (bounds.size.width.into(), bounds.size.height.into());
        unsafe { platform::host_set_toast_plate(x, y, width, height) };
    }
}

pub(crate) struct FootBarHost;

impl browser::foot_bar::Host for FootBarHost {
    fn show(&self, window: u64, place: browser::foot_bar::Place) {
        let Some(view) = ui_view_of(window) else {
            return;
        };
        let (width, height) = (place.size.width.into(), place.size.height.into());
        let (left, right, bottom) = (place.left.into(), place.right.into(), place.bottom.into());
        unsafe { platform::host_show_foot_bar(view, left, right, bottom, width, height) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_foot_bar() };
    }
}

fn field_window_hidden() {
    update_app_later(|cx| update_shells_in(cx, |shell, cx| shell.field_let_go(cx)));
}

pub(crate) struct OfferHost {
    pub(crate) ui_view: *mut c_void,
}

impl offer::Host for OfferHost {
    fn show(&self) {
        unsafe { platform::host_show_offer(self.ui_view) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_offer(self.ui_view) };
        field_window_hidden();
    }

    fn answer(&self, tab: u64, answer: offer::Answer, username: &str) {
        let answer = match answer {
            offer::Answer::Accept => bc::BC_OFFER_ACCEPT,
            offer::Answer::Never => bc::BC_OFFER_NEVER,
            offer::Answer::NotNow => bc::BC_OFFER_NOT_NOW,
        };
        bc_safe::tab_answer_offer(tab, answer as i32, username);
    }
}

pub(crate) struct TabSwitcherHost;

impl tab_switcher::Host for TabSwitcherHost {
    fn show(&self, window: u64, viewport: gpui::Size<Pixels>) {
        let Some(view) = ui_view_of(window) else {
            return;
        };
        let (width, height) = (f64::from(viewport.width), f64::from(viewport.height));
        #[cfg(target_os = "linux")]
        crate::keys::hold_keys_for_overlay();
        unsafe {
            platform::host_set_overlay_elevation(TAB_SWITCHER, 0., 0., 0., 0., 0.);
            platform::host_set_overlay_height(TAB_SWITCHER, height);
            platform::host_show_overlay(TAB_SWITCHER, view, true, 0., height / 2., width);
        }
    }

    fn hide(&self) {
        unsafe { platform::host_hide_overlay(TAB_SWITCHER) };
    }
}

pub(crate) extern "C" fn tab_switcher_dismissed() {
    update_app(tab_switcher::dismissed);
}

pub(crate) struct BoostEditorHost;

impl boost_editor::Host for BoostEditorHost {
    fn show(&self, window: u64, left: f32, top: f32, corners: &[(f32, f32, f32)]) {
        let Some(view) = ui_view_of(window) else {
            return;
        };
        let shape: Vec<f64> = corners
            .iter()
            .flat_map(|&(x, y, radius)| [x, y, radius].map(f64::from))
            .collect();
        let (x, y, _) = corners[0];
        let (left, top, width) = (left.into(), top.into(), boost_editor::WIDTH.into());
        unsafe {
            platform::host_set_overlay_shape(BOOST_EDITOR, shape.as_ptr(), shape.len() / 3);
            platform::host_set_overlay_growth(BOOST_EDITOR, x.into(), y.into());
            platform::host_show_overlay(BOOST_EDITOR, view, false, left, top, width);
        }
    }

    fn resize(&self, height: f32, corners: &[(f32, f32, f32)]) {
        let shape: Vec<f64> = corners
            .iter()
            .flat_map(|&(x, y, radius)| [x, y, radius].map(f64::from))
            .collect();
        unsafe {
            platform::host_set_overlay_shape(BOOST_EDITOR, shape.as_ptr(), shape.len() / 3);
            platform::host_set_overlay_height(BOOST_EDITOR, height.into());
        }
    }

    fn hide(&self) {
        unsafe { platform::host_hide_overlay(BOOST_EDITOR) };
        field_window_hidden();
    }
}

pub(crate) extern "C" fn boost_editor_dismissed() {
    update_app(boost_editor::dismissed);
}

pub(crate) struct TooltipHost;

impl tooltip::Host for TooltipHost {
    fn show(&self, over: tooltip::Over, left: f32, top: f32) {
        let (view, overlay) = match over {
            tooltip::Over::Window(window) => (ui_view_of(window), -1),
            tooltip::Over::Overlay(overlay) => (Some(front().1), overlay),
        };
        let Some(view) = view.filter(|view| !view.is_null()) else {
            return;
        };
        let fade = tooltip::FADE_IN.as_secs_f64();
        unsafe { platform::host_show_tooltip(view, overlay, left.into(), top.into(), fade) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_tooltip(tooltip::FADE_OUT.as_secs_f64()) };
    }
}

pub(crate) extern "C" fn tooltip_away() {
    update_app_later(tooltip::dismiss);
}

pub(crate) struct LinkTargetHost;

impl link_target::Host for LinkTargetHost {
    fn show(&self, window: u64, left: f32, top: f32) {
        let Some(view) = ui_view_of(window) else {
            return;
        };
        log!("browser: link target window at {left} {top}");
        let fade = link_target::FADE_IN.as_secs_f64();
        unsafe { platform::host_show_link_target(view, left.into(), top.into(), fade) };
    }

    fn hide(&self) {
        unsafe { platform::host_hide_link_target(link_target::FADE_OUT.as_secs_f64()) };
    }

    fn outline(&self, window: &mut Window, frame: Bounds<Pixels>, radius: f32) {
        let view = crate::browser_windows::ns_view(window);
        let (left, top) = (
            f32::from(frame.left()).into(),
            f32::from(frame.top()).into(),
        );
        let (width, height) = (
            f32::from(frame.size.width).into(),
            f32::from(frame.size.height).into(),
        );
        unsafe { platform::host_outline_overlay(view, left, top, width, height, radius.into()) };
    }

    fn pressed(&self) -> bool {
        unsafe { platform::host_mouse_down() }
    }

    fn card_picture(&self, card: u64, url: &str, page: &str) -> bool {
        crate::link_cards::picture(card, url, page)
    }

    fn card_cancel(&self, card: u64) {
        crate::link_cards::cancel(card)
    }
}

pub(crate) extern "C" fn link_pointer(x: f64, y: f64) {
    update_app(|cx| {
        if let Some(window) = link_target::over(cx) {
            update_window_in(window, cx, |shell, cx| {
                shell.link_pointer(x as f32, y as f32, cx)
            });
        }
    });
}

pub(crate) unsafe extern "C" fn tab_link_target(
    _: *mut c_void,
    tab: bc::bc_id,
    url: *const c_char,
    domain_begin: usize,
    domain_end: usize,
) {
    let url = unsafe { CStr::from_ptr(url) }
        .to_string_lossy()
        .into_owned();
    log!(
        "browser: link target {}",
        if url.is_empty() {
            "none"
        } else {
            browser::agents::sign_in::logged(tab, &url)
        }
    );
    let target = (!url.is_empty()).then(|| link_target::Target {
        text: url.into(),
        domain: domain_begin..domain_end,
    });
    update_app_later(move |cx| {
        if let Some(window) = tab_window(tab, cx) {
            window
                .shell
                .update(cx, |shell, cx| shell.link_target_changed(tab, target, cx))
                .ok();
        }
    });
}

pub(crate) unsafe extern "C" fn crash_report_offered(_: *mut c_void) {
    let button = |label: &str, name, send| toast::Button {
        label: toast::Label::Text(label.to_owned().into()),
        name,
        run: Rc::new(move |_, _| bc_safe::answer_crash_report(send)),
    };
    let buttons = vec![
        button("Send Report", "send", true),
        button("Don't Send", "don't send", false),
    ];
    let text = concat!(env!("PRODUCT_NAME"), " quit unexpectedly.");
    update_app(move |cx| {
        with_overlays(move |cx| toast::show_until_answered(text, buttons, cx), cx)
    });
}
