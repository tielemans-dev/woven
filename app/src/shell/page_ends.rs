use std::time::Duration;
use std::time::Instant;

use gpui::Context;

use super::Shell;

const SAME_PRESS: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct PageEnds {
    pub(super) entered: Option<(Instant, u64)>,
}

impl Shell {
    pub fn tab_focus_leaving(&mut self, tab: u64, reverse: bool, cx: &mut Context<Self>) -> bool {
        if self.question_takes_focus_from(tab, reverse, cx) {
            return true;
        }
        if !self.ring_reaches(tab) {
            log!("browser: tab {tab} focus left its page with no row to ring");
            return false;
        }
        self.take_keyboard(cx);
        let entered = self.page_ends.entered.take();
        let row = match entered.filter(|(at, _)| at.elapsed() < SAME_PRESS) {
            Some((_, row)) => {
                log!("browser: tab {tab} has nothing to focus");
                row
            }
            None => self.row_of(tab),
        };
        self.key_row_or_first(row, cx);
        true
    }

    pub fn key_tab(&mut self, reverse: bool, cx: &mut Context<Self>) {
        if self.keyed.is_none() {
            return cx.propagate();
        }
        self.enter_page(reverse, cx)
    }

    fn ring_reaches(&self, tab: u64) -> bool {
        let asked = self.tab_asked();
        let shown = tab == asked
            || self
                .split_of(asked)
                .is_some_and(|(tabs, _)| tabs.contains(&tab));
        let room = !self.sidebar_hidden
            && !self.page_fullscreen
            && self.little().is_none()
            && self.library.is_none();
        shown && room
    }

    fn enter_page(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let row = self.keyed.unwrap_or_else(|| self.row_of(self.selected));
        self.page_ends.entered = Some((Instant::now(), row));
        self.leave_keys("tab", cx);
        log!(
            "browser: ring gave the page its {} control",
            if reverse { "last" } else { "first" }
        );
        self.browser.focus_page_end(reverse, cx);
        cx.notify();
    }

    fn key_row_or_first(&mut self, row: u64, cx: &mut Context<Self>) {
        let rows = self.key_rows();
        let row = Some(row).filter(|row| rows.contains(row));
        if let Some(row) = row.or_else(|| rows.first().copied()) {
            self.key_row(row, cx);
        }
    }
}
