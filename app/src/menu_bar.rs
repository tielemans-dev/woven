pub(crate) use browser::menu_bar_items::{
    BringAllToFront, CheckForUpdates, Hide, HideOthers, Minimize, ShowAll, Zoom, menus,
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
        )
    }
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
    cx.set_menus(MENUS.with_borrow(Menus::build));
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
    browser::user_settings::change(|it| it.appearance = code);
}
