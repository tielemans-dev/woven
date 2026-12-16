use std::time::Instant;

use gpui::{
    App, Bounds, Context, Div, FontWeight, MouseButton, Pixels, Stateful, Window, div, prelude::*,
    px,
};

use super::{
    Shell, TITLE, Trouble, fade_at,
    permission::{BUTTONS_TOP, card_button, card_listener},
};

const FADE: f32 = 0.1;

pub(super) const STOPPED: &str = "This page stopped";
pub const RELOAD: &str = "Reload";
pub const NOT_RESPONDING: &str = "Not responding";
pub const WAIT: &str = "Wait";
use crate::tokens::shell::trouble::BUTTON_INSET;
use crate::tokens::shell::trouble::LINE;
use crate::tokens::shell::trouble::WORDS_SIZE;
use crate::tokens::text;

#[derive(Default)]
pub(super) struct CrashCard {
    since: Option<Instant>,
    settled: bool,
}

impl Shell {
    pub(super) fn trouble_changed(&mut self, tab: u64, trouble: Trouble, cx: &mut Context<Self>) {
        log!("browser: page {tab} trouble {}", name(trouble));
        match trouble {
            Trouble::Crashed => {
                self.crash_cards.entry(tab).or_default();
            }
            _ => {
                self.crash_cards.remove(&tab);
            }
        }
        self.note_hang(cx);
    }

    pub(super) fn note_hang(&mut self, cx: &mut Context<Self>) {
        let tab = self.selected;
        let hung = tab != 0 && self.page(tab).trouble == Trouble::Hung && self.browser.in_front();
        let hung = hung.then_some(tab);
        if hung == self.hang_noted {
            return;
        }
        if let Some(before) = std::mem::replace(&mut self.hang_noted, hung) {
            self.browser.hang_note(before, false, cx);
        }
        if let Some(tab) = hung {
            self.browser.hang_note(tab, true, cx);
        }
    }

    pub(super) fn step_crash_cards(&mut self, window: &mut Window) {
        if self.crash_cards.is_empty() {
            return;
        }
        let panes = self.panes(self.selected);
        let now = Instant::now();
        for (&tab, card) in &mut self.crash_cards {
            if !panes.contains(&tab) {
                *card = CrashCard::default();
                continue;
            }
            let since = *card.since.get_or_insert(now);
            if now.duration_since(since).as_secs_f32() < FADE {
                window.request_animation_frame();
            } else if !std::mem::replace(&mut card.settled, true) {
                log!("browser: crash card shown {tab}");
            }
        }
    }

    pub(super) fn crash_cards(
        &self,
        frame: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let shown = self.selected;
        if self.crash_cards.is_empty() || shown == 0 {
            return Vec::new();
        }
        let panes = self.panes(shown);
        let now = Instant::now();
        self.current_frames(frame)
            .into_iter()
            .zip(panes)
            .filter_map(|(bounds, tab)| {
                let card = self.crash_cards.get(&tab)?;
                let opacity = card.since.map_or(0., |since| {
                    fade_at(
                        0.,
                        1.,
                        now.saturating_duration_since(since).as_secs_f32(),
                        FADE,
                    )
                });
                let reload = card_button(&self.palette, "crash-reload", RELOAD)
                    .children(card_listener("crash reload", &self.crash_reload_drawn, tab))
                    .flex_none()
                    .px(px(BUTTON_INSET))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        log!("browser: crash card reload {tab}");
                        shell.browser.reload(tab, false, cx);
                    }));
                let words = div()
                    .text_size(px(WORDS_SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(self.palette.text(TITLE))
                    .child(STOPPED);
                Some(
                    div()
                        .id(("crash-card", tab))
                        .absolute()
                        .left(bounds.left())
                        .top(bounds.top())
                        .w(bounds.size.width)
                        .h(bounds.size.height)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .text_size(px(text::BODY))
                        .line_height(px(LINE))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |shell, _, _, cx| {
                                cx.stop_propagation();
                                if shell.selected != tab {
                                    shell.select(tab, cx);
                                }
                            }),
                        )
                        .children(card_listener("crash card", &self.crash_drawn, tab))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .opacity(opacity)
                                .child(words)
                                .child(div().mt(px(BUTTONS_TOP)).flex().child(reload)),
                        ),
                )
            })
            .collect()
    }

    pub(super) fn waits(&self, tab: u64) -> bool {
        self.questions.contains_key(&tab) || self.page_dialogs.contains_key(&tab)
    }

    pub(super) fn note_waits(&self, tab: u64, cx: &mut App) {
        crate::needs_you::tab_waits(tab, self.waits(tab), cx);
    }
}

fn name(trouble: Trouble) -> String {
    match trouble {
        Trouble::Fine => "fine".into(),
        Trouble::Crashed => "crashed".into(),
        Trouble::Hung => "hung".into(),
        Trouble::NetworkError(code) => format!("network {code}"),
    }
}

#[cfg(test)]
mod tests;
