pub(crate) use browser::menu_bar_items::{
    BringAllToFront, BrowserEvents, CheckForUpdates, EditProfiles, Hide, HideOthers,
    HorizontalTabs, Minimize, RecentVisits, SearchTheWeb, ShowAll, ShowFullAddress, ShowHome,
    SwitchProfile, UpdateHistory, VerticalTabs, WarnBeforeQuitting, Zoom, menus,
};

use super::*;

#[derive(Default)]
pub(crate) struct Menus {
    pub(crate) bar: shell::MenuBar,
    pub(crate) undo: Option<String>,
    pub(crate) redo: Option<String>,
    pub(crate) update_ready: bool,
}

impl Menus {
    pub(crate) fn build(&self) -> Vec<Menu> {
        menus(
            &self.bar,
            self.undo.as_deref(),
            self.redo.as_deref(),
            self.update_ready,
            updates_available(),
            bc_safe::warn_before_quitting(),
        )
    }
}

pub(crate) fn bind_preferences(cx: &mut App) {
    use browser::woven2_settings::{self, Ui2Prefs};
    use woven_ui::settings::TabLayout;
    fn change(cx: &mut App, edit: impl FnOnce(&mut Ui2Prefs)) {
        if !MENUS.with_borrow(|m| m.bar.layout_enabled) || unsafe { platform::host_key_repeated() }
        {
            return;
        }
        let mut prefs = woven2_settings::ui2_prefs(cx);
        edit(&mut prefs);
        woven2_settings::save_ui2_prefs(prefs, cx);
        cx.defer(woven2_settings::refresh_settings_window);
    }
    cx.on_action(|_: &ShowHome, cx| {
        if !unsafe { platform::host_key_repeated() } {
            update_window_in(front().0, cx, |shell, cx| {
                shell.run(Command::NewTab, "ui", cx)
            });
        }
    });
    cx.on_action(|_: &RecentVisits, cx| {
        let window = front().0;
        with_overlays(move |cx| woven2::recent_visits(window, cx), cx);
    });
    let diagnostics = |section, cx: &mut App| {
        if unsafe { platform::host_key_repeated() } {
            return;
        }
        settings::show_room(woven_ui::settings::SettingsRoom::Diagnostics, cx);
        cx.defer(move |cx| browser::woven2_settings::select_diagnostics(section, cx));
    };
    cx.on_action(move |_: &BrowserEvents, cx| {
        diagnostics(browser::woven2_settings::DiagnosticsSection::Browser, cx)
    });
    cx.on_action(move |_: &UpdateHistory, cx| {
        diagnostics(browser::woven2_settings::DiagnosticsSection::Updater, cx)
    });
    cx.on_action(|_: &EditProfiles, cx| {
        if MENUS.with_borrow(|m| m.bar.profiles.is_some()) {
            settings::show_room(woven_ui::settings::SettingsRoom::SpacesProfiles, cx);
        }
    });
    cx.on_action(|choice: &SwitchProfile, cx| {
        if !unsafe { platform::host_key_repeated() } {
            update_window_in(front().0, cx, |shell, cx| match choice.0 {
                Some(profile) => shell.switch_profile(profile, cx),
                None => shell.add_profile(cx),
            });
        }
    });
    cx.on_action(|_: &SearchTheWeb, cx| {
        if !unsafe { platform::host_key_repeated() } {
            update_window_in(front().0, cx, |shell, cx| shell.search_web(cx));
        }
    });
    cx.on_action(|_: &HorizontalTabs, cx| change(cx, |p| p.tab_layout = TabLayout::Horizontal));
    cx.on_action(|_: &VerticalTabs, cx| change(cx, |p| p.tab_layout = TabLayout::Vertical));
    cx.on_action(|_: &ShowFullAddress, cx| change(cx, |p| p.show_full_url = !p.show_full_url));
    cx.on_action(|_: &WarnBeforeQuitting, cx| {
        if unsafe { platform::host_key_repeated() } {
            return;
        }
        bc_safe::set_warn_before_quitting(!bc_safe::warn_before_quitting());
        show_menus(cx);
        cx.defer(woven2_settings::refresh_settings_window);
    });
}

pub(crate) fn without_window(cx: &mut App) {
    MENUS.with_borrow_mut(|menus| {
        menus.bar = shell::MenuBar::default();
        menus.undo = None;
        menus.redo = None;
    });
    show_menus(cx);
}

pub(crate) fn install_menus(cx: &App, menus: Vec<Menu>) {
    cx.set_menus(menus);
    #[cfg(target_os = "macos")]
    unsafe {
        platform::host_attach_system_menus(find_selection, edit_field)
    };
}

pub(crate) fn show_menus(cx: &mut App) {
    if MENUS_HELD.get() {
        return;
    }
    if unsafe { platform::host_after_menus(menus_closed) } {
        log!("browser: menu bar waits for the menu open");
        MENUS_HELD.set(true);
        return;
    }
    install_menus(cx, MENUS.with_borrow(Menus::build));
}

pub(crate) extern "C" fn menus_closed() {
    log!("browser: menu bar put up once the menus closed");
    MENUS_HELD.set(false);
    update_app(show_menus);
}

pub(crate) fn appearance_code(appearance: Appearance) -> i32 {
    match appearance {
        Appearance::Automatic => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    }
}

pub(crate) fn give_host_appearance(appearance: Appearance) {
    let code = appearance_code(appearance);
    unsafe { platform::host_set_app_appearance(code) };
    bc_safe::set_appearance(code);
}
