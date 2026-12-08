use gpui::{App, Context, SharedString};

use super::{
    Command, Extension, Shell, Space,
    command_names::{HIDE_SIDEBAR, PIN_TAB, SHOW_SIDEBAR, UNPIN_TAB},
    menus::space_menu_label,
    trace,
};
use crate::theme::Appearance;

#[derive(Clone, Default, PartialEq)]
pub struct MenuBar {
    pub spaces: Vec<SharedString>,
    pub extensions: Vec<Extension>,
    pub sidebar_hidden: bool,
    pub pinned: Option<bool>,
    pub pinned_shut: bool,
    pub pinned_offered: bool,
    pub reopen_offered: bool,
    pub sort_offered: bool,
    pub broom_offered: bool,
    pub developer_mode: Option<bool>,
    pub tracing: bool,
    pub little_off: bool,
    pub on_top: Option<bool>,
    pub boosts: bool,
    pub profiles: Option<(Vec<ProfileChoice>, bool)>,
    pub appearance: Appearance,
    pub sidebar_backups: Vec<SidebarBackup>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SidebarBackup {
    pub time: u64,
    pub label: SharedString,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ProfileChoice {
    pub profile: u64,
    pub name: SharedString,
    pub enabled: bool,
    pub checked: bool,
}

impl MenuBar {
    pub fn sidebar_title(&self) -> &'static str {
        if self.sidebar_hidden {
            SHOW_SIDEBAR
        } else {
            HIDE_SIDEBAR
        }
    }

    pub fn pin_title(&self) -> &'static str {
        match self.pinned {
            Some(true) => UNPIN_TAB,
            Some(false) => PIN_TAB,
            None => Command::TogglePin.title(),
        }
    }

    pub fn pinned_item(&self) -> (&'static str, Command) {
        let command = match self.pinned_shut {
            true => Command::ExpandPinned,
            false => Command::CollapsePinned,
        };
        (command.title(), command)
    }

    pub fn developer_mode_title(&self) -> Option<&'static str> {
        self.developer_mode
            .map(super::commands::developer_mode_title)
    }

    pub fn trace_title(&self) -> &'static str {
        trace::title(self.tracing)
    }
}

fn same_scalars(a: &MenuBar, b: &MenuBar) -> bool {
    let MenuBar {
        spaces: _,
        extensions: _,
        sidebar_hidden,
        pinned,
        pinned_shut,
        pinned_offered,
        reopen_offered,
        sort_offered,
        broom_offered,
        developer_mode,
        tracing,
        little_off,
        on_top,
        boosts,
        profiles: _,
        appearance,
        sidebar_backups: _,
    } = a;
    *sidebar_hidden == b.sidebar_hidden
        && *pinned == b.pinned
        && *pinned_shut == b.pinned_shut
        && *pinned_offered == b.pinned_offered
        && *reopen_offered == b.reopen_offered
        && *sort_offered == b.sort_offered
        && *broom_offered == b.broom_offered
        && *developer_mode == b.developer_mode
        && *tracing == b.tracing
        && *little_off == b.little_off
        && *on_top == b.on_top
        && *boosts == b.boosts
        && *appearance == b.appearance
}

impl Shell {
    pub(super) fn toggle_on_top(&mut self, cx: &mut Context<Self>) {
        if !self.browser.can_stay_on_top() {
            return;
        }
        self.on_top = !self.on_top;
        log!("browser: stays on top {}", self.on_top as u8);
        self.browser.set_on_top(self.on_top, cx);
        self.kept.on_top = self.on_top;
        self.save_kept();
        self.update_menus(cx);
    }

    pub(super) fn menu_bar(&self, cx: &App) -> MenuBar {
        MenuBar {
            spaces: (self.menu_spaces())
                .map(|space| space_menu_label(&space.icon, &space.name))
                .collect(),
            extensions: self.menu_extensions().cloned().collect(),
            profiles: (self.menu_profiles()).map(|(choices, empty)| (choices.collect(), empty)),
            sidebar_backups: self.menu_sidebar_backups().to_vec(),
            ..self.menu_scalars(cx)
        }
    }

    fn menu_scalars(&self, cx: &App) -> MenuBar {
        MenuBar {
            sidebar_hidden: self.sidebar_hidden,
            pinned: (self.selected != 0).then(|| self.pinned().contains(&self.selected)),
            pinned_shut: self
                .shown_space()
                .is_some_and(|space| space.folders.pinned_shut),
            pinned_offered: self.offers(Command::CollapsePinned)
                || self.offers(Command::ExpandPinned),
            reopen_offered: self.offers(Command::ReopenClosedTab),
            sort_offered: self.offers(Command::SortBySite),
            broom_offered: self.offers(Command::SortIntoFolders),
            developer_mode: self.developer_mode(self.selected),
            tracing: trace::recording(cx),
            little_off: !self.little_windows,
            on_top: self.browser.can_stay_on_top().then_some(self.on_top),
            boosts: self.offers(Command::ViewBoosts),
            appearance: self.app_appearance,
            ..MenuBar::default()
        }
    }

    fn menu_spaces(&self) -> impl Iterator<Item = &Space> {
        self.spaces.iter().filter(|_| !self.one_space())
    }

    fn menu_extensions(&self) -> impl Iterator<Item = &Extension> {
        let profile = self.shown_space().map_or(0, |space| space.profile);
        (self.extensions.get(&profile).into_iter().flatten())
            .filter(|extension| extension.runs(self.private))
    }

    fn menu_profiles(&self) -> Option<(impl Iterator<Item = ProfileChoice> + '_, bool)> {
        if self.one_space() {
            return None;
        }
        self.profile_choices_iter(self.space)
    }

    fn menu_sidebar_backups(&self) -> &[SidebarBackup] {
        (self.shown_space())
            .filter(|space| !self.one_space() && space.agent.is_empty())
            .and_then(|space| self.sidebar_backups.get(&space.profile))
            .map_or(&[], Vec::as_slice)
    }

    pub(super) fn menus_match(&self, cx: &App) -> bool {
        let shown = &self.menus;
        let profiles_match = match (&shown.profiles, self.menu_profiles()) {
            (None, None) => true,
            (Some((shown, shown_empty)), Some((choices, empty))) => {
                *shown_empty == empty && shown.iter().cloned().eq(choices)
            }
            _ => false,
        };
        same_scalars(shown, &self.menu_scalars(cx))
            && profiles_match
            && shown.sidebar_backups.as_slice() == self.menu_sidebar_backups()
            && shown.extensions.iter().eq(self.menu_extensions())
            && shown.spaces.iter().cloned().eq(self
                .menu_spaces()
                .map(|space| space_menu_label(&space.icon, &space.name)))
    }

    pub(super) fn update_menus(&mut self, cx: &mut Context<Self>) {
        if self.menus_match(cx) {
            return;
        }
        let bar = self.menu_bar(cx);
        if bar.extensions != self.menus.extensions {
            let ids: Vec<&str> = bar.extensions.iter().map(|each| each.id.as_ref()).collect();
            log!("browser: extensions menu {}", ids.join(" "));
        }
        self.browser.set_menus(&bar, cx);
        self.menus = bar;
    }

    pub(super) fn refresh_menus(&mut self, cx: &mut Context<Self>) {
        self.send_edit_titles(true, cx);
        self.menus = self.menu_bar(cx);
        self.browser.set_menus(&self.menus, cx);
    }

    pub fn update_title(&mut self, cx: &mut Context<Self>) {
        let title = match self.selected {
            _ if self.is_sign_in() => self.sign_in_title().unwrap_or_default(),
            0 => self
                .shown_space()
                .map(|space| space.name.clone())
                .unwrap_or_default(),
            tab => self.title(tab),
        };
        if title != self.window_title {
            crate::title_log::window(self.selected, &title);
            self.browser.set_window_title(&title, cx);
            self.window_title = title;
        }
        let space =
            (self.shown_space()).map_or_else(SharedString::default, |space| space.name.clone());
        if space != self.root_name {
            self.root_name = space;
            self.root_name_due = true;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::ProfileChoice;
    use crate::shell::{Command, Folders, Page, drag::detents::shell_with};

    #[gpui::test]
    fn the_windows_root_is_named_by_its_space(cx: &mut TestAppContext) {
        use std::rc::Rc;

        use gpui::{Role, VisualTestContext};

        use crate::shell::{Shell, recorder::Recorder};
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        cx.simulate_a11y_activation();
        let root = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            let tree = cx.a11y_tree().expect("GPUI built a tree");
            let (_, node) = (tree.nodes.iter())
                .find(|(_, node)| node.role() == Role::Window)
                .expect("the window's root");
            node.label().map(str::to_string)
        };
        let space =
            |id: u64, name: &str| (id, name.into(), None, 1, "".into(), "".into(), "".into());
        shell.update(cx, |shell, cx| {
            shell.set_spaces(vec![space(1, "Docs"), space(2, "Home")], cx);
            shell.set_space(1, cx);
            shell.set_tabs(1, Vec::new(), vec![10], Vec::new(), Folders::default(), cx);
        });
        assert_eq!(root(cx).as_deref(), Some("Docs"));
        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        assert_eq!(root(cx).as_deref(), Some("Docs"), "a tab shown");
        shell.update(cx, |shell, cx| shell.set_space(2, cx));
        assert_eq!(root(cx).as_deref(), Some("Home"), "another Space shown");
        shell.update(cx, |shell, cx| {
            shell.set_spaces(vec![space(1, "Docs"), space(2, "Away")], cx)
        });
        assert_eq!(root(cx).as_deref(), Some("Away"), "the Space renamed");
    }

    #[gpui::test]
    fn the_menu_bar_names_items_by_what_they_do_now(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[1], &[10], Folders::default());
        assert_eq!(host.menu_bar.borrow().pin_title(), "Pin/Unpin Tab");
        assert_eq!(host.menu_bar.borrow().sidebar_title(), "Hide Sidebar");
        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        assert_eq!(host.menu_bar.borrow().pin_title(), "Pin Tab");
        shell.update(cx, |shell, cx| shell.set_selected(1, cx));
        assert_eq!(host.menu_bar.borrow().pin_title(), "Unpin Tab");
        shell.update(cx, |shell, cx| shell.run(Command::ToggleSidebar, "ui", cx));
        assert_eq!(host.menu_bar.borrow().sidebar_title(), "Show Sidebar");
        assert_eq!(
            host.menu_bar.borrow().pinned_item().1,
            Command::CollapsePinned
        );
        let shut = Folders {
            pinned_shut: true,
            ..Folders::default()
        };
        shell.update(cx, |shell, cx| {
            shell.set_tabs(1, vec![1], vec![10], Vec::new(), shut, cx)
        });
        let item = host.menu_bar.borrow().pinned_item();
        assert_eq!(item, ("Expand Pinned Tabs", Command::ExpandPinned));
    }

    #[gpui::test]
    fn stay_on_top_shows_its_tick_and_the_way_back(cx: &mut TestAppContext) {
        use crate::shell::commands::{ShellHandle, bar_commands};
        let (shell, host) = shell_with(cx, &[1], &[10], Folders::default());
        cx.update(|cx| cx.set_global(ShellHandle(shell.downgrade())));
        let rows = |cx: &mut TestAppContext| -> Vec<String> {
            let rows = cx.update(|cx| bar_commands("top", cx));
            (rows.iter())
                .filter(|row| row.command == Command::StayOnTop)
                .map(|row| row.name.to_string())
                .collect()
        };
        assert_eq!(host.menu_bar.borrow().on_top, Some(false));
        assert_eq!(rows(cx), ["Stay On Top"]);
        host.take();
        shell.update(cx, |shell, cx| shell.run(Command::StayOnTop, "ui", cx));
        assert!(host.take().contains(&"on top true".to_string()));
        assert_eq!(
            host.menu_bar.borrow().on_top,
            Some(true),
            "the menu has no tick"
        );
        assert_eq!(rows(cx), ["Don't Stay On Top"]);
        shell.update(cx, |shell, cx| shell.run(Command::StayOnTop, "ui", cx));
        assert!(host.take().contains(&"on top false".to_string()));
        assert_eq!(host.menu_bar.borrow().on_top, Some(false));
        host.no_stay_on_top.set(true);
        shell.update(cx, |shell, cx| shell.run(Command::StayOnTop, "ui", cx));
        assert!(!host.take().iter().any(|call| call.starts_with("on top")));
        assert!(
            rows(cx).is_empty(),
            "the bar offers it where the window can't"
        );
    }

    #[gpui::test]
    fn the_menu_bar_pins_a_loading_page(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[1], &[10], Folders::default());
        cx.update(crate::shell::bind_keys);
        let loading = Page {
            url: "https://example.com/".into(),
            loading: true,
            ..Page::default()
        };
        shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.set_page(10, loading, cx);
        });
        assert_eq!(host.menu_bar.borrow().pin_title(), "Pin Tab");
        host.take_edits();
        cx.update(|cx| cx.dispatch_action(&crate::shell::Run(Command::TogglePin)));
        assert_eq!(host.take_edits(), ["pinned 10 true"]);
        shell.update(cx, |shell, cx| {
            shell.set_tabs(
                1,
                vec![1, 10],
                Vec::new(),
                Vec::new(),
                Folders::default(),
                cx,
            )
        });
        assert_eq!(host.menu_bar.borrow().pin_title(), "Unpin Tab");
        cx.update(|cx| cx.dispatch_action(&crate::shell::Run(Command::TogglePin)));
        assert_eq!(host.take_edits(), ["pinned 10 false"]);
    }

    #[gpui::test]
    fn developer_mode_s_item_follows_the_page(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        let title = || host.menu_bar.borrow().developer_mode_title();
        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        assert_eq!(title(), None);
        let page = |url: &str, developer_mode| Page {
            url: url.to_string().into(),
            developer_mode,
            ..Page::default()
        };
        shell.update(cx, |shell, cx| {
            shell.set_page(10, page("http://localhost:3000/", true), cx)
        });
        assert_eq!(title(), Some("Turn off Developer Mode for this site"));
        shell.update(cx, |shell, cx| {
            shell.set_page(10, page("http://localhost:3000/", false), cx)
        });
        assert_eq!(title(), Some("Turn on Developer Mode for this site"));
        shell.update(cx, |shell, cx| {
            shell.set_page(10, page("chrome://settings/", false), cx)
        });
        assert_eq!(title(), None);
    }

    #[gpui::test]
    fn the_window_is_titled_by_the_tab_shown(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        assert_eq!(*host.window_title.borrow(), "Work");
        shell.update(cx, |shell, cx| {
            shell.set_title(10, "Example Domain".into(), cx);
            shell.set_selected(10, cx);
        });
        assert_eq!(*host.window_title.borrow(), "Example Domain");
        shell.update(cx, |shell, cx| shell.set_title(10, "Example".into(), cx));
        assert_eq!(*host.window_title.borrow(), "Example");
    }

    #[gpui::test]
    fn change_profile_offers_what_the_spaces_menu_does(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_profiles(vec![(0, "Default".into()), (5, "Work".into())], cx)
        });
        let choice = |profile, name: &str, enabled, checked| ProfileChoice {
            profile,
            name: name.to_string().into(),
            enabled,
            checked,
        };
        let full = vec![
            choice(0, "Default", true, true),
            choice(5, "Work", false, false),
        ];
        assert_eq!(host.menu_bar.borrow().profiles, Some((full, false)));
        shell.update(cx, |shell, cx| {
            shell.set_tabs(
                1,
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Folders::default(),
                cx,
            )
        });
        let empty = vec![
            choice(0, "Default", true, true),
            choice(5, "Work", true, false),
        ];
        assert_eq!(host.menu_bar.borrow().profiles, Some((empty, true)));
    }

    #[gpui::test]
    fn menus_match_agrees_with_building_the_menu_bar(cx: &mut TestAppContext) {
        use super::{MenuBar, SidebarBackup};
        use crate::shell::{Extension, Shell};
        let (shell, _host) = shell_with(cx, &[1], &[10, 11], Folders::default());
        let extension = |id: &str, enabled, incognito| Extension {
            id: id.to_string().into(),
            name: id.to_string().into(),
            enabled,
            pinned: false,
            options: "".into(),
            commands: Vec::new(),
            removable: true,
            incognito,
            crashed: false,
        };
        let space = |id: u64, name: &str, profile| {
            (
                id,
                name.to_string().into(),
                None,
                profile,
                "".into(),
                "".into(),
                "".into(),
            )
        };
        let steps: Vec<Box<dyn Fn(&mut Shell, &mut gpui::Context<Shell>)>> = vec![
            Box::new(|shell, cx| shell.set_selected(10, cx)),
            Box::new(|shell, cx| shell.set_selected(11, cx)),
            Box::new(|shell, cx| shell.set_selected(1, cx)),
            Box::new(move |shell, cx| {
                shell.set_spaces(vec![space(1, "Work", 0), space(2, "Home", 5)], cx)
            }),
            Box::new(|shell, cx| {
                shell.set_profiles(vec![(0, "Default".into()), (5, "Work".into())], cx)
            }),
            Box::new(move |shell, cx| {
                shell.set_extensions(
                    0,
                    vec![extension("a", true, false), extension("b", false, true)],
                    cx,
                )
            }),
            Box::new(|shell, cx| {
                let backup = SidebarBackup {
                    time: 7,
                    label: "Monday".into(),
                };
                shell.set_sidebar_backups(0, vec![backup], cx)
            }),
            Box::new(|shell, cx| shell.run(Command::ToggleSidebar, "ui", cx)),
            Box::new(|shell, cx| {
                shell.set_tabs(
                    1,
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Folders::default(),
                    cx,
                )
            }),
            Box::new(move |shell, cx| {
                shell.set_spaces(vec![space(1, "Docs", 0), space(2, "Home", 5)], cx)
            }),
            Box::new(|shell, cx| shell.set_space(2, cx)),
            Box::new(|shell, cx| shell.set_profiles(vec![(0, "Default".into())], cx)),
        ];
        let perturbed = |bar: &MenuBar| -> Vec<MenuBar> {
            let mut each = Vec::new();
            let mut push = |change: &dyn Fn(&mut MenuBar)| {
                let mut copy = bar.clone();
                change(&mut copy);
                each.push(copy);
            };
            push(&|bar| bar.spaces.push("Extra".into()));
            push(&|bar| {
                bar.spaces.pop();
            });
            push(&|bar| bar.extensions.push(extension("z", true, true)));
            push(&|bar| bar.extensions.clear());
            push(&|bar| bar.sidebar_hidden = !bar.sidebar_hidden);
            push(&|bar| bar.pinned = bar.pinned.map_or(Some(true), |_| None));
            push(&|bar| bar.pinned_shut = !bar.pinned_shut);
            push(&|bar| bar.pinned_offered = !bar.pinned_offered);
            push(&|bar| bar.reopen_offered = !bar.reopen_offered);
            push(&|bar| bar.sort_offered = !bar.sort_offered);
            push(&|bar| bar.broom_offered = !bar.broom_offered);
            push(&|bar| bar.developer_mode = Some(bar.developer_mode != Some(true)));
            push(&|bar| bar.tracing = !bar.tracing);
            push(&|bar| bar.little_off = !bar.little_off);
            push(&|bar| bar.on_top = bar.on_top.map_or(Some(true), |_| None));
            push(&|bar| bar.boosts = !bar.boosts);
            push(&|bar| {
                bar.profiles = bar
                    .profiles
                    .clone()
                    .map_or(Some((Vec::new(), true)), |_| None)
            });
            push(&|bar| {
                if let Some((choices, empty)) = &mut bar.profiles {
                    *empty = !*empty;
                    choices.reverse();
                }
            });
            push(&|bar| {
                bar.sidebar_backups.push(SidebarBackup {
                    time: 1,
                    label: "Old".into(),
                })
            });
            push(&|bar| bar.sidebar_backups.clear());
            each
        };
        let mut seen: Vec<MenuBar> = vec![MenuBar::default()];
        let mut checked = 0;
        for step in &steps {
            shell.update(cx, |shell, cx| {
                step(shell, cx);
                let current = shell.menu_bar(cx);
                let candidates = (seen.iter().cloned())
                    .chain(perturbed(&current))
                    .chain([current.clone()])
                    .collect::<Vec<_>>();
                let kept = std::mem::take(&mut shell.menus);
                for candidate in candidates {
                    let expected = candidate == current;
                    shell.menus = candidate;
                    assert_eq!(shell.menus_match(cx), expected);
                    checked += 1;
                }
                shell.menus = kept;
                assert!(shell.menus_match(cx), "update_menus left the bar stale");
                seen.push(current);
            });
        }
        assert!(checked > 200, "{checked}");
    }
}
