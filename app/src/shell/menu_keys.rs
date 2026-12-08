use gpui::Context;

use super::Shell;

impl Shell {
    pub(super) fn menu_reaches(&self) -> bool {
        self.menu_control
            && self.library.is_none()
            && !self.page_fullscreen
            && self.little().is_none()
    }

    pub(super) fn focus_menu(&mut self, from_page: bool, cx: &mut Context<Self>) {
        if self.keyed_menu.is_some() {
            return self.give_back_menu_keys("focus-menu", cx);
        }
        if !self.menu_reaches() {
            return;
        }
        if !self.dock(cx) && self.sidebar_hidden {
            self.toggle_sidebar(cx);
        }
        self.leave_keys("menu", cx);
        self.take_keyboard(cx);
        self.keyed_menu = Some(from_page);
        log!("browser: menu keyed");
        cx.notify();
    }

    pub(super) fn alt_tapped(&mut self, cx: &mut Context<Self>) {
        let from_page = self
            .browser
            .page_has_keyboard(cx)
            .unwrap_or(self.page_keyboard.is_some());
        log!("browser: alt tapped");
        self.focus_menu(from_page, cx);
    }

    pub(super) fn give_back_menu_keys(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.leave_menu_keys(why, cx) == Some(true) {
            self.browser.focus_page(cx);
        }
    }

    pub(super) fn leave_menu_keys(&mut self, why: &str, cx: &mut Context<Self>) -> Option<bool> {
        let from_page = self.keyed_menu.take();
        if from_page.is_some() {
            log!("browser: menu keys left by {why}");
            cx.notify();
        }
        from_page
    }
}
