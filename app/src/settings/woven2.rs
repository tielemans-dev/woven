use std::rc::Rc;

use browser::default_browser::System as _;
use browser::shell::Command;
use browser::woven2_settings::{self, AppHost, AppSwitch, Services};
use gpui::App;
use woven_ui::settings::SettingsRoom;

use browser::bc_safe;

struct Glue;

fn front_profile(cx: &App) -> u64 {
    bc_safe::space_profile(crate::bar_host::front_space(cx))
}

impl AppHost for Glue {
    fn switch(&self, which: AppSwitch, cx: &App) -> bool {
        match which {
            AppSwitch::CleanLinks => super::clean_links_on(cx),
            AppSwitch::PinnedInNumberKeys => super::shell::user_keys(cx).favorites_numbered(),
            AppSwitch::LastTabOnNine => super::shell::user_keys(cx).last_tab_ninth(),
            AppSwitch::SignInPeek => crate::sign_in_close::sign_in_close(),
        }
    }

    fn set_switch(&self, which: AppSwitch, on: bool, cx: &mut App) {
        match which {
            AppSwitch::CleanLinks => super::set_clean_links(on, cx),
            AppSwitch::PinnedInNumberKeys => super::set_favorites_numbered(on, cx),
            AppSwitch::LastTabOnNine => super::set_last_tab_ninth(on, cx),
            AppSwitch::SignInPeek => super::set_sign_in_close(on, cx),
        }
    }

    fn quit_warning_changed(&self, cx: &mut App) {
        crate::menu_bar::show_menus(cx);
    }

    fn appearance_changed(&self, cx: &mut App) {
        super::look_followed(cx);
    }

    fn set_daily_count(&self, on: bool, cx: &mut App) {
        crate::daily_count_host::set_on(on, cx);
    }

    fn open_tab(&self, url: &'static str, cx: &mut App) {
        crate::open_in_profile(front_profile(cx), url);
    }

    fn choose_downloads(&self, cx: &mut App) {
        super::choose_download_folder(front_profile(cx), cx);
    }

    fn run(&self, command: Command, cx: &mut App) {
        if let Some(shell) = super::front_shell() {
            shell.update(cx, |shell, cx| shell.run(command, "settings", cx));
        }
    }

    fn extension_shortcuts(&self, cx: &App) -> Vec<(String, String)> {
        super::front_shell()
            .map(|s| s.read(cx).extension_shortcuts())
            .unwrap_or_default()
    }

    fn extension_status(
        &self,
        space: u64,
        id: &str,
        cx: &App,
    ) -> Option<browser::shell::ExtensionStatus> {
        super::front_shell()?.read(cx).extension_status(space, id)
    }

    fn apply_shortcuts(&self, keys: &browser::shell::UserKeys, cx: &mut App) -> bool {
        let path = std::path::PathBuf::from(super::shortcuts_path());
        if browser::agents::clients::write_private(&path, keys.to_text().as_bytes()).is_err() {
            return false;
        }
        browser::shell::change_keys(cx, |current| *current = keys.clone());
        super::refresh(cx);
        true
    }

    fn reset_shortcuts(&self, cx: &mut App) {
        super::reset_shortcuts(cx);
    }

    fn is_default_browser(&self) -> bool {
        super::System.is_default()
    }

    fn archive_keeps_edits(&self) -> bool {
        crate::bc_api::has_page_protection(crate::bc::BC_PAGE_ARCHIVE_KEEPS_EDITS)
    }

    fn make_default_browser(&self) {
        super::System.make_default();
    }

    fn kept_room(&self) -> Option<SettingsRoom> {
        let text = crate::bc_api::read_kept(0);
        SettingsRoom::from_slug(&browser::kept::read_room(&text)?)
    }

    fn keep_room(&self, room: SettingsRoom) {
        crate::bc_api::write_kept(0, &browser::kept::write_room(room.slug()));
    }

    #[cfg(target_os = "macos")]
    fn selection_actions(&self, text: bool, modifier: u8) {
        unsafe {
            crate::platform::host_selection_actions(
                text,
                modifier,
                crate::browser_windows::text_selected,
                crate::browser_windows::select_region,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    fn page_selection_available(&self) -> bool {
        crate::bc_api::tab_menu_selection().is_some()
    }
    fn lasso(&self, cx: &mut App) -> Result<(), &'static str> {
        let shell = super::front_shell().ok_or("Open a regular web page first.")?;
        shell.update(cx, |me, cx| me.lasso(cx))
    }
    fn mini_shortcut(&self, kind: u8) -> bool {
        register_mini(kind)
    }
    fn mini_popup(&self, cx: &mut App) -> Result<(), &'static str> {
        let shell = super::front_shell().ok_or("Open a regular browser window first.")?;
        browser::shell::ask::mini::open(shell, None, cx)
    }
    fn library_task(&self, space: u64, launch: browser::shell::ask::Launch, cx: &mut App) -> bool {
        let Some(shell) = super::front_shell() else {
            return false;
        };
        if space == 0 || shell.read(cx).space() != space {
            return false;
        }
        shell.update(cx, |shell, cx| shell.task_from_library(launch, cx))
    }

    fn personal_profile(&self, cx: &App) -> Option<u64> {
        super::front_shell()?.read(cx).personal_profile()
    }
    fn vault_origin(&self, cx: &App) -> Option<String> {
        super::front_shell()?.read(cx).vault_origin()
    }
    fn front_space(&self, cx: &App) -> u64 {
        super::front_shell().map_or(0, |shell| shell.read(cx).space())
    }

    fn app_opens(&self, profile: u64) -> String {
        crate::bc_api::app_opens(profile)
    }

    fn forget_app_open(&self, profile: u64, origin: &str, scheme: &str) {
        crate::bc_api::forget_app_open(profile, origin, scheme);
    }

    fn zoomed_sites(&self, profile: u64) -> String {
        crate::bc_api::zoomed_sites(profile)
    }

    fn reset_zoom(&self, profile: u64, host: &str, cx: &mut App) {
        crate::bc_api::reset_zoom(profile, host);
        crate::woven2::rezoom(cx);
    }

    fn cookie_notices_hidden(&self) -> Option<bool> {
        crate::bc_api::hide_cookie_notices()
    }

    fn set_cookie_notices_hidden(&self, on: bool) {
        crate::bc_api::set_hide_cookie_notices(on);
    }

    fn ad_filters(&self) -> Vec<woven_ui::settings::ListedSite> {
        match bc_safe::ad_block_filters_locked() {
            true => Vec::new(),
            false => woven2_settings::plain_sites(&bc_safe::ad_block_filters()),
        }
    }

    fn remove_ad_filter(&self, line: &str) {
        browser::ad_block::picked::remove(line);
    }

    fn restore_pinned_urls(&self) -> Option<bool> {
        crate::bc_api::restore_pinned_urls_on()
    }

    fn set_restore_pinned_urls(&self, on: bool) {
        crate::bc_api::set_restore_pinned_urls_on(on);
    }
}

pub fn open(room: Option<SettingsRoom>, cx: &mut App) {
    let services = Services {
        app: Rc::new(Glue),
        account: super::browser_account(),
        link_rules: Rc::new(crate::link_rules_host::CoreLinkRules),
    };
    #[cfg(target_os = "linux")]
    crate::overlays::after_command_bar(
        move |cx| woven2_settings::open_settings_window(services, room, cx),
        cx,
    );
    #[cfg(not(target_os = "linux"))]
    woven2_settings::open_settings_window(services, room, cx);
    #[cfg(target_os = "macos")]
    cx.defer(|cx| {
        for handle in cx.windows() {
            if let Some(settings) = handle.downcast::<woven_ui::settings::SettingsView>() {
                _ = settings.update(cx, |_, window, _| unsafe {
                    crate::platform::host_show_settings(crate::ns_view(window));
                });
                break;
            }
        }
    });
}

#[cfg(target_os = "macos")]
extern "C" fn mini_key() {
    fn hand_back() {
        unsafe {
            crate::platform::host_mini_return();
        }
    }
    crate::update_app_later(|cx| {
        let Some(shell) = super::front_shell() else {
            hand_back();
            return;
        };
        if browser::shell::ask::mini::open(shell, Some(hand_back), cx).is_err() {
            hand_back();
        }
    });
}

fn register_mini(kind: u8) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return crate::platform::host_mini_key(kind, mini_key);
    }
    #[cfg(not(target_os = "macos"))]
    {
        kind == 0
    }
}
pub fn restore_mini() {
    let kind = browser::shell::ask::mini::shortcut();
    if kind != 0 && !register_mini(kind) {
        browser::log!("browser: mini shortcut unavailable");
    }
}
