use gpui::{
    Context, Div, SharedString, Stateful, StatefulInteractiveElement,
    accesskit::{Action, Role},
    div,
    prelude::*,
};

use super::{Shell, sidebar_keys::NEW_TAB};

pub(super) const NEW_TAB_ID: &str = "new-tab";
pub(super) const SPACE_NAME_ID: &str = "space-name";

impl Shell {
    pub(super) fn rail_nodes(
        &self,
        sidebar: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (pinned, today) = self.rows();
        let space = self.shown_space();
        let pinned: Vec<u64> = (pinned.into_iter())
            .filter(|&row| !space.is_some_and(|space| space.shut(row)))
            .collect();
        let new_tab = div()
            .id(NEW_TAB_ID)
            .button_named("New Tab")
            .accessibility_id(NEW_TAB_ID)
            .when(self.keyed == Some(NEW_TAB), |row| {
                row.aria_active_descendant()
            })
            .on_click(cx.listener(|shell, _, _, cx| shell.key_show(NEW_TAB, cx)));
        sidebar
            .role(Role::Group)
            .aria_label("Sidebar")
            .children(self.rail_list("Favorites", &self.favorites, cx))
            .child(
                div()
                    .id(SPACE_NAME_ID)
                    .role(Role::Heading)
                    .aria_label(self.space_name())
                    .accessibility_id(SPACE_NAME_ID),
            )
            .children(self.rail_list("Pinned", &pinned, cx))
            .child(new_tab)
            .children(self.rail_list("Today", &today, cx))
    }

    fn rail_list(
        &self,
        name: &'static str,
        rows: &[u64],
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if rows.is_empty() {
            return None;
        }
        let tabs: Vec<u64> = (rows.iter().copied())
            .filter(|&row| !self.is_folder(row))
            .collect();
        let shown = self.row_of(self.selected);
        let nodes: Vec<Stateful<Div>> = (rows.iter().copied())
            .map(|row| {
                let node = div().id(SharedString::from(format!("rail-{name}-{row}")));
                let node = match self.folder_name(row) {
                    Some(folder) => node
                        .button_named(folder)
                        .accessibility_id(format!("folder-{row}"))
                        .aria_expanded(self.folder_open(row)),
                    None => node
                        .role(Role::Tab)
                        .aria_label(self.tab_label(row))
                        .accessibility_id(format!("tab-{row}"))
                        .aria_selected(row == shown)
                        .aria_position_in_set(
                            tabs.iter().position(|&tab| tab == row).unwrap_or(0) + 1,
                        )
                        .aria_size_of_set(tabs.len()),
                };
                node.when(self.keyed == Some(row), |row| row.aria_active_descendant())
                    .on_click(cx.listener(move |shell, _, _, cx| shell.key_show(row, cx)))
            })
            .collect();
        Some(
            div()
                .id(name)
                .role(Role::TabList)
                .aria_label(name)
                .children(nodes),
        )
    }

    fn tab_label(&self, tab: u64) -> String {
        let page = self.page(tab);
        let states = [
            (page.audible && !page.muted, "playing audio"),
            (page.muted, "muted"),
            (page.camera, "using the camera"),
            (page.microphone, "using the microphone"),
            (page.sharing, "sharing"),
            (page.shared, "being shared"),
            (page.loading, "loading"),
            (page.unloaded, "unloaded"),
        ];
        let mut label = self.title(tab).to_string();
        for (_, state) in states.iter().filter(|(on, _)| *on) {
            label.push_str(", ");
            label.push_str(state);
        }
        label
    }

    fn folder_name(&self, row: u64) -> Option<SharedString> {
        let space = self.shown_space()?;
        space
            .folders
            .folders
            .get(&row)
            .map(|(name, _)| name.clone())
    }
}

pub(super) trait Accessible: StatefulInteractiveElement + Sized {
    fn button_named(self, name: impl Into<SharedString>) -> Self {
        self.role(Role::Button).aria_label(name)
    }

    fn pressed_by_mouse_down(self, press: bool, menu: bool) -> Self {
        self.a11y_synthetic_children(move |builder| {
            let node = builder.parent_node();
            if press {
                node.add_action(Action::Click);
            }
            if menu {
                node.add_action(Action::ShowContextMenu);
            }
        })
    }
}

impl<E: StatefulInteractiveElement> Accessible for E {}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui::{
        Entity, TestAppContext, VisualTestContext,
        accesskit::{Action, Node, NodeId, Role, TreeUpdate},
    };

    use crate::shell::{Folders, Page, Shell, recorder::Recorder, sidebar_keys};

    struct Tree(TreeUpdate);

    impl Tree {
        fn read(cx: &mut VisualTestContext) -> Self {
            cx.run_until_parked();
            Tree(cx.a11y_tree().expect("GPUI built a tree"))
        }

        fn node(&self, id: NodeId) -> &Node {
            let found = self.0.nodes.iter().find(|(each, _)| *each == id);
            &found.expect("every child is in the tree").1
        }

        fn named(&self, role: Role, label: &str) -> (NodeId, &Node) {
            let found = (self.0.nodes.iter())
                .find(|(_, node)| node.role() == role && node.label() == Some(label));
            let (id, node) = found.unwrap_or_else(|| panic!("no {role:?} called {label}"));
            (*id, node)
        }

        fn children(&self, id: NodeId) -> Vec<(Role, String)> {
            (self.node(id).children().iter())
                .map(|&child| self.node(child))
                .map(|node| (node.role(), node.label().unwrap_or("").to_owned()))
                .collect()
        }

        fn focused(&self) -> Option<&str> {
            self.node(self.0.focus).author_id()
        }
    }

    fn shell(
        cx: &mut TestAppContext,
        shown: u64,
    ) -> (Entity<Shell>, &mut VisualTestContext, Rc<Recorder>) {
        let host = Rc::new(Recorder::default());
        let browser = host.clone();
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(browser, cx));
        let folders = Folders {
            folders: [(9, ("Work".into(), false))].into(),
            parents: [(10, 9)].into(),
            ..Default::default()
        };
        shell.update(cx, |shell, cx| {
            let space = (1, "Home".into(), None, 1, "".into(), "".into(), "".into());
            shell.set_spaces(vec![space], cx);
            shell.set_space(1, cx);
            shell.set_tabs(
                1,
                vec![1, 2, 3, 9, 10],
                vec![4, 5, 6],
                Vec::new(),
                folders,
                cx,
            );
            for (tab, title) in [
                (1, "Docs"),
                (2, "Mail"),
                (3, "Notes"),
                (10, "Wiki"),
                (4, "News"),
                (5, "Video"),
            ] {
                shell.set_title(tab, title.into(), cx);
            }
            shell.set_title(6, "Search".into(), cx);
            let playing = Page {
                audible: true,
                loading: true,
                ..Page::default()
            };
            shell.set_page(5, playing, cx);
            shell.set_selected(shown, cx);
        });
        cx.run_until_parked();
        (shell, cx, host)
    }

    #[gpui::test]
    fn no_tree_is_built_until_an_assistive_app_asks(cx: &mut TestAppContext) {
        let (shell, cx, _) = shell(cx, 2);
        assert!(!shell.read_with(cx, |shell, _| shell.a11y));
        assert!(cx.a11y_tree().is_none());
        cx.simulate_a11y_activation();
        assert!(shell.read_with(cx, |shell, _| shell.a11y));
        assert!(cx.a11y_tree().is_some());
    }

    #[gpui::test]
    fn the_rail_reads_as_its_heading_new_tab_and_pinned_and_today_tabs(cx: &mut TestAppContext) {
        let (_, cx, _) = shell(cx, 2);
        cx.simulate_a11y_activation();
        let tree = Tree::read(cx);

        let (_, heading) = tree.named(Role::Heading, "Home");
        assert_eq!(heading.author_id(), Some("space-name"));
        let (_, new_tab) = tree.named(Role::Button, "New Tab");
        assert_eq!(new_tab.author_id(), Some("new-tab"));
        assert!(new_tab.supports_action(Action::Click));
        let (sidebar, _) = tree.named(Role::Group, "Sidebar");
        assert_eq!(
            tree.children(sidebar),
            [
                (Role::Heading, "Home".into()),
                (Role::TabList, "Pinned".into()),
                (Role::Button, "New Tab".into()),
                (Role::TabList, "Today".into()),
            ]
        );
        let (pinned, _) = tree.named(Role::TabList, "Pinned");
        assert_eq!(
            tree.children(pinned),
            [
                (Role::Tab, "Docs".into()),
                (Role::Tab, "Mail".into()),
                (Role::Tab, "Notes".into()),
                (Role::Button, "Work".into()),
            ]
        );
        let (today, _) = tree.named(Role::TabList, "Today");
        assert_eq!(
            tree.children(today),
            [
                (Role::Tab, "News".into()),
                (Role::Tab, "Video, playing audio, loading".into()),
                (Role::Tab, "Search".into()),
            ]
        );
        let (_, mail) = tree.named(Role::Tab, "Mail");
        assert_eq!(mail.author_id(), Some("tab-2"));
        assert_eq!(mail.is_selected(), Some(true));
        assert_eq!(
            (mail.position_in_set(), mail.size_of_set()),
            (Some(2), Some(3))
        );
        let (_, news) = tree.named(Role::Tab, "News");
        assert_eq!(news.is_selected(), Some(false));
        let (_, work) = tree.named(Role::Button, "Work");
        assert_eq!(work.author_id(), Some("folder-9"));
        assert_eq!(work.is_expanded(), Some(false));
    }

    #[gpui::test]
    fn the_keyed_row_is_what_a_screen_reader_hears_as_focused(cx: &mut TestAppContext) {
        let (shell, cx, host) = shell(cx, 2);
        cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
        cx.simulate_a11y_activation();
        assert_eq!(
            Tree::read(cx).focused(),
            None,
            "the window's root has no id"
        );

        shell.update(cx, |shell, cx| shell.focus_sidebar(cx));
        assert_eq!(Tree::read(cx).focused(), Some("tab-2"));
        cx.dispatch_action(sidebar_keys::KeyUp);
        assert_eq!(Tree::read(cx).focused(), Some("tab-1"));
        for _ in 0..4 {
            cx.dispatch_action(sidebar_keys::KeyDown);
        }
        assert_eq!(Tree::read(cx).focused(), Some("new-tab"));
        cx.dispatch_action(sidebar_keys::KeyDown);
        assert_eq!(Tree::read(cx).focused(), Some("tab-4"));

        host.take();
        cx.dispatch_action(sidebar_keys::KeyLeave);
        assert!(host.take().contains(&"focus page".to_owned()));
        assert_eq!(shell.read_with(cx, |shell, _| shell.keyed), None);
        assert_eq!(Tree::read(cx).focused(), None);
    }

    #[gpui::test]
    fn a_folder_row_opens_with_the_arrows_and_says_so(cx: &mut TestAppContext) {
        let (shell, cx, host) = shell(cx, 2);
        cx.update(|window, cx| window.focus(&shell.read(cx).focus_handle.clone(), cx));
        shell.update(cx, |shell, cx| shell.focus_sidebar(cx));
        cx.run_until_parked();
        cx.dispatch_action(sidebar_keys::KeyDown);
        cx.dispatch_action(sidebar_keys::KeyDown);
        assert_eq!(shell.read_with(cx, |shell, _| shell.keyed), Some(9));
        host.take();
        cx.dispatch_action(sidebar_keys::KeyOpen);
        assert!(
            host.take().contains(&"folder open 9 true".to_owned()),
            "→ on a shut folder opens it"
        );
    }
}
