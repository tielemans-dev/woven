use std::rc::Rc;

use gpui::{App, Context, Task};

use crate::palette::Tone;
use crate::space_icon::has_icon;
use crate::tab_switcher::Icon;
use crate::tab_switcher::{Ask, DELAY, Heard, Item, Show};

use super::rows::speaker_glyph;
use super::{Shell, host, tile_theme};

pub(super) struct Held {
    start: u64,
    rows: Vec<u64>,
    at: usize,
    shown: bool,
    preview: bool,
    _delay: Option<Task<()>>,
    escape: Option<gpui::Subscription>,
}

fn control_down(cx: &mut App) -> bool {
    let Some(window) = cx.active_window() else {
        return false;
    };
    window
        .update(cx, |_, window, _| window.modifiers().control)
        .unwrap_or(false)
}

impl Shell {
    pub(super) fn walk(
        &mut self,
        rows: Vec<u64>,
        forward: bool,
        from: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(held) = &mut self.held {
            let count = held.rows.len();
            held.at = step(held.at, forward, count);
            if !held.preview {
                let row = held.rows[held.at];
                let tab = self.row_tab(row);
                self.walked = Some(tab);
                return self.select(tab, cx);
            }
            match held.shown {
                true => self.browser.tab_switcher(Ask::Select(held.at), cx),
                false => self.show_switcher(cx),
            }
            return;
        }
        let prefs = cx.try_global::<crate::woven2_settings::Ui2Prefs>();
        let preview = prefs.is_none_or(|prefs| prefs.tab_preview);
        let by_tab = prefs.is_some_and(|p| p.tab_cycle == woven_ui::settings::TabCycle::Order);
        let mut order: Vec<u64> = Vec::new();
        for row in self
            .recent
            .iter()
            .filter(|_| !by_tab)
            .map(|&tab| self.row_of(tab))
            .chain(rows.iter().copied())
        {
            if rows.contains(&row) && !order.contains(&row) {
                order.push(row);
            }
        }
        let count = order.len();
        let next = match order
            .iter()
            .position(|&row| row == self.row_of(self.selected))
        {
            Some(at) => step(at, forward, count),
            None if forward && count > 0 => 0,
            None => match count.checked_sub(1) {
                Some(last) => last,
                None => return,
            },
        };
        let tab = self.row_tab(order[next]);
        if tab == self.selected {
            return;
        }
        if self.walked.is_none() {
            self.browser.watch_control(cx);
        }
        let start = self.selected;
        let keyboard = matches!(from, "page" | "ui");
        self.walked = Some(tab);
        self.select(tab, cx);
        let delay = cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(DELAY).await;
            let control = keyboard || cx.update(control_down);
            shell
                .update(cx, |shell, cx| match control {
                    true => shell.show_switcher(cx),
                    false => shell.control_released(cx),
                })
                .ok();
        });
        let owner = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, _, cx| {
            if event.keystroke.key == "escape"
                && owner
                    .update(cx, |shell, cx| shell.cancel_walk(cx))
                    .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
        self.held = Some(Held {
            escape: Some(escape),
            start,
            rows: order,
            at: next,
            shown: false,
            preview,
            _delay: Some(delay),
        });
    }

    pub fn control_released(&mut self, cx: &mut Context<Self>) {
        if self.held.as_ref().is_some_and(|held| held.shown) {
            cx.spawn(async move |shell, cx| {
                shell.update(cx, |shell, cx| shell.let_go(cx)).ok();
            })
            .detach();
            return;
        }
        self.held = None;
        if let Some(walked) = self.walked.take().filter(|tab| self.tabs.contains_key(tab)) {
            self.shown(walked, cx);
        }
        if self.tab_asked() == self.selected {
            self.shown(self.selected, cx);
        }
    }

    pub fn cancel_walk(&mut self, cx: &mut Context<Self>) -> bool {
        if self.held.is_none() {
            return false;
        }
        self.heard(Heard::Stay, cx);
        true
    }

    pub(super) fn refresh_walk(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.held.as_ref() else {
            return;
        };
        let visible = self.sidebar_rows();
        if held.rows.iter().all(|row| visible.contains(row)) {
            return;
        }
        let Some(held) = self.held.as_mut() else {
            return;
        };
        let at = held.at;
        let mut next = held.rows[..at]
            .iter()
            .filter(|row| visible.contains(row))
            .count();
        held.rows.retain(|row| visible.contains(row));
        if held.rows.len() < 2 {
            return self.end_walk(None, cx);
        }
        next = next.min(held.rows.len() - 1);
        held.at = next;
        if held.shown {
            held.shown = false;
            self.show_switcher(cx);
        }
    }

    fn show_switcher(&mut self, cx: &mut Context<Self>) {
        let Some(held) = &mut self.held else {
            return;
        };
        held._delay = None;
        if !held.preview || held.shown {
            return;
        }
        let (rows, at) = (held.rows.clone(), held.at);
        let open: Vec<usize> = (0..rows.len())
            .filter(|&each| self.tabs.contains_key(&self.row_tab(rows[each])))
            .collect();
        let Some(selected) = open
            .iter()
            .position(|&each| each >= at)
            .or(open.len().checked_sub(1))
        else {
            return self.end_walk(None, cx);
        };
        let rows: Vec<u64> = open.iter().map(|&each| rows[each]).collect();
        let items = rows.iter().map(|&row| self.switcher_item(row)).collect();
        if let Some(held) = &mut self.held {
            held.escape = None;
            (held.rows, held.at, held.shown) = (rows, selected, true);
        }
        let shell = cx.weak_entity();
        let heard = Rc::new(move |heard: Heard, cx: &mut App| {
            let shell = shell.clone();
            cx.defer(move |cx| {
                shell.update(cx, |shell, cx| shell.heard(heard, cx)).ok();
            });
        });
        let show = Show {
            window: self.browser.window(),
            viewport: self.viewport,
            items,
            selected,
            heard,
        };
        self.browser.tab_switcher(Ask::Show(show), cx);
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        let Some(held) = &mut self.held else {
            return;
        };
        match heard {
            Heard::Step(forward) => {
                held.at = step(held.at, forward, held.rows.len());
                let at = held.at;
                self.browser.tab_switcher(Ask::Select(at), cx);
            }
            Heard::Chose(at) => {
                let row = held.rows.get(at).copied();
                log!("browser: tab switcher chose {}", row.unwrap_or_default());
                let tab = row.map(|row| self.row_tab(row));
                self.end_walk(tab, cx);
            }
            Heard::Stay => {
                let start = held.start;
                let start = self.picked().unwrap_or(start);
                log!("browser: tab switcher stays on {start}");
                self.end_walk(Some(start), cx);
            }
            Heard::LetGo => self.let_go(cx),
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(held) = &self.held else {
            return;
        };
        let tab = self
            .picked()
            .or_else(|| held.rows.get(held.at).map(|&row| self.row_tab(row)));
        self.end_walk(tab, cx);
    }

    fn picked(&self) -> Option<u64> {
        let asked = self.tab_asked();
        (Some(asked) != self.walked).then_some(asked)
    }

    fn end_walk(&mut self, to: Option<u64>, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        if held.shown {
            self.browser.tab_switcher(Ask::Close, cx);
        }
        self.walked = None;
        let asked = self.tab_asked();
        let to = to
            .filter(|tab| self.tabs.contains_key(tab))
            .unwrap_or(asked);
        if to != asked {
            self.select(to, cx);
        } else if to == self.selected {
            self.shown(to, cx);
        }
    }

    fn switcher_item(&self, row: u64) -> Item {
        let tab = self.row_tab(row);
        let panes = self.panes(row);
        let icon_of = |tab: u64| match self.tabs.get(&tab) {
            Some(each) if has_icon(&each.page.icon) => Icon::Emoji(each.page.icon.clone()),
            each => match each.and_then(|each| each.favicon.clone()) {
                Some(plain) => {
                    let dark = tile_theme::ink_copy(&plain, Tone::Dark);
                    let light = tile_theme::ink_copy(&plain, Tone::Light);
                    match dark.is_none() && light.is_none() {
                        true => Icon::Favicon(Some(plain)),
                        false => Icon::Inked { plain, dark, light },
                    }
                }
                None => Icon::Favicon(None),
            },
        };
        let sleeping = panes.iter().all(|&pane| self.page(pane).unloaded);
        let speaker = (panes.iter().map(|&pane| self.page(pane)))
            .find(|page| page.audible || page.muted)
            .map(|page| speaker_glyph(page.muted));
        if panes.len() < 2 {
            return Item {
                tab,
                title: self.title(tab),
                host: host(&self.page(tab).url).to_string().into(),
                icon: icon_of(tab),
                glyph: None,
                sleeping,
                speaker,
            };
        }
        let split = self.split(row).or_else(|| self.favorite_split(row));
        let (name, icon) = split.map_or_else(Default::default, |split| {
            (split.name.clone(), split.icon.clone())
        });
        let title = match name.is_empty() {
            true => (panes.iter().map(|&pane| self.title(pane)))
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
            false => name,
        };
        let glyph = match self.stacked(row) {
            true => "icons/rows-2.svg",
            false => "icons/columns-2.svg",
        };
        Item {
            tab,
            title,
            host: Default::default(),
            icon: Icon::Emoji(icon.clone()),
            glyph: (!has_icon(&icon)).then_some(glyph),
            sleeping,
            speaker,
        }
    }
}

fn step(at: usize, forward: bool, count: usize) -> usize {
    match forward {
        true => (at + 1) % count,
        false => (at + count - 1) % count,
    }
}
