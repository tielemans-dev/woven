use gpui::{Context, SharedString};

use super::{
    Command, Shell,
    commands::{private_runs, space_tabs},
};

pub struct SpaceLayout<'a> {
    pub shown: u64,
    pub pinned: &'a [u64],
    pub folders: &'a super::Folders,
    pub splits: &'a [super::Split],
}

impl Shell {
    pub fn space_layout(&self, id: u64) -> Option<SpaceLayout<'_>> {
        let space = self
            .spaces
            .iter()
            .find(|space| space.id == id && space.agent.is_empty())?;
        Some(SpaceLayout {
            shown: space.shown,
            pinned: &space.pinned,
            folders: &space.folders,
            splits: &space.splits,
        })
    }

    pub fn script_spaces(&self) -> Vec<u64> {
        (self.spaces.iter())
            .filter(|space| space.agent.is_empty())
            .map(|space| space.id)
            .collect()
    }

    pub fn script_space_name(&self, space: u64) -> Option<SharedString> {
        (self.spaces.iter())
            .find(|each| each.id == space && each.agent.is_empty())
            .map(|space| space.name.clone())
    }

    pub fn script_space(&self) -> u64 {
        let shown = self.space;
        match self.script_space_name(shown) {
            Some(_) => shown,
            None => 0,
        }
    }

    pub fn script_tabs(&self, space: u64) -> Vec<u64> {
        let space = if space == 0 { self.space } else { space };
        (self.spaces.iter())
            .find(|each| each.id == space && each.agent.is_empty())
            .map_or_else(Vec::new, |space| space_tabs(space).collect())
    }

    pub fn script_pinned(&self, space: u64) -> Vec<u64> {
        let space = if space == 0 { self.space } else { space };
        (self.spaces.iter())
            .find(|each| each.id == space && each.agent.is_empty())
            .map_or_else(Vec::new, |space| {
                (space.pinned.iter())
                    .filter(|&&row| !space.is_folder(row))
                    .copied()
                    .collect()
            })
    }

    pub fn script_favorites(&self, space: u64) -> Vec<u64> {
        let space = if space == 0 { self.space } else { space };
        (self.spaces.iter())
            .find(|each| each.id == space && each.agent.is_empty())
            .map_or_else(Vec::new, |space| self.favorites_of(space))
    }

    pub fn script_show_space(&mut self, space: u64, cx: &mut Context<Self>) -> bool {
        if self.script_space_name(space).is_none() {
            return false;
        }
        self.show_space(space, cx);
        true
    }

    pub fn script_sidebar_hidden(&self) -> bool {
        self.sidebar_hidden
    }

    pub fn script_space_profile(&self, space: u64) -> SharedString {
        let profile = (self.spaces.iter())
            .find(|each| each.id == space)
            .map(|each| each.profile);
        (self.profiles.iter())
            .find(|(id, _)| Some(*id) == profile)
            .map(|(_, name)| name.clone())
            .unwrap_or_default()
    }

    pub fn activate_sidebar_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        let saved = self.favorites().contains(&tab) || self.pinned().contains(&tab);
        if !saved && !self.today().contains(&tab) {
            return;
        }
        self.set_new_tab(false, cx);
        let away = saved && self.page(tab).away_from_pinned_url;
        self.desktop.focus_after =
            (self.selected != tab && self.desktop.active && !away).then_some(tab);
        self.select(tab, cx);
        if away {
            self.back_to_pinned_url(vec![tab], cx);
        }
    }

    pub fn close_sidebar_tab(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.favorites().contains(&tab)
            || self.pinned().contains(&tab)
            || self.today().contains(&tab)
        {
            self.close_tab(tab, false, cx);
        }
    }

    pub fn toggle_sidebar_favorite(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.favorites().contains(&tab) {
            let before = self.put_back(tab);
            self.browser.move_tab(tab, false, 0, usize::MAX, cx);
            self.keep(super::What::REMOVE_FAVORITE, before, cx);
        } else if self.pinned().contains(&tab) || self.today().contains(&tab) {
            self.run_on(tab, Command::FavoriteTab, cx);
        }
    }

    pub fn script_select(&mut self, tab: u64, cx: &mut Context<Self>) -> bool {
        let lead = self.favorite_split(tab).map_or(tab, |split| split.tabs[0]);
        let holds = |space: &super::Space| {
            space.agent.is_empty()
                && (space_tabs(space).any(|each| each == tab)
                    || self.favorites_of(space).contains(&lead))
        };
        let owner = (self.spaces.iter())
            .find(|space| space.id == self.space && holds(space))
            .or_else(|| self.spaces.iter().find(|space| holds(space)))
            .map(|space| space.id);
        let Some(owner) = owner else {
            return false;
        };
        self.show_space(owner, cx);
        self.select(tab, cx);
        true
    }

    pub fn close_split_of(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.panes(tab).len() > 1 {
            self.close_tab(tab, true, cx);
        }
    }

    pub fn run_on(&mut self, tab: u64, command: Command, cx: &mut Context<Self>) {
        if tab == 0 || tab == self.selected {
            return self.run(command, "ui2", cx);
        }
        let blocked = self.one_space() && !private_runs(command);
        if blocked || self.little.is_some() || self.is_sign_in() {
            return;
        }
        log!("browser: command {} on {tab} via ui2", command.name());
        let (space, selected) = (self.space, self.selected);
        match command {
            Command::AdjacentTab if self.today().contains(&tab) => {
                self.run(Command::AdjacentTab, "ui2", cx);
                self.desktop.after = Some(tab);
                return;
            }
            Command::RenameTab => return self.rename_tab(tab, cx),
            Command::CopyUrl => return self.copy_url(tab, false, cx),
            Command::DuplicateTab => _ = self.browser.duplicate(tab, cx),
            Command::FavoriteTab => self.favorite_tab(tab, usize::MAX, cx),
            Command::MoveToSpace(to) => self.move_to_space(tab, to, false, cx),
            Command::MoveTabToWindow(window) => {
                self.move_tab_to_window(tab, window, cx);
                return;
            }
            Command::PinToSpace(to) => self.move_to_space(tab, to, true, cx),
            Command::TogglePin => {
                let pinned = self.pinned().contains(&tab);
                self.pin_tab(tab, !pinned, cx);
            }
            _ => return,
        }
        let moved = matches!(command, Command::MoveToSpace(_) | Command::PinToSpace(_));
        self.keep_view(moved.then_some(space), selected, cx);
    }

    fn keep_view(&mut self, space: Option<u64>, selected: u64, cx: &mut Context<Self>) {
        if selected == 0 {
            return;
        }
        if let Some(space) = space.filter(|&space| space != 0) {
            self.browser.show_space(space, cx);
        }
        self.browser.select(selected, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use crate::shell::{Folders, Shell, recorder::Recorder};

    fn shell(cx: &mut TestAppContext) -> (gpui::Entity<Shell>, std::rc::Rc<Recorder>) {
        let host = std::rc::Rc::new(Recorder::default());
        let shell = cx.new(|cx| Shell::new(host.clone(), cx));
        shell.update(cx, |shell, cx| {
            let space = |id: u64, name: &str, agent: &str| {
                let (name, agent) = (name.to_string().into(), agent.to_string().into());
                (id, name, None, 0, "".into(), agent, "".into())
            };
            shell.set_spaces(
                vec![
                    space(1, "Work", ""),
                    space(2, "Home", ""),
                    space(3, "Claude Code", "claude-code"),
                ],
                cx,
            );
            shell.set_space(1, cx);
            shell.set_tabs(
                1,
                vec![10],
                vec![11, 12],
                Vec::new(),
                Folders::default(),
                cx,
            );
            shell.set_tabs(2, Vec::new(), vec![20], Vec::new(), Folders::default(), cx);
            shell.set_tabs(3, Vec::new(), vec![30], Vec::new(), Folders::default(), cx);
        });
        (shell, host)
    }

    #[gpui::test]
    fn a_script_reads_the_users_spaces_and_tabs_and_no_agents(cx: &mut TestAppContext) {
        let (shell, _) = shell(cx);
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.script_spaces(), vec![1, 2]);
            assert_eq!(shell.script_space(), 1);
            assert_eq!(shell.script_tabs(0), vec![10, 11, 12]);
            assert_eq!(shell.script_tabs(2), vec![20]);
            assert_eq!(shell.script_pinned(0), vec![10]);
            assert!(shell.script_pinned(2).is_empty());
            assert!(
                shell.script_pinned(3).is_empty(),
                "an agent's pins were listed"
            );
            assert!(
                shell.script_tabs(3).is_empty(),
                "an agent's tabs were listed"
            );
            assert_eq!(shell.script_space_name(2).as_deref(), Some("Home"));
            assert!(shell.script_space_name(3).is_none());
        });
    }

    #[gpui::test]
    fn a_script_shows_a_users_space_or_tab_and_never_an_agents(cx: &mut TestAppContext) {
        let (shell, host) = shell(cx);
        host.take();
        assert!(shell.update(cx, |shell, cx| shell.script_show_space(2, cx)));
        assert_eq!(*host.shown.borrow(), vec![2]);
        assert!(!shell.update(cx, |shell, cx| shell.script_show_space(3, cx)));
        assert!(!shell.update(cx, |shell, cx| shell.script_select(30, cx)));
        assert_eq!(*host.shown.borrow(), vec![2], "an agent's Space was shown");
        assert!(!host.take().contains(&"select 30".to_string()));

        shell.update(cx, |shell, cx| shell.set_space(1, cx));
        host.shown.borrow_mut().clear();
        assert!(shell.update(cx, |shell, cx| shell.script_select(20, cx)));
        assert_eq!(
            *host.shown.borrow(),
            vec![2],
            "the tab's Space didn't show first"
        );
        assert!(host.take().contains(&"select 20".to_string()));
    }

    #[gpui::test]
    fn background_tab_commands_keep_their_target_and_the_current_selection(
        cx: &mut TestAppContext,
    ) {
        use crate::shell::{Command, Page};
        let (shell, host) = shell(cx);
        host.woven.set(true);
        shell.update(cx, |shell, cx| {
            shell.set_selected(11, cx);
            shell.set_page(
                12,
                Page {
                    url: "https://background.example/".into(),
                    ..Page::default()
                },
                cx,
            );
            shell.set_title(12, "Research".into(), cx);
            shell.run_on(12, Command::CopyUrl, cx);
            shell.run_on(12, Command::RenameTab, cx);
        });
        assert_eq!(host.copied.take(), ["https://background.example/"]);
        assert_eq!(host.told_fields.take(), [("Research".to_owned(), None)]);
        let rename = host.told_action.take().unwrap();
        cx.update(|cx| rename(vec!["  Notes  ".into()], cx));
        assert_eq!(
            host.names.borrow().get(&12).map(|name| name.as_str()),
            Some("Notes")
        );
        assert_eq!(shell.read_with(cx, |shell, _| shell.selected()), 11);
    }

    #[gpui::test]
    fn a_background_tab_is_changed_where_it_stands_without_being_selected(cx: &mut TestAppContext) {
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| shell.set_selected(11, cx));
        host.take();
        host.take_edits();
        shell.update(cx, |shell, cx| {
            shell.run_on(12, crate::shell::Command::DuplicateTab, cx);
            shell.run_on(10, crate::shell::Command::TogglePin, cx);
            shell.run_on(12, crate::shell::Command::FavoriteTab, cx);
            shell.run_on(12, crate::shell::Command::MoveToSpace(2), cx);
        });
        let calls = host.take();
        assert!(calls.contains(&"duplicate 12".to_string()), "{calls:?}");
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.starts_with("select"))
                .count(),
            4,
            "each change put the user back on their tab: {calls:?}"
        );
        assert!(
            !calls.contains(&"select 12".to_string()) && !calls.contains(&"select 10".to_string()),
            "the page switched to the changed tab: {calls:?}"
        );
        assert_eq!(
            host.take_edits(),
            [
                "pinned 10 false",
                "favorite 12 18446744073709551615",
                "space 12 2"
            ]
        );
        assert_eq!(
            *host.shown.borrow(),
            vec![1],
            "moving a background tab left the user's Space"
        );
        assert_eq!(shell.read_with(cx, |shell, _| shell.selected()), 11);
    }

    #[gpui::test]
    fn only_a_direct_pick_restores_a_wandered_pin_or_favorite(cx: &mut TestAppContext) {
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| {
            shell.set_favorites(vec![(40, 1)], cx);
            for tab in [10, 11, 40] {
                shell.set_page(
                    tab,
                    crate::shell::Page {
                        url: "https://example.test/away".into(),
                        away_from_pinned_url: true,
                        ..Default::default()
                    },
                    cx,
                );
            }
            shell.set_selected(10, cx);
            host.take();
            shell.set_new_tab(true, cx);
            shell.activate_sidebar_tab(10, cx);
            assert!(!shell.new_tab_visible());
            assert!(host.take().contains(&"back to pinned url 10".into()));
            shell.activate_sidebar_tab(40, cx);
            let calls = host.take();
            assert!(calls.contains(&"select 40".into()));
            assert!(calls.contains(&"back to pinned url 40".into()));
            shell.activate_sidebar_tab(11, cx);
            shell.script_select(10, cx);
            shell.set_page(10, Default::default(), cx);
            shell.activate_sidebar_tab(10, cx);
            shell.activate_sidebar_tab(20, cx);
            let calls = host.take();
            assert!(!calls.iter().any(|c| c.starts_with("back to pinned url")));
            assert!(!calls.contains(&"select 20".into()));
        });
    }

    #[gpui::test]
    fn a_favorite_is_selected_in_the_space_that_shows_it(cx: &mut TestAppContext) {
        let (shell, host) = shell(cx);
        shell.update(cx, |shell, cx| {
            shell.set_favorites(vec![(40, 2)], cx);
            shell.set_space(1, cx);
        });
        host.take();
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.script_favorites(2)),
            [40]
        );
        assert!(shell.update(cx, |shell, cx| shell.script_select(40, cx)));
        assert!(host.take().contains(&"select 40".to_string()));
    }
}
