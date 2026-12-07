use std::fmt;

use gpui::{App, Bounds, Context, Pixels, SharedString, Window};

use super::Shell;

#[derive(Clone, PartialEq, Debug)]
pub struct PageDialog {
    pub id: u64,
    pub kind: DialogKind,
    pub title: SharedString,
    pub message: SharedString,
    pub text: SharedString,
    pub accept: SharedString,
    pub cancel: SharedString,
    pub check: SharedString,
    pub username: SharedString,
    pub password: SharedString,
    pub filled: Option<SavedSignIn>,
}

#[derive(Clone, PartialEq, Default)]
pub struct SavedSignIn {
    pub username: SharedString,
    pub password: SharedString,
}

impl fmt::Debug for SavedSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "saved sign-in")
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    Leave,
    SignIn,
    OpenApp,
}

pub struct PageReply {
    pub accept: bool,
    pub text: String,
    pub password: String,
    pub checked: bool,
}

impl fmt::Debug for PageReply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let answer = if self.accept { "accept" } else { "cancel" };
        write!(f, "{answer}")?;
        if self.checked {
            write!(f, ", checked")?;
        }
        Ok(())
    }
}

pub type ShownPageDialog = (u64, PageDialog, (Bounds<Pixels>, f32), bool);

impl Shell {
    pub fn set_page_dialog(
        &mut self,
        tab: u64,
        dialog: Option<PageDialog>,
        cx: &mut Context<Self>,
    ) {
        match dialog {
            Some(dialog) => self.page_dialogs.insert(tab, dialog),
            None => self.page_dialogs.remove(&tab),
        };
        self.note_waits(tab, cx);
        cx.notify();
    }

    pub fn fill_page_dialog(
        &mut self,
        tab: u64,
        id: u64,
        username: SharedString,
        password: SharedString,
    ) {
        if let Some(dialog) = self.page_dialogs.get_mut(&tab)
            && dialog.id == id
            && dialog.kind == DialogKind::SignIn
        {
            dialog.filled = Some(SavedSignIn { username, password });
        }
    }

    pub fn answer_page_dialog(
        &mut self,
        tab: u64,
        id: u64,
        reply: PageReply,
        cx: &mut Context<Self>,
    ) {
        if self
            .page_dialogs
            .get(&tab)
            .is_none_or(|dialog| dialog.id != id)
        {
            return;
        }
        let stayed = self
            .page_dialogs
            .remove(&tab)
            .is_some_and(|dialog| dialog.kind == DialogKind::Leave && !reply.accept);
        self.note_waits(tab, cx);
        self.page_dialog_shown = Some(None);
        self.page_dialog_up = None;
        log!("browser: page {tab} dialog answered {reply:?}");
        crate::agents::page_dialog_answered(tab, reply.accept, cx);
        if stayed {
            crate::updates::restart_stopped(cx);
        }
        self.browser.answer_page_dialog(tab, id, reply, cx);
        cx.notify();
    }

    pub(super) fn page_dialog_settled(&self) -> bool {
        self.page_dialogs.is_empty()
            && self.page_dialog_shown == Some(None)
            && self.page_dialog_up.is_none()
            && self.page_dialog_waits.is_none()
    }

    pub(super) fn show_page_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != 0
            && !self.tab_open(self.selected)
            && self.page_dialog_up.is_some_and(|(tab, id)| {
                self.tab_open(tab) && self.page_dialogs.get(&tab).is_some_and(|d| d.id == id)
            })
        {
            return;
        }
        let panes = self.panes(self.selected);
        let shown: Vec<u64> = std::iter::once(self.selected)
            .chain(panes.into_iter().filter(|&tab| tab != self.selected))
            .collect();
        let asked = shown.into_iter().find_map(|tab| {
            let dialog = self.page_dialogs.get(&tab)?;
            (!self.page(tab).system_engine).then_some((tab, dialog))
        });
        let asked = asked.or_else(|| self.little_sent_asks());
        let asked = asked.map(|(tab, dialog)| (tab, dialog.clone()));
        let waits = asked.as_ref().is_some_and(|(tab, dialog)| {
            dialog.kind != DialogKind::Leave
                && self.page_dialog_up != Some((*tab, dialog.id))
                && self.typing(window, cx)
        });
        let waiting = asked
            .as_ref()
            .filter(|_| waits)
            .map(|(tab, dialog)| (*tab, dialog.id));
        if waiting.is_some() && waiting != self.page_dialog_waits {
            let (tab, id) = waiting.unwrap_or_default();
            log!("browser: page {tab} dialog {id} waits for the field");
        }
        self.page_dialog_waits = waiting;
        let asked = asked.filter(|_| !waits);
        let wanted = match (asked, self.page_laid) {
            (Some((tab, dialog)), Some(laid)) => Some((
                tab,
                dialog,
                self.pane_laid(tab, laid),
                self.dialog_rests(tab),
            )),
            _ => None,
        };
        self.page_dialog_up = wanted.as_ref().map(|(tab, dialog, _, _)| (*tab, dialog.id));
        let key = wanted
            .as_ref()
            .map(|(tab, dialog, over, rests)| (*tab, dialog.id, *over, *rests));
        if self.page_dialog_shown == Some(key) {
            return;
        }
        self.page_dialog_shown = Some(key);
        self.browser.show_page_dialog(wanted, cx);
    }

    fn dialog_rests(&self, tab: u64) -> bool {
        tab != self.selected && self.panes(self.selected).contains(&tab)
    }

    pub fn focus_dialog_pane(&mut self, tab: u64, cx: &mut Context<Self>) {
        if self.dialog_rests(tab) {
            self.select(tab, cx);
        }
    }

    fn pane_laid(&self, tab: u64, laid: (Bounds<Pixels>, f32)) -> (Bounds<Pixels>, f32) {
        let panes = self.panes(self.selected);
        let Some(index) = panes.iter().position(|&pane| pane == tab) else {
            return laid;
        };
        if panes.len() < 2 {
            return laid;
        }
        let (stacked, shares) = (self.stacked(self.selected), self.shares(self.selected));
        (
            super::panes::pane_frames(laid.0, panes.len(), stacked, &shares)[index],
            laid.1,
        )
    }

    pub fn field_let_go(&mut self, cx: &mut Context<Self>) {
        if self.page_dialog_waits.is_some() {
            cx.notify();
        }
    }

    pub fn find_closed(&mut self, cx: &mut Context<Self>) {
        self.browser.focus_page(cx);
        self.field_let_go(cx);
    }

    pub(super) fn page_took_keyboard(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.page_keyboard = Some(window.focused(cx).map(|focused| focused.downgrade()));
        self.field_let_go(cx);
    }

    pub(crate) fn take_keyboard(&mut self, cx: &mut App) {
        self.page_keyboard = None;
        self.browser.focus_ui(cx);
    }

    pub(super) fn hold_keyboard_for_page(&mut self, cx: &mut App) {
        self.page_keyboard = None;
        self.browser.hold_keyboard_for_page(cx);
    }

    pub(super) fn page_has_keyboard(&self, window: &Window, cx: &App) -> bool {
        if let Some(page) = self.browser.page_has_keyboard(cx) {
            return page;
        }
        self.page_keyboard
            .as_ref()
            .is_some_and(|then| match (then, window.focused(cx)) {
                (Some(then), Some(now)) => *then == now,
                (None, None) => true,
                _ => false,
            })
    }

    fn typing(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        (crate::text_input::typing_in(window, cx) && !self.page_has_keyboard(window, cx))
            || self.browser.command_bar_open(cx)
            || self.browser.field_window_typing(cx)
    }
}

#[cfg(test)]
mod tests;
