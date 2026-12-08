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

    fn appearance_changed(&self, cx: &mut App) {
        super::look_followed(cx);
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

    fn stage(&self, cx: &mut App) {
        crate::woven2::stage(crate::front().0, cx);
    }

    fn reset_shortcuts(&self, cx: &mut App) {
        super::reset_shortcuts(cx);
    }

    fn is_default_browser(&self) -> bool {
        super::System.is_default()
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
        Some(browser::user_settings::get(|it| it.cookie_notices_hidden))
    }

    fn set_cookie_notices_hidden(&self, on: bool) {
        browser::user_settings::change(|it| it.cookie_notices_hidden = on);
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
}

pub fn open(room: Option<SettingsRoom>, cx: &mut App) {
    let services = Services {
        app: Rc::new(Glue),
        account: super::browser_account(),
        link_rules: Rc::new(crate::link_rules_host::CoreLinkRules),
    };
    woven2_settings::open_settings_window(services, room, cx);
}
