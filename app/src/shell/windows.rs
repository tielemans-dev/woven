use gpui::{Context, SharedString};

use super::{Shell, commands::NamedRow, undo::Edit, undo::What};

impl Shell {
    pub fn other_windows(&self) -> Vec<(u64, SharedString)> {
        let here = self.browser.window();
        (self.browser.windows().into_iter())
            .filter(|window| window.id != here)
            .map(|window| {
                let name = (self.spaces.iter())
                    .find(|space| space.id == window.space)
                    .map(|space| space.name.clone())
                    .unwrap_or_default();
                (window.id, name)
            })
            .collect()
    }

    pub(super) fn offers_move_to_window(&self, window: Option<u64>) -> bool {
        if self.selected == 0 || self.private || self.blank {
            return false;
        }
        let others = self.other_windows();
        match window {
            Some(window) => others.iter().any(|(id, _)| *id == window),
            None => !others.is_empty(),
        }
    }

    pub(super) fn move_tab_to_window(&mut self, tab: u64, window: u64, cx: &mut Context<Self>) {
        let there = self.other_windows().iter().any(|(id, _)| *id == window);
        if tab == 0 || self.private || !there || !self.has_tab(tab) {
            return;
        }
        log!("browser: move tab {tab} to window {window}");
        self.browser.move_tab_to_window(tab, window, cx);
    }

    pub fn came_by_window_move(&mut self, tab: u64, from: u64, cx: &mut Context<Self>) {
        let edit = Edit::Return {
            tab,
            window: from,
            close: false,
        };
        self.keep(What::MOVE_TO_WINDOW, Some(edit), cx);
    }

    pub(super) fn offers_merge_windows(&self) -> bool {
        !self.private
            && !self.blank
            && (self.other_windows().into_iter()).any(|(window, _)| self.shown_in(window) != 0)
    }

    fn shown_in(&self, window: u64) -> u64 {
        (self.browser.windows().into_iter())
            .find(|each| each.id == window)
            .map_or(0, |each| each.selected)
    }

    pub(super) fn merge_all_windows(&mut self, cx: &mut Context<Self>) {
        if !self.offers_merge_windows() {
            return;
        }
        let tabs: Vec<u64> = (self.other_windows().into_iter())
            .map(|(window, _)| self.shown_in(window))
            .filter(|&tab| tab != 0)
            .collect();
        log!("browser: merge {} windows", tabs.len());
        let selected = self.selected;
        let merged = self.merge_tabs_here(tabs, cx);
        if selected != 0 {
            self.select(selected, cx);
        }
        self.keep(What::MERGE_WINDOWS, merged.map(Edit::Unmerge), cx);
    }

    pub(super) fn merge_tabs_here(
        &mut self,
        tabs: Vec<u64>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<u64>> {
        let here = self.browser.window();
        let mut merged = Vec::new();
        for tab in tabs {
            let from = self.browser.tab_window(tab);
            if from == 0 || from == here {
                continue;
            }
            self.browser.show_in_window(here, tab, cx);
            self.browser.close_window_by_id(from, cx);
            merged.push(tab);
        }
        (!merged.is_empty()).then_some(merged)
    }

    pub(super) fn window_rows(&self) -> Vec<NamedRow> {
        let others = self.other_windows();
        let mut rows = Vec::new();
        for (id, name) in others {
            let mut row = |text: String, command| {
                rows.push((text.into(), vec![name.clone(), "window".into()], command));
            };
            row(
                format!("Go to {name} Window"),
                super::Command::ShowWindow(id),
            );
            if self.offers_move_to_window(Some(id)) {
                row(
                    format!("Move Tab to {name} Window"),
                    super::Command::MoveTabToWindow(id),
                );
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use crate::shell::{
        Command, Folders, OpenWindow, commands::SHORTCUTS, drag::detents::shell_with,
    };

    fn two_windows(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<crate::shell::Shell>,
        std::rc::Rc<crate::shell::recorder::Recorder>,
    ) {
        let (shell, host) = shell_with(cx, &[], &[10, 11, 12], Folders::default());
        shell.update(cx, |shell, cx| shell.set_selected(12, cx));
        *host.open_windows.borrow_mut() = vec![
            OpenWindow {
                id: 2,
                space: 1,
                selected: 10,
            },
            OpenWindow {
                id: 3,
                space: 1,
                selected: 11,
            },
        ];
        host.tab_windows.borrow_mut().extend([(10, 2), (11, 3)]);
        host.take();
        (shell, host)
    }

    #[gpui::test]
    fn move_tab_to_window_lists_the_other_windows_by_their_space(cx: &mut TestAppContext) {
        let (shell, _host) = two_windows(cx);
        let rows = shell.read_with(cx, |shell, _| shell.window_rows());
        let names: Vec<String> = rows.iter().map(|(name, ..)| name.to_string()).collect();
        assert!(
            names.contains(&"Move Tab to Work Window".to_string()),
            "{names:?}"
        );
        assert!(
            rows.iter()
                .any(|(_, _, command)| *command == Command::MoveTabToWindow(3))
        );
        assert!(
            rows.iter()
                .any(|(_, _, command)| *command == Command::ShowWindow(2))
        );
    }

    #[gpui::test]
    fn move_tab_to_window_asks_the_host_and_undoes_in_the_window_that_took_it(
        cx: &mut TestAppContext,
    ) {
        let (shell, host) = two_windows(cx);
        shell.update(cx, |shell, cx| {
            shell.run(Command::MoveTabToWindow(2), "test", cx)
        });
        assert_eq!(host.take(), ["move 12 to window 2"]);

        let (there, there_host) = shell_with(cx, &[], &[10, 12], Folders::default());
        there.update(cx, |shell, cx| shell.came_by_window_move(12, 1, cx));
        there_host.take();
        assert!(there.update(cx, |shell, cx| shell.undo(cx)));
        assert_eq!(there_host.take(), ["show 12 in window 1"]);
        assert!(there.update(cx, |shell, cx| shell.redo(cx)));
        assert_eq!(there_host.take(), ["show 12 in window 0"]);
    }

    #[gpui::test]
    fn move_tab_to_window_ignores_a_window_that_is_gone_or_this_one(cx: &mut TestAppContext) {
        let (shell, host) = two_windows(cx);
        shell.update(cx, |shell, cx| {
            shell.run(Command::MoveTabToWindow(9), "test", cx);
            shell.run(Command::MoveTabToWindow(0), "test", cx);
        });
        assert!(host.take().is_empty());
        assert!(!shell.read_with(cx, |shell, _| shell.offers(Command::MoveTabToWindow(9))));
        assert!(shell.read_with(cx, |shell, _| shell.offers(Command::MoveTabToWindow(2))));
    }

    #[gpui::test]
    fn merge_all_windows_undoes_and_redoes_with_command_z(cx: &mut TestAppContext) {
        let (shell, host) = two_windows(cx);
        assert!(shell.read_with(cx, |shell, _| shell.offers(Command::MergeAllWindows)));
        shell.update(cx, |shell, cx| {
            shell.run(Command::MergeAllWindows, "test", cx)
        });
        let merged = host.take();
        for expected in [
            "show 10 in window 0",
            "close window 2",
            "show 11 in window 0",
            "close window 3",
        ] {
            assert!(
                merged.contains(&expected.to_string()),
                "{expected}: {merged:?}"
            );
        }

        assert!(shell.update(cx, |shell, cx| shell.undo(cx)));
        let undone = host.take();
        assert_eq!(
            undone,
            [
                "new window for 10 where the system puts it, held at 0 0",
                "new window for 11 where the system puts it, held at 0 0",
            ]
        );

        host.tab_windows.borrow_mut().extend([(10, 4), (11, 5)]);
        assert!(shell.update(cx, |shell, cx| shell.redo(cx)));
        let redone = host.take();
        for expected in [
            "show 10 in window 0",
            "close window 4",
            "show 11 in window 0",
            "close window 5",
        ] {
            assert!(
                redone.contains(&expected.to_string()),
                "{expected}: {redone:?}"
            );
        }
        assert!(
            shell.update(cx, |shell, cx| shell.undo(cx)),
            "and it undoes again"
        );
    }

    #[gpui::test]
    fn merge_all_windows_is_not_offered_with_one_window(cx: &mut TestAppContext) {
        let (shell, host) = two_windows(cx);
        host.open_windows.borrow_mut().clear();
        assert!(!shell.read_with(cx, |shell, _| shell.offers(Command::MergeAllWindows)));
        shell.update(cx, |shell, cx| {
            shell.run(Command::MergeAllWindows, "test", cx)
        });
        assert!(host.take().is_empty());
    }

    #[gpui::test]
    fn a_private_window_moves_nothing_between_windows(cx: &mut TestAppContext) {
        let (shell, host) = two_windows(cx);
        shell.update(cx, |shell, _| shell.private = true);
        shell.update(cx, |shell, cx| {
            shell.run(Command::MoveTabToWindow(2), "test", cx);
            shell.run(Command::MergeAllWindows, "test", cx);
        });
        assert!(host.take().is_empty());
    }

    #[test]
    fn focus_pane_4_is_gone_from_the_commands_and_the_shortcuts() {
        assert!(
            SHORTCUTS
                .iter()
                .all(|&(_, command, _)| command != Command::FocusPane(3))
        );
        assert!(Command::FocusPane(3).names().is_empty());
        assert_eq!(Command::named("Go to Pane 4"), None);
        assert_eq!(Command::named("Go to Pane 3"), Some(Command::FocusPane(2)));
        for pane in 0..3 {
            assert!(!Command::FocusPane(pane).names().is_empty());
        }
    }
}
