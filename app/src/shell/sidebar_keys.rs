use gpui::{App, Context, KeyBinding, actions};

use super::{Shell, Slot};

pub(super) const CONTEXT: &str = "SidebarKeys";

const MENU_CONTEXT: &str = "MenuKeys";

pub(super) const NEW_TAB: u64 = 0;

actions!(
    sidebar_keys,
    [
        KeyUp, KeyDown, KeyShow, KeyLeave, KeyOpen, KeyOut, KeyMenu, TabIn, BackTabIn, KeyTab,
        KeyBackTab, KeySpace
    ]
);

pub(super) fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", KeyUp, Some(CONTEXT)),
        KeyBinding::new("down", KeyDown, Some(CONTEXT)),
        KeyBinding::new("enter", KeyShow, Some(CONTEXT)),
        KeyBinding::new("space", KeySpace, Some(MENU_CONTEXT)),
        KeyBinding::new("escape", KeyLeave, Some(CONTEXT)),
        KeyBinding::new("right", KeyOpen, Some(CONTEXT)),
        KeyBinding::new("left", KeyOut, Some(CONTEXT)),
        KeyBinding::new("shift-f10", KeyMenu, Some(CONTEXT)),
        KeyBinding::new("menu", KeyMenu, Some(CONTEXT)),
        KeyBinding::new("tab", KeyTab, Some(CONTEXT)),
        KeyBinding::new("shift-tab", KeyBackTab, Some(CONTEXT)),
        KeyBinding::new("tab", TabIn, Some(super::KEY_CONTEXT)),
        KeyBinding::new("shift-tab", BackTabIn, Some(super::KEY_CONTEXT)),
    ]);
}

impl Shell {
    pub(super) fn focus_sidebar(&mut self, cx: &mut Context<Self>) {
        if !self.dock(cx) && self.sidebar_hidden {
            self.toggle_sidebar(cx);
        }
        let rows = self.key_rows();
        let shown =
            Some(self.row_of(self.selected)).filter(|row| *row != NEW_TAB && rows.contains(row));
        let Some(row) = shown.or_else(|| rows.first().copied()) else {
            return;
        };
        self.take_keyboard(cx);
        self.key_row(row, cx);
    }

    pub(super) fn key_row(&mut self, row: u64, cx: &mut Context<Self>) {
        self.keyed = Some(row);
        self.leave_menu_keys("sidebar", cx);
        match row {
            NEW_TAB => self.scroll_to_slot(Slot::NewTab, "new tab"),
            row => self.scroll_to_row(row),
        }
        log!("browser: sidebar keyed {row}");
        cx.notify();
    }

    pub(super) fn key_rows(&self) -> Vec<u64> {
        let (pinned, today) = self.rows();
        let space = self.shown_space();
        let pinned = pinned
            .into_iter()
            .filter(|&row| !space.is_some_and(|space| space.shut(row)));
        [
            self.favorites.clone(),
            pinned.collect(),
            vec![NEW_TAB],
            today,
        ]
        .concat()
    }

    pub fn leave_keys(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.keyed.take().is_some() {
            log!("browser: sidebar keys left by {why}");
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{Entity, TestAppContext, VisualTestContext};

    use crate::shell::{Folders, Shell, commands::bind_keys, recorder::Recorder};

    fn window(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext, Rc<Recorder>) {
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        cx.update(bind_keys);
        let (shell, cx) = crate::shell::recorder::shell_main_while_active(browser, cx);
        shell.update(cx, |shell, cx| {
            let space = (1, "Space".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_space(1, cx);
            shell.set_tabs(
                1,
                vec![10, 11],
                vec![20, 21],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_selected(20, cx);
        });
        cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
        cx.run_until_parked();
        host.take();
        (shell, cx, host)
    }

    #[gpui::test]
    fn f6_keys_the_shown_row_and_tab_walks_out_to_the_page_and_back(cx: &mut TestAppContext) {
        let (shell, cx, host) = window(cx);
        shell.update(cx, |shell, cx| shell.focus_sidebar(cx));
        assert_eq!(shell.read_with(cx, |shell, _| shell.keyed), Some(20));
        shell.update(cx, |shell, cx| shell.key_tab(false, cx));
        assert_eq!(shell.read_with(cx, |shell, _| shell.keyed), None);
        assert!(host.take().contains(&"focus page first".to_string()));
        assert!(shell.update(cx, |shell, cx| shell.tab_focus_leaving(20, true, cx)));
        assert_eq!(shell.read_with(cx, |shell, _| shell.keyed), Some(20));
        shell.update(cx, |shell, cx| shell.key_tab(true, cx));
        assert!(host.take().contains(&"focus page last".to_string()));
    }

    #[gpui::test]
    fn close_tab_that_comes_as_a_tab_opens_closes_that_tab(cx: &mut TestAppContext) {
        let (shell, cx, host) = window(cx);
        let mut platform = cx.test_window(gpui::VisualContext::window_handle(cx));
        let keystroke = gpui::Keystroke::parse("cmd-w").unwrap();
        shell.update(cx, |shell, cx| {
            let today = vec![20, 21, 22];
            shell.set_tabs(1, vec![10, 11], today, Vec::new(), Folders::default(), cx);
            shell.set_selected(22, cx);
            platform.simulate_input(gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }));
            platform.simulate_input(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }));
        });
        cx.run_until_parked();
        let closed: Vec<_> = (host.take().into_iter())
            .filter(|call| call.starts_with("close "))
            .collect();
        assert_eq!(closed, ["close 22"]);
    }
}
