use std::time::Duration;

use gpui::{App, Context, SharedString};

use super::{
    Command, Extension, Shell, Space,
    command_names::{
        ENTER_FULL_SCREEN, EXIT_FULL_SCREEN, HIDE_SIDEBAR, PIN_TAB, SHOW_SIDEBAR, UNPIN_TAB,
    },
    commands::orientation_title,
    menus::space_menu_label,
    trace,
};
use crate::theme::Appearance;

const OFFERED: [Command; 71] = [
    Command::NameWindow,
    Command::TaskManager,
    Command::NewTask,
    Command::AskPage,
    Command::NewBoard,
    Command::Share,
    Command::CapturePortion,
    Command::CaptureVisible,
    Command::CaptureFullPage,
    Command::CapturePortrait,
    Command::SavePage,
    Command::Print,
    Command::CopyUrl,
    Command::CopyMarkdownLink,
    Command::Find,
    Command::FindNext,
    Command::FindPrevious,
    Command::JumpToSelection,
    Command::ToggleSidebar,
    Command::Stop,
    Command::Reload,
    Command::ForceReload,
    Command::ClearCookiesAndRefresh,
    Command::ClearCacheAndRefresh,
    Command::AddSplit,
    Command::AddBelow,
    Command::ChangeOrientation,
    Command::FlipSplit,
    Command::SeparateSplit,
    Command::CloseSplitPane,
    Command::SeparatePane,
    Command::ExpandSplit,
    Command::ActualSize,
    Command::ZoomIn,
    Command::ZoomOut,
    Command::Cast,
    Command::ViewSource,
    Command::DevTools,
    Command::InspectElements,
    Command::JavaScriptConsole,
    Command::ToggleFullScreen,
    Command::NewSpace,
    Command::RenameSpace,
    Command::NextSpace,
    Command::PreviousSpace,
    Command::AdjacentTab,
    Command::TogglePin,
    Command::NextTab,
    Command::PreviousTab,
    Command::FocusSidebar,
    Command::SearchTabs,
    Command::NewFolder,
    Command::RevealTab,
    Command::Clear,
    Command::ResetSpaceTabs,
    Command::Back,
    Command::Forward,
    Command::ViewHistory,
    Command::ViewArchive,
    Command::ClearArchive,
    Command::ClearHistory,
    Command::ClearBrowsingData,
    Command::AddExtension,
    Command::ManageExtensions,
    Command::ViewLibrary,
    Command::ViewDownloads,
    Command::ViewMedia,
    Command::ViewBoards,
    Command::ViewAgents,
    Command::MergeAllWindows,
    Command::TemporarySignIn,
];

const MENUS_SETTLE: Duration = Duration::from_millis(150);

#[derive(Clone, Default, PartialEq)]
pub struct MenuBar {
    pub spaces: Vec<SharedString>,
    pub extensions: Vec<Extension>,
    pub sidebar_hidden: bool,
    pub horizontal: bool,
    pub has_window: bool,
    pub layout_enabled: bool,
    pub full_url: bool,
    pub hide_capture_menu: bool,
    pub ask_shown: bool,
    pub offered: u128,
    pub stacked: bool,
    pub full_screen: bool,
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

    pub fn offers(&self, command: Command) -> bool {
        (OFFERED.iter().position(|&each| each == command))
            .is_none_or(|bit| self.offered & 1 << bit != 0)
    }

    pub fn orientation_title(&self) -> &'static str {
        orientation_title(self.stacked)
    }

    pub fn full_screen_title(&self) -> &'static str {
        match self.full_screen {
            true => EXIT_FULL_SCREEN,
            false => ENTER_FULL_SCREEN,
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
        horizontal,
        has_window,
        layout_enabled,
        full_url,
        hide_capture_menu,
        ask_shown,
        offered: _,
        stacked,
        full_screen,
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
        && *horizontal == b.horizontal
        && *has_window == b.has_window
        && *layout_enabled == b.layout_enabled
        && *full_url == b.full_url
        && *hide_capture_menu == b.hide_capture_menu
        && *ask_shown == b.ask_shown
        && *stacked == b.stacked
        && *full_screen == b.full_screen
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
            ..self.menu_scalars(cx, self.offers(Command::MergeAllWindows))
        }
    }

    fn menu_offers(&self, command: Command) -> bool {
        if self.desktop.active
            && self.new_tab
            && (command.needs_visible_page() || command == Command::Stop)
        {
            return false;
        }
        if self.desktop.ask.controlling() {
            return super::commands::private_step_allows(command);
        }
        match command {
            Command::CopyUrl | Command::CopyMarkdownLink => {
                self.offers(command) || !self.chosen.is_empty()
            }
            Command::Cast => self.offers(command) || self.cast.is_some(),
            Command::ResetSpaceTabs => {
                !self.one_space() && self.little.is_none() && !self.pinned().is_empty()
            }
            command => self.offers(command),
        }
    }

    fn menu_offered(&self, merge: bool) -> u128 {
        (OFFERED.iter().enumerate()).fold(0, |bits, (bit, &command)| {
            let offered = match command {
                Command::MergeAllWindows => merge,
                command => self.menu_offers(command),
            };
            bits | u128::from(offered) << bit
        })
    }

    pub(super) fn menu_sidebar_hidden(&self) -> bool {
        match self.browser.woven_active() {
            true => self.desktop.rail_expanded.or(self.kept_rail()) != Some(true),
            false => self.sidebar_hidden,
        }
    }

    fn menu_scalars(&self, cx: &App, merge: bool) -> MenuBar {
        MenuBar {
            sidebar_hidden: self.menu_sidebar_hidden(),
            horizontal: self.desktop.horizontal,
            has_window: true,
            layout_enabled: self.desktop.active
                && self.has_toolbar()
                && !self.desktop.ask.controlling(),
            full_url: self.desktop.full_url,
            hide_capture_menu: self.desktop.hide_capture_menu,
            ask_shown: self.desktop.ask.showing() && !self.desktop.ask.controlling(),
            offered: self.menu_offered(merge),
            stacked: self.stacked(self.selected),
            full_screen: self.full_screen,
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
        if self.one_space()
            || self.little.is_some()
            || self.is_sign_in()
            || self
                .shown_space()
                .is_some_and(|space| !space.agent.is_empty())
        {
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

    fn shown_scalars(&self, cx: &App) -> MenuBar {
        self.menu_scalars(cx, self.menus.offers(Command::MergeAllWindows))
    }

    pub(super) fn menus_match(&self, cx: &App) -> bool {
        let scalars = self.shown_scalars(cx);
        scalars.offered == self.menus.offered && self.menu_lists_match(&scalars)
    }

    fn menu_lists_match(&self, scalars: &MenuBar) -> bool {
        let shown = &self.menus;
        let profiles_match = match (&shown.profiles, self.menu_profiles()) {
            (None, None) => true,
            (Some((shown, shown_empty)), Some((choices, empty))) => {
                *shown_empty == empty && shown.iter().cloned().eq(choices)
            }
            _ => false,
        };
        same_scalars(shown, scalars)
            && profiles_match
            && shown.sidebar_backups.as_slice() == self.menu_sidebar_backups()
            && shown.extensions.iter().eq(self.menu_extensions())
            && shown.spaces.iter().cloned().eq(self
                .menu_spaces()
                .map(|space| space_menu_label(&space.icon, &space.name)))
    }

    pub(super) fn update_menus(&mut self, cx: &mut Context<Self>) {
        let scalars = self.shown_scalars(cx);
        if self.menu_lists_match(&scalars) {
            if scalars.offered != self.menus.offered {
                self.menus.offered = scalars.offered;
                self.show_menus_soon(cx);
            }
            return;
        }
        let bar = self.menu_bar(cx);
        if bar.extensions != self.menus.extensions {
            let ids: Vec<&str> = bar.extensions.iter().map(|each| each.id.as_ref()).collect();
            log!("browser: extensions menu {}", ids.join(" "));
        }
        self.menus_pending = None;
        self.browser.set_menus(&bar, cx);
        self.menus = bar;
    }

    pub(super) fn update_navigation_menus(&mut self, cx: &mut Context<Self>) {
        let before = self.menus.offered;
        for command in [Command::Back, Command::Forward, Command::Stop] {
            let bit = OFFERED.iter().position(|&item| item == command).unwrap();
            let mask = 1u128 << bit;
            if self.menu_offers(command) {
                self.menus.offered |= mask;
            } else {
                self.menus.offered &= !mask;
            }
        }
        if before != self.menus.offered {
            self.show_menus_soon(cx);
        }
    }

    fn show_menus_soon(&mut self, cx: &mut Context<Self>) {
        if self.menus_pending.is_some() {
            return;
        }
        self.menus_pending = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(MENUS_SETTLE).await;
            _ = shell.update(cx, |shell, cx| {
                shell.menus_pending = None;
                shell.browser.set_menus(&shell.menus, cx);
            });
        }));
    }

    pub(super) fn refresh_menus(&mut self, cx: &mut Context<Self>) {
        self.send_edit_titles(true, cx);
        self.menus = self.menu_bar(cx);
        self.menus_pending = None;
        self.browser.set_menus(&self.menus, cx);
    }

    pub fn update_title(&mut self, cx: &mut Context<Self>) {
        let title = match self.selected {
            _ if self.is_sign_in() => self.sign_in_title().unwrap_or_default(),
            _ if let Some(name) = &self.window_name => name.clone(),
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

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[gpui::test]
    fn temporary_sign_in_starts_at_a_regular_selected_origin(cx: &mut TestAppContext) {
        let (shell, _) = shell_with(cx, &[], &[10, 11], Folders::default());
        let page = |url: &str| Page {
            url: url.to_owned().into(),
            ..Page::default()
        };
        shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.set_page(10, page("https://exaMple.com:444/abc?secret=x#yes"), cx);
            assert!(shell.temporary_site(10).is_none());
            shell.set_spaces(
                vec![(1, "Work".into(), None, 1, "".into(), "".into(), "".into())],
                cx,
            );
            shell.set_space(1, cx);
            assert_eq!(
                shell.temporary_site(10).as_deref(),
                Some("https://example.com:444")
            );
            assert!(shell.temporary_site(11).is_none());
            for address in [
                "https://user:secret@example.com/",
                "https://user@example.com/",
                "chrome://settings/",
                "file:///tmp/fixture",
                "https://",
            ] {
                shell.set_page(10, page(address), cx);
                assert!(shell.temporary_site(10).is_none(), "{address}");
                assert!(!shell.offers(Command::TemporarySignIn), "{address}");
            }
            shell.set_page(10, page("http://[::1]:8080/path?query"), cx);
            assert_eq!(
                shell.temporary_site(10).as_deref(),
                Some("http://[::1]:8080")
            );
            shell.private = true;
            assert!(shell.temporary_site(10).is_none());
        });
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
    fn window_names_follow_only_the_window_and_clear_to_the_current_title(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10, 11], Folders::default());
        let (other, second) = shell_with(cx, &[], &[13], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_title(10, "A story".into(), cx);
            shell.set_selected(10, cx);
            shell.run(Command::NameWindow, "ui", cx);
        });
        assert_eq!(host.told_fields.borrow()[0].0, "");
        let save = host.told_action.take().unwrap();
        cx.update(|cx| save(vec!["  北\u{202e}の海  ".into()], cx));
        assert_eq!(*host.window_title.borrow(), "北の海");
        other.update(cx, |shell, cx| {
            shell.set_title(13, "Second".into(), cx);
            shell.set_selected(13, cx);
        });
        assert_eq!(*second.window_title.borrow(), "Second");
        shell.update(cx, |shell, cx| {
            shell.set_title(11, "Another tab".into(), cx);
            shell.set_selected(11, cx);
            shell.run(Command::NameWindow, "ui", cx);
        });
        assert_eq!(host.told_fields.borrow()[0].0, "北の海");
        drop(host.told_action.take());
        assert_eq!(*host.window_title.borrow(), "北の海");
        shell.update(cx, |shell, cx| shell.run(Command::NameWindow, "ui", cx));
        let clear = host.told_action.take().unwrap();
        cx.update(|cx| clear(vec!["  ".into()], cx));
        assert_eq!(*host.window_title.borrow(), "Another tab");
        assert_eq!(shell.read_with(cx, |shell, _| shell.title(10)), "A story");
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
        let both = vec![
            choice(0, "Default", true, true),
            choice(5, "Work", true, false),
        ];
        assert_eq!(host.menu_bar.borrow().profiles, Some((both.clone(), true)));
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
        assert_eq!(host.menu_bar.borrow().profiles, Some((both, true)));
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
            push(&|bar| bar.offered ^= 1);
            push(&|bar| bar.stacked = !bar.stacked);
            push(&|bar| bar.full_screen = !bar.full_screen);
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

    fn shown_items(bar: &super::MenuBar) -> Vec<(String, Command, bool)> {
        use gpui::MenuItem;
        fn walk(items: &[MenuItem], out: &mut Vec<(String, Command, bool)>) {
            for item in items {
                match item {
                    MenuItem::Action {
                        name,
                        action,
                        disabled,
                        ..
                    } => {
                        if let Some(run) = action.as_any().downcast_ref::<crate::shell::Run>() {
                            out.push((name.to_string(), run.0, *disabled));
                        }
                    }
                    MenuItem::Submenu(menu) => walk(&menu.items, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        for menu in crate::menu_bar_items::menus(bar, None, None, false, false, true) {
            walk(&menu.items, &mut out);
        }
        out
    }

    fn enabled(bar: &super::MenuBar, command: Command) -> bool {
        let items = shown_items(bar);
        let mut found = items.iter().filter(|(_, each, _)| *each == command);
        let (_, _, disabled) = found
            .next()
            .unwrap_or_else(|| panic!("{command:?} in the menus"));
        assert!(
            items
                .iter()
                .filter(|(_, each, _)| *each == command)
                .all(|item| item.2 == *disabled),
            "{command:?} shows one state"
        );
        !disabled
    }

    fn built(shell: &gpui::Entity<crate::shell::Shell>, cx: &mut TestAppContext) -> super::MenuBar {
        shell.update(cx, |shell, cx| {
            shell.update_menus(cx);
            assert!(shell.menus_match(cx));
            shell.menu_bar(cx)
        })
    }

    fn web(back: bool, forward: bool, loading: bool) -> Page {
        Page {
            url: "https://example.com/".into(),
            can_go_back: back,
            can_go_forward: forward,
            loading,
            ..Page::default()
        }
    }

    #[gpui::test]
    fn the_empty_page_offers_no_page_commands(cx: &mut TestAppContext) {
        let (shell, _host) = shell_with(cx, &[], &[10], Folders::default());
        let bar = built(&shell, cx);
        for command in [
            Command::Back,
            Command::Forward,
            Command::Stop,
            Command::Reload,
            Command::ForceReload,
            Command::Find,
            Command::JumpToSelection,
            Command::CopyUrl,
            Command::Share,
            Command::SavePage,
            Command::Print,
            Command::AddSplit,
            Command::ZoomIn,
            Command::ActualSize,
            Command::Cast,
            Command::DevTools,
            Command::RevealTab,
        ] {
            assert!(!enabled(&bar, command), "{command:?}");
        }
        for command in [
            Command::NewTab,
            Command::EditUrl,
            Command::CloseTab,
            Command::CloseWindow,
            Command::NewTask,
            Command::AskPage,
            Command::SearchTabs,
            Command::NewSpace,
            Command::ViewHistory,
            Command::ToggleSidebar,
            Command::ToggleFullScreen,
            Command::Settings,
        ] {
            assert!(enabled(&bar, command), "{command:?}");
        }
    }

    #[gpui::test]
    fn new_task_opens_the_same_home_and_ask_on_home_never_attaches_the_covered_page(
        cx: &mut TestAppContext,
    ) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.desktop_layout(false, false, false, true, cx);
            shell.set_selected(10, cx);
            shell.set_page(10, web(false, false, false), cx);
            for command in [Command::NewTask, Command::AskPage] {
                host.take();
                shell.run(command, "ui", cx);
                assert!(shell.new_tab_visible());
                assert_eq!(shell.selected, 10);
                assert!(!shell.desktop.ask.showing());
                let calls = host.take();
                assert!(calls.iter().any(|entry| entry == "home ask"));
                assert!(!calls.iter().any(|entry| entry == "task editor"));
            }
            shell.run(Command::Stop, "ui", cx);
            assert!(!shell.new_tab_visible());
            assert_eq!(shell.selected, 10);
        });
    }

    #[gpui::test]
    fn opening_home_does_not_leave_the_covered_page_actionable(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.desktop_layout(false, false, false, true, cx);
            shell.set_selected(10, cx);
            shell.set_page(10, web(true, false, false), cx);
        });
        let page = built(&shell, cx);
        assert!(enabled(&page, Command::NextTab));
        assert!(enabled(&page, Command::PreviousTab));
        assert!(enabled(&page, Command::TogglePin));
        shell.update(cx, |shell, cx| shell.set_new_tab(true, cx));
        let blank = built(&shell, cx);
        for command in [
            Command::TogglePin,
            Command::Find,
            Command::Print,
            Command::SavePage,
            Command::CopyUrl,
            Command::Reload,
            Command::Back,
            Command::ZoomOut,
            Command::DevTools,
            Command::AdjacentTab,
            Command::TemporarySignIn,
        ] {
            assert!(!blank.offers(command), "{command:?}");
        }
        assert!(enabled(&blank, Command::NewTab));
        assert!(enabled(&blank, Command::NewTask));
        assert!(enabled(&blank, Command::CloseTab));
        host.take();
        shell.update(cx, |s, cx| {
            s.run(Command::Reload, "ui", cx);
            s.run(Command::Reload, "page", cx);
        });
        assert!(!host.take().iter().any(|entry| entry.starts_with("reload ")));
        shell.update(cx, |s, cx| s.set_new_tab(false, cx));
        assert_eq!(built(&shell, cx).offered, page.offered);
        shell.update(cx, |s, cx| s.run(Command::Reload, "ui", cx));
        assert!(host.take().contains(&"reload 10".to_string()));
    }

    #[gpui::test]
    fn cycling_and_pinning_need_visible_targets(cx: &mut TestAppContext) {
        let (shell, _) = shell_with(cx, &[], &[], Folders::default());
        let empty = built(&shell, cx);
        for command in [
            Command::TogglePin,
            Command::NextTab,
            Command::PreviousTab,
            Command::FocusSidebar,
            Command::AdjacentTab,
            Command::ResetSpaceTabs,
        ] {
            assert!(!enabled(&empty, command), "{command:?}");
        }
        let (shell, _) = shell_with(cx, &[], &[10], Folders::default());
        shell.update(cx, |s, cx| s.set_selected(10, cx));
        let only = built(&shell, cx);
        assert!(enabled(&only, Command::FocusSidebar));
        assert!(!enabled(&only, Command::NextTab));
        assert!(!enabled(&only, Command::PreviousTab));
        assert!(enabled(&only, Command::TogglePin));
    }

    #[gpui::test]
    fn back_forward_and_stop_follow_the_shown_page(cx: &mut TestAppContext) {
        let (shell, _host) = shell_with(cx, &[], &[10], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.set_page(10, web(true, false, false), cx);
        });
        let bar = built(&shell, cx);
        assert!(enabled(&bar, Command::Back));
        assert!(!enabled(&bar, Command::Forward));
        assert!(!enabled(&bar, Command::Stop));
        assert!(enabled(&bar, Command::Reload));
        assert!(enabled(&bar, Command::Find));
        assert!(enabled(&bar, Command::ClearCacheAndRefresh));
        assert!(enabled(&bar, Command::AddSplit));
        shell.update(cx, |shell, cx| {
            shell.set_page(10, web(false, true, true), cx)
        });
        let bar = built(&shell, cx);
        assert!(!enabled(&bar, Command::Back));
        assert!(enabled(&bar, Command::Forward));
        assert!(enabled(&bar, Command::Stop));
    }

    #[gpui::test]
    fn split_items_need_a_split_and_name_its_way(cx: &mut TestAppContext) {
        use crate::shell::Split;
        let (shell, _host) = shell_with(cx, &[], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        let bar = built(&shell, cx);
        for command in [
            Command::ChangeOrientation,
            Command::FlipSplit,
            Command::SeparateSplit,
            Command::CloseSplitPane,
            Command::SeparatePane,
            Command::ExpandSplit,
        ] {
            assert!(!enabled(&bar, command), "{command:?} with one pane");
        }
        let split = |stacked| Split {
            tabs: vec![10, 11],
            shares: vec![0.5, 0.5],
            expanded: 10,
            stacked,
            ..Split::default()
        };
        let orientation = |bar: &super::MenuBar| {
            let items = shown_items(bar);
            let (name, _, disabled) = (items.into_iter())
                .find(|(_, command, _)| *command == Command::ChangeOrientation)
                .expect("the orientation item");
            assert!(!disabled);
            name
        };
        for (stacked, title) in [
            (false, "Convert to Vertical Split View"),
            (true, "Convert to Horizontal Split View"),
        ] {
            shell.update(cx, |shell, cx| {
                let tabs = vec![10, 11];
                shell.set_tabs(
                    1,
                    Vec::new(),
                    tabs,
                    vec![split(stacked)],
                    Folders::default(),
                    cx,
                )
            });
            let bar = built(&shell, cx);
            assert_eq!(orientation(&bar), title);
            for command in [
                Command::CloseSplitPane,
                Command::SeparateSplit,
                Command::FlipSplit,
            ] {
                assert!(enabled(&bar, command), "{command:?} in a split");
            }
        }
    }

    #[gpui::test]
    fn a_private_window_offers_only_what_runs_there(cx: &mut TestAppContext) {
        let (shell, _host) = shell_with(cx, &[], &[10], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.private = true;
            shell.set_selected(10, cx);
            shell.set_page(10, web(true, false, false), cx);
        });
        let bar = built(&shell, cx);
        for command in [
            Command::TogglePin,
            Command::NewSpace,
            Command::RenameSpace,
            Command::NextSpace,
            Command::NewBoard,
            Command::NewFolder,
            Command::ResetSpaceTabs,
            Command::ViewHistory,
            Command::ViewArchive,
            Command::ClearHistory,
            Command::ClearBrowsingData,
            Command::ManageExtensions,
            Command::AddExtension,
            Command::ViewAgents,
            Command::MergeAllWindows,
        ] {
            assert!(!enabled(&bar, command), "{command:?}");
        }
        for command in [
            Command::NewTab,
            Command::Back,
            Command::Reload,
            Command::Find,
        ] {
            assert!(enabled(&bar, command), "{command:?}");
        }
    }

    #[gpui::test]
    fn merging_windows_needs_another_window_and_is_read_on_rebuilds(cx: &mut TestAppContext) {
        use crate::shell::OpenWindow;
        let (shell, host) = shell_with(cx, &[], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| shell.refresh_menus(cx));
        assert!(!host.menu_bar.borrow().offers(Command::MergeAllWindows));
        *host.open_windows.borrow_mut() = vec![OpenWindow {
            id: 2,
            space: 1,
            selected: 11,
        }];
        shell.update(cx, |shell, cx| shell.update_menus(cx));
        assert!(
            !host.menu_bar.borrow().offers(Command::MergeAllWindows),
            "a check asks no other window"
        );
        shell.update(cx, |shell, cx| shell.refresh_menus(cx));
        assert!(enabled(&host.menu_bar.borrow(), Command::MergeAllWindows));
        host.open_windows.borrow_mut().clear();
        shell.update(cx, |shell, cx| shell.set_selected(10, cx));
        assert!(!host.menu_bar.borrow().offers(Command::MergeAllWindows));
    }

    #[gpui::test]
    fn the_sidebar_item_follows_the_woven_rail(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        host.woven.set(true);
        shell.update(cx, |shell, cx| shell.hide_sidebar_now(cx));
        assert_eq!(host.menu_bar.borrow().sidebar_title(), "Show Sidebar");
        shell.update(cx, |shell, cx| {
            shell.rail_ready(true, cx);
            assert_eq!(shell.kept_rail(), None);
        });
        assert_eq!(host.menu_bar.borrow().sidebar_title(), "Hide Sidebar");
        shell.update(cx, |shell, cx| {
            shell.rail_changed(false, cx);
            assert_eq!(shell.kept_rail(), Some(false));
        });
        assert_eq!(host.menu_bar.borrow().sidebar_title(), "Show Sidebar");
    }

    #[gpui::test]
    fn full_screen_has_one_view_item_named_by_the_window(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10], Folders::default());
        let view = |bar: &super::MenuBar| {
            let menus = crate::menu_bar_items::menus(bar, None, None, false, false, true);
            assert!(menus.iter().all(|menu| menu.name != "Bookmarks"));
            let view = (menus.into_iter())
                .find(|menu| menu.name == "View")
                .expect("View");
            let mut out = Vec::new();
            for item in &view.items {
                if let gpui::MenuItem::Action {
                    name,
                    action,
                    disabled,
                    ..
                } = item
                    && action.as_any().downcast_ref::<crate::shell::Run>()
                        == Some(&crate::shell::Run(Command::ToggleFullScreen))
                {
                    out.push((name.to_string(), *disabled));
                }
            }
            out
        };
        assert_eq!(
            view(&host.menu_bar.borrow()),
            [("Enter Full Screen".to_string(), false)]
        );
        shell.update(cx, |shell, cx| {
            shell.set_full_screen(true, cx);
        });
        assert_eq!(
            view(&host.menu_bar.borrow()),
            [("Exit Full Screen".to_string(), false)]
        );
    }

    #[gpui::test]
    fn navigation_at_the_same_url_updates_just_the_selected_page(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_selected(10, cx);
            shell.set_page(10, web(false, true, false), cx);
            shell.refresh_menus(cx);
            shell.set_page(11, web(true, false, true), cx);
            assert!(shell.menus_pending.is_none());
            shell.set_page(10, web(true, false, true), cx);
            assert!(shell.menus_pending.is_some());
            assert!(shell.menus_match(cx));
        });
        cx.executor().advance_clock(super::MENUS_SETTLE);
        cx.run_until_parked();
        let bar = host.menu_bar.borrow();
        assert!(bar.offers(Command::Back));
        assert!(!bar.offers(Command::Forward));
        assert!(bar.offers(Command::Stop));
        assert!(shell.read_with(cx, |shell, _| shell.menus_pending.is_none()));
    }

    #[gpui::test]
    fn an_availability_change_reaches_the_menus_after_they_settle(cx: &mut TestAppContext) {
        let (shell, host) = shell_with(cx, &[], &[10, 11], Folders::default());
        shell.update(cx, |shell, cx| {
            shell.set_page(10, web(true, false, false), cx);
            shell.set_page(11, web(false, false, false), cx);
            shell.set_selected(10, cx);
            shell.refresh_menus(cx);
        });
        assert!(host.menu_bar.borrow().offers(Command::Back));
        shell.update(cx, |shell, cx| {
            shell.set_selected(11, cx);
            shell.set_selected(10, cx);
            shell.set_selected(11, cx);
        });
        assert!(
            host.menu_bar.borrow().offers(Command::Back),
            "a tab switch rebuilds no menu"
        );
        assert!(shell.update(cx, |shell, cx| shell.menus_match(cx)));
        cx.executor().advance_clock(super::MENUS_SETTLE);
        cx.run_until_parked();
        assert!(!host.menu_bar.borrow().offers(Command::Back));
        let current = shell.update(cx, |shell, cx| shell.menu_bar(cx));
        assert!(
            *host.menu_bar.borrow() == current,
            "the settled menus are current"
        );
    }
}
