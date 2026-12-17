use super::*;
use browser::{
    agents,
    selectable::Selection,
    shell::{
        Shell, Translation,
        quick::{SelectedTranslation, SelectionPage},
    },
    tokens::desktop as type_size,
};
use gpui::{EventEmitter, FontWeight, KeyDownEvent, Modifiers, ScrollHandle};
use std::sync::atomic::{AtomicU64, Ordering};
use woven_ui::{
    button::{Weight, button, icon_button},
    icon::Icon,
};

const READER: u64 = 1 << 63;
static REQUEST: AtomicU64 = AtomicU64::new(READER);
const LIMIT: usize = 256 * 1024;
const PAGE: usize = 12 * 1024;
const ROWS: usize = 48;
const SIZES: [f32; 6] = [15., 17., 19., 21., 24., 28.];

pub(crate) fn owns(request: u64) -> bool {
    request & READER != 0
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pages: Vec<Vec<SharedString>>,
    cut: bool,
    problem: Option<&'static str>,
}

impl Snapshot {
    pub(crate) fn new(bytes: Option<&[u8]>) -> Self {
        let Some(bytes) = bytes else {
            return Self::default();
        };
        let cut = bytes.len() > LIMIT;
        let text = match std::str::from_utf8(&bytes[..bytes.len().min(LIMIT)]) {
            Ok(text) => text,
            Err(e) if cut && e.error_len().is_none() => {
                std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default()
            }
            Err(_) => return Self::default(),
        };
        let mut pages = Vec::new();
        let mut page = Vec::new();
        let mut len = 0;
        for mut line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            while !line.is_empty() {
                let mut end = line.floor_char_boundary(2048.min(line.len()));
                if end < line.len()
                    && let Some(boundary) = line[..end]
                        .rfind(char::is_whitespace)
                        .filter(|&i| i > end / 2)
                {
                    end = boundary;
                }
                if len + end > PAGE || page.len() == ROWS {
                    pages.push(std::mem::take(&mut page));
                    len = 0;
                }
                page.push(SharedString::from(line[..end].to_owned()));
                len += end;
                line = line[end..].trim_start();
            }
        }
        if !page.is_empty() {
            pages.push(page);
        }
        Self {
            pages,
            cut,
            problem: None,
        }
    }

    fn translated(result: Result<String, Translation>) -> Self {
        let message = match result {
            Ok(text) => return Self::new(Some(text.as_bytes())),
            Err(Translation::Missing) => {
                "Download both languages in System Settings under Language & Region, then try again."
            }
            Err(_) => "Couldn’t translate this selection. Return to the page and try again.",
        };
        Self {
            problem: Some(message),
            ..Default::default()
        }
    }
}

pub(super) struct Reader {
    owner: WeakEntity<Shell>,
    source: SelectionPage,
    request: u64,
    host: SharedString,
    title: SharedString,
    text: Option<Snapshot>,
    other: Option<Snapshot>,
    original: bool,
    page: usize,
    size: usize,
    scroll: ScrollHandle,
    selection: Selection,
}

struct Close(bool);
impl EventEmitter<Close> for Reader {}

impl Reader {
    fn new(
        shell: &Entity<Shell>,
        source: SelectionPage,
        request: u64,
        translation: Option<&SelectedTranslation>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(shell, |me: &mut Self, _, cx| {
            me.check(cx);
        })
        .detach();
        if let Some(agents) = agents::global(cx) {
            cx.observe(&agents, |me: &mut Self, _, cx| {
                me.check(cx);
            })
            .detach();
        }
        let current = shell.read(cx);
        let host = agents::site(&current.page(source.tab()).url).into();
        let title = match translation {
            Some(target) => format!("Translation · {}", target.language).into(),
            None => current.title(source.tab()),
        };
        Self {
            owner: shell.downgrade(),
            source,
            request,
            host,
            title,
            text: None,
            other: translation.map(|t| Snapshot::new(Some(t.text.as_bytes()))),
            original: false,
            page: 0,
            size: 2,
            scroll: ScrollHandle::new(),
            selection: Selection::new(cx),
        }
    }

    fn check(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .owner
            .upgrade()
            .is_some_and(|s| s.read(cx).selection_page(cx) == Some(self.source))
        {
            return true;
        }
        self.text = None;
        self.other = None;
        self.selection.clear();
        cx.emit(Close(false));
        false
    }

    fn switch_text(&mut self, cx: &mut Context<Self>) {
        if self.other.is_some() && self.text.is_some() {
            std::mem::swap(&mut self.text, &mut self.other);
            self.original = !self.original;
            self.page = 0;
            self.selection.clear();
            self.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    fn resize(&mut self, step: isize, cx: &mut Context<Self>) {
        self.size = self.size.saturating_add_signed(step).min(SIZES.len() - 1);
        cx.notify();
    }

    fn turn(&mut self, step: isize, cx: &mut Context<Self>) {
        let index = self.page.saturating_add_signed(step);
        if index != self.page && self.text.as_ref().is_some_and(|s| index < s.pages.len()) {
            self.page = index;
            self.selection.clear();
            self.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers != Modifiers::default()
            && !(key.key == "space"
                && key.modifiers
                    == (Modifiers {
                        shift: true,
                        ..Default::default()
                    }))
        {
            return;
        }
        let distance = (self.scroll.bounds().size.height - px(44.)).max(px(40.));
        let offset = self.scroll.offset().y;
        let end = -self.scroll.max_offset().y;
        let target = match key.key.as_str() {
            "escape" => {
                cx.emit(Close(true));
                None
            }
            "right" => {
                self.turn(1, cx);
                None
            }
            "left" => {
                self.turn(-1, cx);
                None
            }
            "home" => Some(px(0.)),
            "end" => Some(end),
            "up" => Some(offset + px(52.)),
            "down" => Some(offset - px(52.)),
            "pageup" => Some(offset + distance),
            "space" if key.modifiers.shift => Some(offset + distance),
            "pagedown" | "space" => Some(offset - distance),
            _ => return,
        };
        if let Some(y) = target {
            self.scroll
                .set_offset(point(px(0.), y.clamp(end.min(px(0.)), px(0.))));
            cx.notify();
        }
        cx.stop_propagation();
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = woven_ui::view::theme_of(window, cx);
        let root = div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .rounded(px(browser::shell::CARD_RADIUS))
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .text_size(px(type_size::LABEL))
            .line_height(px(type_size::LABEL_LINE))
            .capture_key_down(cx.listener(Self::key));
        let root = self.selection.keys(root);
        self.selection
            .begin_frame(rgba(type_size::SELECTION).into());
        if !self.check(cx) {
            return root;
        }
        let font = SIZES[self.size];
        let count = self.text.as_ref().map_or(0, |s| s.pages.len());
        let bar = || {
            div()
                .w_full()
                .max_w(px(784.))
                .px(px(20.))
                .py(px(12.))
                .flex()
                .items_center()
                .flex_none()
                .min_w_0()
                .gap(px(8.))
        };
        let head = bar()
            .child(
                div()
                    .truncate()
                    .min_w_0()
                    .flex_1()
                    .text_color(rgba(t.ink2))
                    .child(self.host.clone()),
            )
            .when(self.other.is_some() && self.text.is_some(), |head| {
                head.child(
                    button(
                        "reader-original",
                        t,
                        if self.original {
                            "Translation"
                        } else {
                            "Original"
                        },
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(|me, _, _, cx| me.switch_text(cx))),
                )
            })
            .child(
                button("reader-smaller", t, "A−", Weight::Plain)
                    .disabled(self.size == 0)
                    .on_press(cx.listener(|me, _, _, cx| me.resize(-1, cx))),
            )
            .child(div().text_color(rgba(t.ink2)).child(format!("{font:.0}")))
            .child(
                button("reader-larger", t, "A+", Weight::Plain)
                    .disabled(self.size + 1 == SIZES.len())
                    .on_press(cx.listener(|me, _, _, cx| me.resize(1, cx))),
            )
            .child(
                icon_button("reader-close", t, Icon::Close, "Close Reading Mode")
                    .on_press(cx.listener(|_, _, _, cx| cx.emit(Close(true)))),
            );
        let mut body = div()
            .id("reader-scroll")
            .w_full()
            .max_w(px(784.))
            .px(px(28.))
            .py(px(24.))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap(px(font * 0.9))
            .text_size(px(font))
            .line_height(px(font * 1.6));
        match &self.text {
            None if self.other.is_some() => body = body.child("Translating selection…"),
            None => body = body.child("Reading page…"),
            Some(text) if text.pages.is_empty() => {
                body = body.child(text.problem.unwrap_or("This page has no readable text."))
            }
            Some(text) => {
                let rows = &text.pages[self.page];
                let title = if self.original {
                    SharedString::from("Original")
                } else {
                    self.title.clone()
                };
                if self.page == 0 && !title.is_empty() {
                    body = body.child(
                        div()
                            .flex_none()
                            .w_full()
                            .text_size(px(font * 1.6))
                            .line_height(px(font * 2.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.selection.text(0, 0, title.clone())),
                    );
                }
                for (i, p) in rows.iter().enumerate() {
                    if i == 0 && self.page == 0 && p == &title && self.other.is_none() {
                        continue;
                    }
                    body = body.child(
                        div()
                            .w_full()
                            .flex_none()
                            .child(self.selection.text(0, i + 1, p.clone()).joins("\n\n")),
                    );
                }
                if text.cut && self.page + 1 == count {
                    body = body.child(
                        div()
                            .flex_none()
                            .text_size(px(type_size::LABEL))
                            .text_color(rgba(t.ink2))
                            .child("This page is long. Return to the original to keep reading."),
                    );
                }
            }
        }
        root.child(head).child(body).when(count > 1, |root| {
            root.child(
                bar()
                    .child(
                        button("reader-previous", t, "Previous", Weight::Plain)
                            .disabled(self.page == 0)
                            .on_press(cx.listener(|me, _, _, cx| me.turn(-1, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_color(rgba(t.ink2))
                            .child(format!("{} of {count}", self.page + 1)),
                    )
                    .child(
                        button("reader-next", t, "Next", Weight::Plain)
                            .disabled(self.page + 1 == count)
                            .on_press(cx.listener(|me, _, _, cx| me.turn(1, cx))),
                    ),
            )
        })
    }
}

pub(crate) fn open(
    window: u64,
    page: SelectionPage,
    translation: Option<SelectedTranslation>,
    cx: &mut App,
) {
    let (Some(handle), Some((shell, _, view))) = (modal(), super::super::live(window)) else {
        return;
    };
    if shell.read(cx).selection_page(cx) != Some(page) {
        return;
    }
    if let Some(t) = &translation
        && shell.read(cx).selection_languages(page.tab()) != Some((t.from.clone(), t.to.clone()))
    {
        return;
    }
    let current = shell.read(cx).at_page_corner(0., 0., 0.).1;
    let rect = field_area(
        window,
        Placement::NewTab,
        (current.width.into(), current.height.into()),
        cx,
    );
    let request = REQUEST.fetch_add(1, Ordering::Relaxed);
    _ = handle.update(cx, |modal, win, cx| {
        modal.leave_surface(cx);
        modal.shown = Some(Shown::Reader { window });
        modal.private = false;
        modal.space = shell.read(cx).space();
        modal.profile = shell.read(cx).personal_profile();
        modal.thread = None;
        modal.search = Default::default();
        modal.viewport = (rect.width, rect.height);
        modal.ui_view = view;
        modal.placed = Some(rect);
        win.resize(size(px(rect.width), px(rect.height)));
        let reader = cx.new(|cx| Reader::new(&shell, page, request, translation.as_ref(), cx));
        let done = cx.subscribe(&reader, move |modal, entry, close: &Close, cx| {
            if modal.shown == Some(Shown::Reader { window })
                && modal
                    .reader
                    .as_ref()
                    .is_some_and(|(shown, _)| *shown == entry)
            {
                modal.hide_with(close.0, cx);
            }
        });
        let focus = reader.read(cx).selection.focus_handle().clone();
        win.focus(&focus, cx);
        modal.reader = Some((reader, done));
        place(view, rect, true, false);
        cx.notify();
        if let Some(t) = translation {
            crate::translate_host::selection(
                &t.from,
                &t.to,
                &t.text,
                Box::new(move |result| {
                    let snapshot = Snapshot::translated(result);
                    crate::update_app_later(move |cx| ready(page.tab(), request, snapshot, cx));
                }),
            );
        } else {
            bc_safe::tab_read_text(page.tab(), request);
        }
    });
}

pub(crate) fn ready(tab: u64, request: u64, text: Snapshot, cx: &mut App) {
    let Some(entity) = modal_entity() else {
        return;
    };
    let Some((reader, _)) = entity.read(cx).reader.as_ref() else {
        return;
    };
    let reader = reader.clone();
    let accepted = reader.update(cx, |me, cx| {
        if me.source.tab() != tab || me.request != request || me.text.is_some() || !me.check(cx) {
            return false;
        }
        me.text = Some(text);
        cx.notify();
        true
    });
    if accepted && let Some(handle) = modal() {
        _ = cx.update_window(handle.into(), |_, window, _| {
            window.refresh();
            window.on_next_frame(|window, _| window.refresh());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_pages_keep_japanese_and_break_unspaced_lines() {
        let text = "夏空".repeat(LIMIT);
        let snap = Snapshot::new(Some(text.as_bytes()));
        assert!(snap.cut);
        let flat: String = snap
            .pages
            .iter()
            .flatten()
            .map(|line| line.as_ref())
            .collect();
        assert_eq!(&flat, &text[..text.floor_char_boundary(LIMIT)]);
        assert!(
            snap.pages
                .iter()
                .all(|p| p.len() <= ROWS && p.iter().map(|s| s.len()).sum::<usize>() <= PAGE)
        );
        assert!(snap.pages.iter().flatten().all(|s| s.len() <= 2048));
    }
    #[test]
    fn translation_failure_and_missing_language_have_distinct_recovery() {
        let missing = Snapshot::translated(Err(Translation::Missing));
        let failed = Snapshot::translated(Err(Translation::Failed));
        let done = Snapshot::translated(Ok("Hola".into()));
        assert!(missing.problem.unwrap().contains("Download"));
        assert!(failed.problem.unwrap().contains("try again"));
        assert!(missing.pages.is_empty() && failed.pages.is_empty());
        assert_eq!(done.pages[0][0], "Hola");
        assert_eq!(done.problem, None);
    }

    #[test]
    fn no_text_and_invalid_utf8_show_empty_state() {
        for bytes in [None, Some(b"  \t\r\n" as &[u8]), Some(b"broken\xff")] {
            assert!(Snapshot::new(bytes).pages.is_empty());
        }
        let text = " Paper kites \n\n".repeat(100);
        let snap = Snapshot::new(Some(text.as_bytes()));
        assert!(!snap.cut);
        assert_eq!(snap.pages.len(), 3);
        assert_eq!(snap.pages.iter().flatten().count(), 100);
        assert!(snap.pages.iter().flatten().all(|s| s == "Paper kites"));
        assert!(!owns(1) && !owns(1 << 62) && owns(READER + 1));
    }
}
