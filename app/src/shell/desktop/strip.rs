use super::super::{Edit, MenuEntry, What, menus::MenuAction};
use super::*;
use crate::tokens::{desktop as type_size, radius};
use gpui::{MouseDownEvent, Point, ScrollHandle, Window};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct State {
    scroll: ScrollHandle,
    revealed: Cell<Option<(u64, usize, usize, i32)>>,
}

#[derive(Clone, Copy)]
struct Drag {
    space: u64,
    window: u64,
    row: u64,
}

struct Ghost(SharedString, &'static Theme);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(radius::CONTROL))
            .bg(rgba(self.1.lift))
            .text_color(rgba(self.1.ink))
            .border_1()
            .border_color(rgba(self.1.hair))
            .px(px(10.))
            .py(px(6.))
            .max_w(px(195.))
            .truncate()
            .text_size(px(type_size::DETAIL))
            .child(self.0.clone())
    }
}

const ACTIVE_WIDTH: f32 = 150.;

#[derive(Debug)]
struct Sizing {
    width: f32,
    overflow: bool,
}
fn sizing(width: f32, count: usize, shrink: bool) -> Sizing {
    let available = (width - 82.).max(0.);
    let min = if shrink { 34. } else { 137. };
    let size = (available + 3.) / count.max(1) as f32 - 3.;
    let size = if size < ACTIVE_WIDTH && count > 1 {
        (available - ACTIVE_WIDTH) / (count - 1) as f32 - 3.
    } else {
        size
    };
    Sizing {
        width: size.clamp(min, 210.),
        overflow: count > 1 && size < min,
    }
}

fn index_after_move(rows: &mut Vec<u64>, from: u64, to: u64) -> bool {
    let (Some(a), Some(b)) = (
        rows.iter().position(|&id| id == from),
        rows.iter().position(|&id| id == to),
    ) else {
        return false;
    };
    if a == b {
        return false;
    }
    rows.remove(a);
    rows.insert(b, from);
    true
}

impl Shell {
    fn strip_drop(&mut self, drag: &Drag, target: u64, cx: &mut Context<Self>) {
        if drag.window != self.browser.window() || drag.space != self.space {
            return;
        }
        let space = self.space;
        let mut order = self
            .today_rows(space)
            .into_iter()
            .map(|(row, _)| row)
            .collect::<Vec<_>>();
        let row = |id| {
            self.shown_space().map_or(id, |s| match s.folder_of(id) {
                0 => id,
                folder => folder,
            })
        };
        if index_after_move(&mut order, row(drag.row), row(target))
            && let Some(rows) = self.order_today(space, &order, cx)
        {
            self.keep(What::MOVE_TAB, Some(Edit::Order { space, rows }), cx);
        }
    }

    fn strip_menu(&mut self, tab: u64, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.today().contains(&tab) {
            return;
        }
        let mut actions: Vec<(MenuEntry, MenuAction)> = Vec::new();
        use woven_ui::view::TabOperation::*;
        let item = |title: &str, op| {
            let action: MenuAction = Box::new(move |shell, cx| shell.tab_operation(tab, op, cx));
            (MenuEntry::named(title.to_owned(), true), action)
        };
        let chosen = self.picked_tabs();
        if chosen.contains(&self.row_of(tab)) {
            if !self.private {
                if self.can_group(&chosen) {
                    actions.push(item(&format!("Group {} Tabs…", chosen.len()), NewGroup));
                }
                actions.push(item("Move to New Pinned Folder…", FolderSelection));
                actions.push(item(
                    if self.chosen_pin() {
                        "Pin Selected Tabs"
                    } else {
                        "Unpin Selected Tabs"
                    },
                    PinSelection,
                ));
            }
            actions.push(item("Copy Selected URLs", CopySelection));
            actions.push(item("Close Selected Tabs", CloseSelection));
            return self.show_menu_in(actions, at, None, false, cx);
        }
        self.unchoose(cx);
        let page = self.page(tab);
        if (page.muted || page.audible) && self.user_media_tab(tab) {
            actions.push(item(
                if page.muted { "Unmute Tab" } else { "Mute Tab" },
                Mute(!page.muted),
            ));
        }
        if self.can_join_pane(tab) {
            use woven_ui::drag::Side;
            for (label, side) in [("Split Right", Side::Right), ("Split Below", Side::Bottom)] {
                actions.push((
                    MenuEntry::new(label, true),
                    Box::new(move |shell, cx| shell.join_pane(tab, side, cx)),
                ));
            }
        }
        for (title, action) in [
            ("New Tab to the Right", Command::AdjacentTab),
            ("Duplicate Tab", Command::DuplicateTab),
            ("Copy URL", Command::CopyUrl),
            ("Rename Tab…", Command::RenameTab),
            ("Pin Tab", Command::TogglePin),
            ("Add to Favorites", Command::FavoriteTab),
            ("Close Tab", Command::CloseTab),
        ] {
            if self.private && !super::super::commands::private_runs(action) {
                continue;
            }
            actions.push((
                MenuEntry::new(title, true),
                Box::new(move |shell, cx| {
                    if !shell.today().contains(&tab) {
                        return;
                    }
                    if action == Command::CloseTab {
                        shell.close_tab(tab, false, cx);
                    } else {
                        shell.run_on(tab, action, cx);
                    }
                }),
            ));
        }
        if !self.private {
            if let Some(group) = self
                .shown_space()
                .map(|space| space.folder_of(tab))
                .filter(|&id| id != 0)
            {
                actions.push(item("Remove from Group", Detach));
                for (title, op) in [
                    ("Rename Group…", RenameGroup),
                    ("Ungroup", Ungroup),
                    ("Close Group…", CloseGroup),
                ] {
                    actions.push((
                        MenuEntry::new(title, true),
                        Box::new(move |shell, cx| shell.tab_operation(group, op, cx)),
                    ));
                }
            }
            if self.today().first() != Some(&tab) {
                actions.push(item("Close Tabs to the Left…", CloseBefore));
            }
            if self.today().last() != Some(&tab) {
                actions.push(item("Close Tabs to the Right…", CloseAfter));
            }
            if self.today().len() > 1 {
                actions.push(item("Close Other Tabs…", CloseOthers));
            }
            actions.push(item("Tidy Tabs…", Tidy));
            actions.push(item("Edit Tidy Rules…", Rules));
        }
        self.show_menu_in(actions, at, None, false, cx);
    }

    pub(super) fn tab_strip(
        &self,
        width: f32,
        prefs: &Ui2Prefs,
        theme: &'static Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let shrink = prefs.shrink_tabs;
        let tint = if prefs.page_tint && !self.private {
            let protections = crate::agents::global(cx).and_then(|agents| {
                agents
                    .read(cx)
                    .site_protections(self.space(), &self.page(self.selected).url)
            });
            self.tab_bar_color(self.selected, protections)
        } else {
            None
        };
        let rows: Vec<_> = self
            .shown_space()
            .into_iter()
            .flat_map(|space| {
                space
                    .today
                    .iter()
                    .copied()
                    .filter(move |&tab| !space.later(tab))
            })
            .collect();
        let size = sizing(width, rows.len(), shrink);
        let selected = self.row_of(self.selected);
        let strip = &self.desktop.strip;
        let scroll = &strip.scroll;
        let position = rows.iter().position(|&row| row == selected);
        let state = position.map(|at| (selected, at, rows.len(), width.round() as i32));
        if strip.revealed.replace(state) != state
            && let Some(at) = position
        {
            scroll.scroll_to_item(at);
        }
        let arrow = |right: bool| {
            let (id, icon, label) = if right {
                ("strip-right", Icon::ChevronRight, "Scroll tabs right")
            } else {
                ("strip-left", Icon::ChevronLeft, "Scroll tabs left")
            };
            icon_button(id, theme, icon, label).on_press(cx.listener(move |shell, _, _, cx| {
                let scroll = &shell.desktop.strip.scroll;
                let by = scroll.bounds().size.width * 0.8;
                let mut offset = scroll.offset();
                offset.x =
                    (offset.x + if right { -by } else { by }).clamp(-scroll.max_offset().x, px(0.));
                scroll.set_offset(offset);
                cx.notify();
            }))
        };
        let tabs = rows.iter().copied().map(|row| {
            let current = selected == row;
            let picked = self.chosen.contains(&row);
            let tab = if current {
                self.selected
            } else {
                self.row_tab(row)
            };
            let in_split = self.panes(tab).len();
            let title = self.title(tab);
            let name = if in_split > 1 {
                format!("{title} · {in_split} panes").into()
            } else {
                title.clone()
            };
            let id = gpui::ElementId::from(("strip-tab", tab));
            let close = gpui::ElementId::from(("strip-close", tab));
            let mark = woven_ui::probe::track_id(&id, name.clone());
            let remove = woven_ui::probe::track_id(&close, "Close Tab");
            let drag = Drag {
                space: self.space,
                window: self.browser.window(),
                row,
            };
            let tiny = size.width < 75.;
            let wide = size.width >= 110.;
            let width = if current {
                size.width.max(ACTIVE_WIDTH)
            } else {
                size.width
            };
            let ghost = name.clone();
            let highlighted = current && !self.new_tab;
            div()
                .id(id)
                .role(gpui::Role::Tab)
                .aria_label(name.clone())
                .aria_selected(highlighted || picked)
                .relative()
                .children(mark)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(29.))
                .px(px(8.))
                .flex_none()
                .w(px(width))
                .overflow_hidden()
                .rounded(px(radius::CONTROL))
                .text_size(px(type_size::ACTION))
                .text_color(rgba(if highlighted { theme.ink } else { theme.ink2 }))
                .when(highlighted, |el| {
                    el.bg(rgba(theme.lift))
                        .shadow(woven_ui::glass::lifted(theme))
                })
                .when(picked, |el| {
                    el.bg(rgba(theme.fill2))
                        .border_1()
                        .border_color(rgba(theme.ink3))
                })
                .when(!highlighted, |el| el.hover(|s| s.bg(rgba(theme.fill))))
                .child(woven_ui::cell::tab_icon(
                    theme,
                    15.,
                    self.woven_favicon(tab, theme == &woven_ui::tokens::DARK),
                    woven_ui::model::monogram(&title),
                ))
                .when(!tiny || current, |el| {
                    el.child(div().min_w_0().flex_1().truncate().child(name))
                })
                .when(current || wide, |el| {
                    el.child(
                        div()
                            .id(close)
                            .relative()
                            .role(gpui::Role::Button)
                            .aria_label("Close Tab")
                            .children(remove)
                            .size(px(16.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(radius::CONTROL))
                            .hover(|s| s.bg(rgba(theme.fill2)))
                            .child(icon(Icon::Close, 12., theme.ink2))
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                cx.stop_propagation();
                                if shell.today().contains(&tab) {
                                    shell.close_tab(tab, false, cx);
                                }
                            })),
                    )
                })
                .on_drag(drag, move |_, _, _, cx| {
                    cx.new(|_| Ghost(ghost.clone(), theme))
                })
                .drag_over::<Drag>(move |el, _, _, _| {
                    el.bg(rgba(theme.fill2))
                        .border_1()
                        .border_color(rgba(theme.ink3))
                })
                .on_drop(
                    cx.listener(move |shell, drag: &Drag, _, cx| shell.strip_drop(drag, row, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |shell, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        shell.strip_menu(tab, e.position, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        if shell.today().contains(&tab) {
                            shell.close_tab(tab, false, cx);
                        }
                    }),
                )
                .on_click(cx.listener(move |shell, e: &gpui::ClickEvent, _, cx| {
                    let m = e.modifiers();
                    if m.platform || m.shift {
                        shell.choose_tab(tab, m.shift, m.platform, cx)
                    } else {
                        shell.activate_sidebar_tab(tab, cx)
                    }
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(STRIP))
            .w_full()
            .px(px(7.))
            .gap(px(4.))
            .bg(woven_ui::glass::tab_bar(
                theme,
                woven_ui::model::SurfaceStyle::Solid,
                tint,
            ))
            .when(size.overflow, |el| el.child(arrow(false)))
            .child(
                div()
                    .id("strip-tabs")
                    .role(gpui::Role::TabList)
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .gap(px(3.))
                    .overflow_x_scroll()
                    .track_scroll(scroll)
                    .children(tabs),
            )
            .when(size.overflow, |el| el.child(arrow(true)))
            .child(
                icon_button("strip-new", theme, Icon::Plus, "New Tab").on_press(
                    cx.listener(|shell, _, _, cx| shell.run(Command::NewTab, "toolbar", cx)),
                ),
            )
            .child(
                icon_button("strip-search", theme, Icon::Search, "Search Tabs").on_press(
                    cx.listener(|shell, _, _, cx| shell.run(Command::SearchTabs, "toolbar", cx)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_strips_keep_a_visible_target() {
        assert!(!sizing(970., 8, true).overflow);
        assert!(sizing(970., 8, false).overflow);
        for extra in [false, true] {
            let dense = sizing(480., 80, extra);
            assert!(dense.overflow && dense.width >= 34.);
        }
    }
    #[test]
    fn reorder_changes_only_the_chosen_row() {
        let mut rows = vec![5, 7, 9, 13];
        assert!(index_after_move(&mut rows, 5, 9));
        assert_eq!(rows, [7, 9, 5, 13]);
        assert!(!index_after_move(&mut rows, 5, 11));
        assert!(index_after_move(&mut rows, 5, 7));
        assert_eq!(rows, [5, 7, 9, 13]);
    }
}
