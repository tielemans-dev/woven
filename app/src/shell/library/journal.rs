use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use chrono::{Local, TimeZone};
use gpui::{
    App, Context, Entity, EventEmitter, Focusable, KeyDownEvent, MouseButton, Render, ScrollHandle,
    SharedString, Task, WeakEntity, Window, div, prelude::*, px, rgba,
};
use woven_text_input::TextInput;
use woven_ui::{
    button::{Weight, button, icon_button},
    icon::Icon,
    probe,
    tokens::Theme,
};

use super::{
    Edit, Shell, Visited, What,
    history_list::{day, day_span},
};
use crate::{
    tokens::desktop as type_size,
    woven2_settings::panels::{field, input, line, note, theme, title},
};

const JOURNAL: u64 = 1 << 62;
const PAGE: usize = 24;
static REQUEST: AtomicU64 = AtomicU64::new(JOURNAL);

pub fn owns(request: u64) -> bool {
    request >> 62 == 1
}

#[derive(Clone)]
pub enum Finish {
    Dismiss,
    Visit(SharedString),
    Restore(u64),
    Clear,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    archived: Option<u64>,
    page: Visited,
    host: SharedString,
}

impl Row {
    fn new(archived: Option<u64>, page: Visited) -> Option<Self> {
        let url = url::Url::parse(&page.url).ok()?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let host = url.host_str()?.to_owned().into();
        Some(Self {
            archived,
            page,
            host,
        })
    }

    fn caption(&self) -> SharedString {
        if self.page.title.trim().is_empty() {
            self.host.clone()
        } else {
            self.page.title.clone()
        }
    }

    fn when(&self) -> String {
        Local
            .timestamp_millis_opt(self.page.visited as i64)
            .single()
            .map(|t| {
                t.format(if t.date_naive() == Local::now().date_naive() {
                    "Today · %H:%M"
                } else {
                    "%e %b %Y · %H:%M"
                })
                .to_string()
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    History,
    Today,
    Archive,
}

pub struct Journal {
    shell: WeakEntity<Shell>,
    profile: u64,
    space: u64,
    list: List,
    input: Entity<TextInput>,
    query: String,
    request: Option<u64>,
    delay: Option<Task<()>>,
    rows: Vec<Row>,
    cursor: usize,
    before: Vec<i64>,
    next: Option<i64>,
    scroll: ScrollHandle,
    confirm: Option<usize>,
    removed: Option<u64>,
    message: Option<&'static str>,
}

impl EventEmitter<Finish> for Journal {}

impl Focusable for Journal {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Journal {
    pub fn new(shell: &Entity<Shell>, profile: u64, list: List, cx: &mut Context<Self>) -> Self {
        let input = input(cx, "Search this profile", "Search titles and addresses");
        cx.observe(&input, |me: &mut Self, input, cx| {
            let input = input.read(cx);
            if input.composing() {
                return;
            }
            let query = input.text().trim();
            if query != me.query {
                me.query = query.to_owned();
                me.before.clear();
                me.reload(true, cx);
            }
        })
        .detach();
        let mut me = Self {
            shell: shell.downgrade(),
            profile,
            space: shell.read(cx).space(),
            list,
            input,
            query: String::new(),
            request: None,
            delay: None,
            rows: Vec::new(),
            cursor: 0,
            before: Vec::new(),
            next: None,
            scroll: ScrollHandle::new(),
            confirm: None,
            removed: None,
            message: None,
        };
        me.reload(false, cx);
        me
    }

    fn current(&self, cx: &App) -> Option<Entity<Shell>> {
        self.shell.upgrade().filter(|shell| {
            shell.read(cx).personal_profile() == Some(self.profile)
                && shell.read(cx).space() == self.space
        })
    }

    pub fn changed(&mut self, profile: Option<u64>, cx: &mut Context<Self>) {
        if (self.list == List::Archive && profile.is_none())
            || (self.list != List::Archive && profile == Some(self.profile))
        {
            self.reload(false, cx);
        }
    }

    fn reload(&mut self, wait: bool, cx: &mut Context<Self>) {
        self.cursor = 0;
        self.confirm = None;
        self.next = None;
        self.message = None;
        self.request = None;
        self.delay = None;
        self.scroll.set_offset(gpui::Point::default());
        self.rows.clear();
        cx.notify();
        if self.query.len() > 1024 {
            self.message = Some("Try a shorter search.");
            return;
        }
        if wait {
            self.delay = Some(cx.spawn(async move |me, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(95))
                    .await;
                _ = me.update(cx, |me, cx| me.fetch(cx));
            }));
        } else {
            self.fetch(cx);
        }
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.delay = None;
        let Some(shell) = self.current(cx) else {
            return;
        };
        let before = self.before.last().copied().unwrap_or_default();
        let shell = shell.read(cx);
        if self.list == List::Archive {
            let query = self.query.to_lowercase();
            let items = shell
                .profile_archive()
                .filter(|t| {
                    query.is_empty()
                        || t.title.to_lowercase().contains(&query)
                        || t.url.to_lowercase().contains(&query)
                })
                .filter_map(|t| {
                    Row::new(
                        Some(t.id),
                        Visited {
                            url: t.url.clone(),
                            title: t.title.clone(),
                            visited: t.archived,
                        },
                    )
                });
            self.rows = items.skip(before as usize).take(PAGE + 1).collect();
            if self.rows.len() > PAGE {
                self.rows.pop();
                self.next = Some(before + PAGE as i64);
            }
        } else {
            let request = REQUEST.fetch_add(1, Ordering::Relaxed);
            let browser = shell.browser.clone();
            if browser.list_history(self.profile, request, before, &self.query, PAGE, cx) {
                self.request = Some(request);
            } else {
                self.message = Some("History is unavailable for this profile.");
            }
        }
        cx.notify();
    }

    pub fn listed(
        &mut self,
        profile: u64,
        request: u64,
        pages: &[Visited],
        more: bool,
        cx: &mut Context<Self>,
    ) {
        if self.request != Some(request)
            || self.profile != profile
            || self.list == List::Archive
            || self.current(cx).is_none()
        {
            return;
        }
        self.request = None;
        let mut seen = HashSet::new();
        let today = (self.list == List::Today).then(|| Local::now().date_naive());
        self.rows = pages
            .iter()
            .filter(|page| {
                let when = day(page.visited);
                (today.is_none() || when == today) && seen.insert((&page.url, when))
            })
            .filter_map(|page| Row::new(None, page.clone()))
            .collect();
        self.next = pages
            .last()
            .filter(|page| today.is_none() || day(page.visited) == today)
            .map(|p| (p.visited * 1000.).round() as i64)
            .filter(|at| more && *at > 0 && self.before.last().is_none_or(|b| *b > *at));
        cx.notify();
    }

    fn open(&self, index: usize, cx: &mut Context<Self>) {
        if self.confirm.is_some() || self.current(cx).is_none() {
            return;
        }
        if let Some(row) = self.rows.get(index) {
            cx.emit(match row.archived {
                Some(id) => Finish::Restore(id),
                None => Finish::Visit(row.page.url.clone()),
            });
        }
    }

    fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.confirm.take() != Some(index) {
            return;
        }
        let (Some(shell), Some(row)) = (self.current(cx), self.rows.get(index)) else {
            return;
        };
        let removed = shell.update(cx, |shell, cx| {
            let (removal, what, edit) = if let Some(id) = row.archived {
                if !shell
                    .profile_archive()
                    .any(|entry| entry.id == id && entry.url == row.page.url)
                {
                    return None;
                }
                let removal = shell.browser.remove_archived(id, cx);
                (
                    removal,
                    What::REMOVE_ARCHIVED,
                    Edit::UndoArchive {
                        removal,
                        scope: crate::shell::undo::ArchiveScope::Entry(id),
                    },
                )
            } else {
                let (begin, end) = day_span(day(row.page.visited)?)?;
                let removal =
                    shell
                        .browser
                        .remove_history(self.profile, &row.page.url, begin, end, cx);
                (
                    removal,
                    What::REMOVE_FROM_HISTORY,
                    Edit::PutBackSuggestion(removal),
                )
            };
            if removal == 0 {
                return None;
            }
            shell.keep(what, Some(edit), cx);
            Some(removal)
        });
        if let Some(removal) = removed {
            self.removed = Some(removal);
            self.rows.remove(index);
            self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
        } else {
            self.message = Some("Couldn’t remove that item. Try again.");
        }
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let (Some(removed), Some(shell)) = (self.removed.take(), self.current(cx)) else {
            return;
        };
        let restored = shell.update(cx, |shell, cx| shell.undo_journal(removed, cx));
        if restored {
            self.reload(false, cx);
        } else {
            self.message = Some("That change can no longer be undone here.");
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).composing() {
            return;
        }
        let k = &event.keystroke;
        if k.modifiers.platform
            && k.key == "z"
            && !k.modifiers.shift
            && self.removed.is_some()
            && self.query.is_empty()
        {
            self.undo(cx);
        } else if k.modifiers != gpui::Modifiers::default() {
            return;
        } else {
            match k.key.as_str() {
                "escape" if self.confirm.take().is_some() => cx.notify(),
                "escape" => cx.emit(Finish::Dismiss),
                "enter" if self.confirm.is_none() => self.open(self.cursor, cx),
                "up" | "down" if !self.rows.is_empty() && self.confirm.is_none() => {
                    self.cursor = if k.key == "up" {
                        self.cursor.saturating_sub(1)
                    } else {
                        (self.cursor + 1).min(self.rows.len() - 1)
                    };
                    self.scroll.scroll_to_item(self.cursor);
                    cx.notify();
                }
                _ => return,
            }
        }
        cx.stop_propagation();
    }

    fn row(&self, index: usize, row: &Row, t: &'static Theme, cx: &Context<Self>) -> gpui::Div {
        let label = row.caption();
        let mut outer = line()
            .h(px(50.))
            .px(px(8.))
            .rounded(px(crate::tokens::radius::ROW))
            .hover(move |s| s.bg(rgba(t.fill)))
            .when(self.cursor == index, |el| el.bg(rgba(t.fill)));
        if self.confirm == Some(index) {
            let text = if self.list == List::Archive {
                format!("Remove “{label}” from Archive?")
            } else {
                format!("Remove visits to “{label}” for this date?")
            };
            return outer
                .child(title(text))
                .child(
                    button("journal-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.confirm = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button("journal-confirm", t, "Remove", Weight::Quiet)
                        .on_press(cx.listener(move |me, _, _, cx| me.remove(index, cx))),
                );
        }
        let id = gpui::ElementId::from(("journal-entry", index));
        outer = outer.child(
            div()
                .id(id.clone())
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .relative()
                .children(probe::track_id(&id, label.clone()))
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .flex_col()
                        .min_w_0()
                        .child(div().truncate().child(label))
                        .child(note(t, row.host.clone()).truncate()),
                )
                .child(note(t, row.when()).truncate().flex_none())
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |me, _, _, cx| me.open(index, cx))),
        );
        outer.child(
            icon_button(
                ("journal-remove", index),
                t,
                Icon::Close,
                if self.list == List::Archive {
                    "Remove from Archive"
                } else {
                    "Remove from History"
                },
            )
            .on_press(cx.listener(move |me, _, _, cx| {
                me.confirm = Some(index);
                me.cursor = index;
                cx.notify();
            })),
        )
    }
}

impl Render for Journal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .p(px(20.))
            .rounded(px(crate::shell::CARD_RADIUS))
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .text_size(px(type_size::LABEL))
            .line_height(px(type_size::LABEL_LINE))
            .capture_key_down(cx.listener(Self::key));
        let Some(shell) = self.current(cx) else {
            return root;
        };
        let name = shell
            .read(cx)
            .profiles
            .iter()
            .find(|(p, _)| *p == self.profile)
            .map(|(_, n)| n.clone())
            .unwrap_or_default();
        let mut head = line();
        for (list, id, label) in [
            (List::History, "journal-history", "History"),
            (List::Today, "journal-today", "Today"),
            (List::Archive, "journal-archive", "Archive"),
        ] {
            head = head.child(
                button(
                    id,
                    t,
                    label,
                    if list == self.list {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, win, cx| {
                    if me.list != list {
                        me.list = list;
                        me.before.clear();
                        me.reload(false, cx);
                    }
                    win.focus(&me.input.focus_handle(cx), cx);
                })),
            );
        }
        head = head
            .child(div().flex_1().min_w_0().child(note(t, name).truncate()))
            .child(
                icon_button("journal-close", t, Icon::Close, "Close")
                    .on_press(cx.listener(|_, _, _, cx| cx.emit(Finish::Dismiss))),
            );
        let mut list = div()
            .id("journal-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.rows.is_empty() {
            let status = if self.request.is_some() || self.delay.is_some() {
                "Searching…"
            } else if !self.query.is_empty() {
                "No matching pages"
            } else if self.list == List::Archive {
                "No recently closed tabs"
            } else if self.list == List::Today {
                "No visits today"
            } else {
                "No visits to show"
            };
            list = list.child(note(t, self.message.unwrap_or(status)).p(px(10.)));
        }
        for (ix, row) in self.rows.iter().enumerate() {
            list = list.child(self.row(ix, row, t, cx));
        }
        let mut footer = line();
        if self.removed.is_some() {
            footer = footer.child(note(t, "Removed")).child(
                button("journal-undo", t, "Undo", Weight::Quiet)
                    .on_press(cx.listener(|me, _, _, cx| me.undo(cx))),
            );
        } else if self.list == List::History {
            footer = footer.child(
                button("journal-clear", t, "Clear History…", Weight::Plain)
                    .on_press(cx.listener(|_, _, _, cx| cx.emit(Finish::Clear))),
            );
        } else {
            let caption = if self.list == List::Today {
                "Visits since midnight"
            } else {
                "Closed tabs from the last 30 days"
            };
            footer = footer.child(note(t, caption).truncate());
        }
        footer = footer.child(div().flex_1());
        if !self.before.is_empty() {
            footer = footer.child(button("journal-newer", t, "Newer", Weight::Plain).on_press(
                cx.listener(|me, _, _, cx| {
                    me.before.pop();
                    me.reload(false, cx);
                }),
            ));
        }
        if let Some(before) = self.next {
            footer = footer.child(button("journal-older", t, "Older", Weight::Plain).on_press(
                cx.listener(move |me, _, _, cx| {
                    if me.next == Some(before) {
                        me.before.push(before);
                        me.reload(false, cx);
                    }
                }),
            ));
        }
        let panel = div()
            .flex()
            .flex_1()
            .flex_col()
            .min_h_0()
            .w_full()
            .max_w(px(760.))
            .gap(px(12.))
            .child(head)
            .child(field(
                t,
                "journal-query",
                "Search this profile",
                &self.input,
            ))
            .child(list)
            .when(!self.rows.is_empty(), |el| {
                el.children(self.message.map(|s| note(t, s)))
            })
            .child(footer);
        root.child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{Archived, recorder::Recorder};
    use gpui::{TestAppContext, VisualTestContext};
    use std::rc::Rc;

    fn fixture(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
        let (shell, cx) = cx.add_window_view(|_, cx| Shell::new(Rc::new(Recorder::default()), cx));
        shell.update(cx, |me, cx| {
            me.set_profiles(vec![(1, "Home".into()), (2, "Work".into())], cx);
            me.set_spaces(
                vec![
                    (10, "First".into(), None, 1, "".into(), "".into(), "".into()),
                    (
                        11,
                        "Second".into(),
                        None,
                        2,
                        "".into(),
                        "".into(),
                        "".into(),
                    ),
                    (12, "Third".into(), None, 1, "".into(), "".into(), "".into()),
                ],
                cx,
            );
            me.set_space(10, cx);
        });
        (shell, cx)
    }
    fn visit(url: &str) -> Visited {
        Visited {
            url: url.to_owned().into(),
            title: "Article".into(),
            visited: 1704001222333.321,
        }
    }
    #[test]
    fn history_requests_and_suggestions_are_disjoint() {
        assert!(!owns(1));
        assert!(!owns(1 << 63));
        assert!(owns(JOURNAL + 4));
    }
    #[test]
    fn only_ordinary_web_pages_can_be_reopened_from_history() {
        for url in [
            "file:///tmp/one",
            "about:blank",
            "javascript:history.back()",
            "https://guest:pass@studio.test",
            "chrome://settings",
            "data:text/plain,abc",
        ] {
            assert!(Row::new(None, visit(url)).is_none());
        }
        assert_eq!(
            Row::new(None, visit("https://garden.test/one"))
                .unwrap()
                .host
                .as_ref(),
            "garden.test"
        );
    }

    #[gpui::test]
    fn a_profile_keeps_its_own_archive_even_when_a_space_moves(cx: &mut TestAppContext) {
        let (shell, cx) = fixture(cx);
        shell.update(cx, |me, cx| {
            let rows = [
                (10, 1, false),
                (11, 2, false),
                (12, 1, false),
                (11, 1, false),
                (23, 1, false),
                (10, 1, true),
                (0, 1, false),
                (0, 0, false),
            ];
            me.set_archive(
                rows.into_iter()
                    .enumerate()
                    .map(|(i, (space, profile, little))| Archived {
                        id: i as u64 + 1,
                        space,
                        profile,
                        little,
                        title: "Item".into(),
                        url: "https://garden.test".into(),
                        archived: 1300.0,
                    })
                    .collect(),
                cx,
            );
            assert_eq!(
                me.profile_archive().map(|a| a.id).collect::<Vec<_>>(),
                [1, 3, 4, 5, 7]
            );
            assert!(!me.reopen_archived(2, cx));
            me.set_space(11, cx);
            assert!(!me.reopen_archived(1, cx));
            assert_eq!(me.profile_archive().map(|a| a.id).collect::<Vec<_>>(), [2]);
            me.private = true;
            assert!(me.profile_archive().next().is_none());
            assert!(!me.reopen_archived(2, cx));
        });
    }

    #[gpui::test]
    fn recently_visited_stops_at_the_local_day_boundary(cx: &mut TestAppContext) {
        let (shell, cx) = fixture(cx);
        let view = cx.update(|_, cx| cx.new(|cx| Journal::new(&shell, 1, List::Today, cx)));
        let mut pages = [
            visit("https://garden.test"),
            visit("https://yesterday.test"),
        ];
        let (start, _) = day_span(Local::now().date_naive()).unwrap();
        pages[0].visited = start as f64 / 1000.;
        pages[1].visited = pages[0].visited - 1.;
        view.update(cx, |j, cx| {
            let first = j.request.unwrap();
            j.listed(1, first, &pages[..1], true, cx);
            assert!(j.next.is_some());
            j.reload(false, cx);
            j.listed(1, j.request.unwrap(), &pages, true, cx);
            assert_eq!(j.rows.len(), 1);
            assert_eq!(j.rows[0].page.url, pages[0].url);
            assert!(j.next.is_none());
            j.list = List::History;
            j.reload(false, cx);
            j.listed(1, j.request.unwrap(), &pages, true, cx);
            assert_eq!(j.rows.len(), 2);
            assert!(j.next.is_some());
        });
    }

    #[gpui::test]
    fn old_search_results_and_confirmations_expire_on_profile_change(cx: &mut TestAppContext) {
        let (shell, cx) = fixture(cx);
        let view = cx.update(|_, cx| cx.new(|cx| Journal::new(&shell, 1, List::History, cx)));
        let pages = [visit("https://garden.test"), visit("https://garden.test")];
        view.update(cx, |j, cx| {
            let first = j.request.unwrap();
            j.reload(false, cx);
            let latest = j.request.unwrap();
            j.listed(1, first, &pages, false, cx);
            j.listed(2, latest, &pages, false, cx);
            assert!(j.rows.is_empty());
            assert_eq!(j.request, Some(latest));
            j.listed(1, latest, &pages, true, cx);
            assert_eq!(j.rows.len(), 1);
            assert_eq!(j.next, Some(1704001222333321));
            j.confirm = Some(0);
        });
        shell.update(cx, |s, cx| s.set_space(11, cx));
        view.update(cx, |j, cx| {
            j.remove(0, cx);
            assert!(j.removed.is_none());
            assert!(j.current(cx).is_none());
            j.reload(false, cx);
            assert!(j.request.is_none());
            assert!(j.rows.is_empty());
        });
    }
}
