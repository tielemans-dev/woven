use gpui::{App, Context, Div, KeyBinding, Stateful, Window, actions, div, prelude::*};

use super::{Command, Run, Shell, Slot};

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
        if !self.browser.woven_active() && !self.dock(cx) && self.sidebar_hidden {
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

    pub(super) fn rail_shown(&self) -> bool {
        self.browser.woven_active() || !self.sidebar_hidden
    }

    pub fn keyed(&self) -> Option<u64> {
        self.keyed
    }

    pub(super) fn tab_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_handle.is_focused(window) {
            return cx.propagate();
        }
        self.run(Command::FocusSidebar, "tab", cx);
    }

    pub(super) fn key_row(&mut self, row: u64, cx: &mut Context<Self>) {
        self.keyed = Some(row);
        self.focus_keys = true;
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

    fn key_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.key_rows();
        let Some(keyed) = self.keyed else {
            return cx.propagate();
        };
        let next = match rows.iter().position(|&each| each == keyed) {
            Some(at) if down => rows.get(at + 1),
            Some(at) => at.checked_sub(1).and_then(|at| rows.get(at)),
            None => rows.first(),
        };
        if let Some(&row) = next {
            self.key_row(row, cx);
        }
    }

    pub(super) fn folder_open(&self, folder: u64) -> bool {
        self.shown_space()
            .is_some_and(|space| space.is_open(folder))
    }

    pub(super) fn key_fold(&mut self, folder: u64, open: bool, cx: &mut Context<Self>) {
        if self.folder_open(folder) == open {
            return;
        }
        log!("browser: command toggle-folder via sidebar keys");
        self.folding = Some(open);
        self.browser.set_folder_open(folder, open, cx);
        cx.notify();
    }

    fn key_open(&mut self, cx: &mut Context<Self>) {
        let Some(keyed) = self.keyed else {
            return cx.propagate();
        };
        if self.is_folder(keyed) {
            self.key_fold(keyed, true, cx);
        }
    }

    fn key_out(&mut self, cx: &mut Context<Self>) {
        let Some(keyed) = self.keyed else {
            return cx.propagate();
        };
        if self.is_folder(keyed) && self.folder_open(keyed) {
            return self.key_fold(keyed, false, cx);
        }
        let holder = self.shown_space().map_or(0, |space| space.folder_of(keyed));
        if holder != 0 {
            self.key_row(holder, cx);
        }
    }

    fn key_run(&mut self, run: &Run, cx: &mut Context<Self>) {
        if run.0 == Command::FocusSidebar && self.keyed.is_some() {
            self.leave_keys("focus-sidebar", cx);
            return self.browser.focus_page(cx);
        }
        let Some(row) = self.keyed.filter(|_| run.0 == Command::CloseTab) else {
            return cx.propagate();
        };
        if row == NEW_TAB || self.is_folder(row) {
            return;
        }
        let rows = self.key_rows();
        let goes = self.today().contains(&row);
        log!("browser: command close-tab via sidebar keys");
        self.close_tab(row, true, cx);
        if goes {
            let left: Vec<u64> = rows.iter().copied().filter(|&each| each != row).collect();
            self.key_took_place(row, &rows, &left, cx);
        }
    }

    fn key_took_place(&mut self, row: u64, before: &[u64], now: &[u64], cx: &mut Context<Self>) {
        match crate::list_keys::took_place(&row, before, now) {
            Some(next) => self.key_row(next, cx),
            None => self.leave_keys("close", cx),
        }
    }

    pub(super) fn key_show(&mut self, row: u64, cx: &mut Context<Self>) {
        if self.is_folder(row) {
            return self.key_fold(row, !self.folder_open(row), cx);
        }
        self.keyed = None;
        if row == NEW_TAB {
            cx.notify();
            return self.run(Command::NewTab, "sidebar keys", cx);
        }
        log!("browser: command select via sidebar keys");
        self.select(row, cx);
        self.browser.focus_page(cx);
        cx.notify();
    }

    fn key_leave(&mut self, cx: &mut Context<Self>) {
        if self.keyed.is_none() {
            return cx.propagate();
        }
        self.leave_keys("escape", cx);
        self.browser.focus_page(cx);
    }

    pub fn leave_keys(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.keyed.take().is_some() {
            log!("browser: sidebar keys left by {why}");
            cx.notify();
        }
    }

    pub(super) fn step_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.rail_shown() || self.library.is_some() || self.page_fullscreen {
            self.leave_keys("sidebar", cx);
        }
        if let Some(keyed) = self.keyed {
            let rows = self.key_rows();
            if !rows.contains(&keyed) {
                let before = std::mem::take(&mut self.keyed_rows);
                self.key_took_place(keyed, &before, &rows, cx);
            }
            self.keyed_rows = rows;
        } else {
            self.keyed_rows.clear();
        }
        let keyed = self.keyed.is_some();
        if std::mem::take(&mut self.focus_keys) && keyed {
            window.focus(&self.sidebar_keys, cx);
        } else if keyed && !self.sidebar_keys.is_focused(window) {
            self.leave_keys("focus", cx);
        }
        if self.keyed.is_none() && self.sidebar_keys.is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
    }

    pub(super) fn rail_keys(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("sidebar")
            .absolute()
            .size_0()
            .overflow_hidden()
            .key_context(CONTEXT)
            .track_focus(&self.sidebar_keys)
            .on_action(cx.listener(|shell, _: &KeyUp, _, cx| shell.key_step(false, cx)))
            .on_action(cx.listener(|shell, _: &KeyDown, _, cx| shell.key_step(true, cx)))
            .on_action(cx.listener(|shell, _: &KeyShow, _, cx| match shell.keyed {
                Some(row) => shell.key_show(row, cx),
                None => cx.propagate(),
            }))
            .on_action(cx.listener(|shell, _: &KeyLeave, _, cx| shell.key_leave(cx)))
            .on_action(cx.listener(|shell, _: &KeyOpen, _, cx| shell.key_open(cx)))
            .on_action(cx.listener(|shell, _: &KeyOut, _, cx| shell.key_out(cx)))
            .on_action(cx.listener(|shell, _: &KeyTab, _, cx| shell.key_tab(false, cx)))
            .on_action(cx.listener(|shell, _: &KeyBackTab, _, cx| shell.key_tab(true, cx)))
            .on_action(cx.listener(|shell, run: &Run, _, cx| shell.key_run(run, cx)))
            .when(self.a11y, |sidebar| self.rail_nodes(sidebar, cx))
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
