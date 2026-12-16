use super::*;
use crate::tokens::{desktop as type_size, text};
use crate::woven2_settings::panels::{field, line, note, title};
use gpui::rgba;
use std::sync::Arc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) const MAX_TEXT: usize = 64 * 1024;
const MAX_MESSAGES: usize = 100;
pub(super) const STALE: &str =
    "The message’s page changed. Remove the message and attach it again.";
const CHANGED: &str = "The page or message changed. Select the message again.";
const NOTHING: &str = "Select one message or thread on the page first.";
const PROTECTED: &str =
    "Messages on this page can’t be attached. It may be protected or still loading.";
const UNAVAILABLE: &str = "Open Ask on a page to attach a message.";
const LARGE: &str = "This selection exceeds 64 KB. Select one message or thread.";
const LAYOUT: &str =
    "Couldn’t find one message in this selection. The site’s layout may have changed.";
const SEVERAL: &str = "This selection spans several conversations. Select one message or thread.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Shape {
    pub messages: usize,
    pub sender: Option<String>,
    pub subject: Option<String>,
}
impl Shape {
    fn summary(&self) -> String {
        let mut out = if self.messages > 1 {
            format!("Thread · {} messages", self.messages)
        } else {
            "Message".to_owned()
        };
        if let Some(from) = &self.sender {
            out.push_str(" · From ");
            out.push_str(from);
        }
        if let Some(subject) = &self.subject {
            out.push_str(" · ");
            out.push_str(subject);
        }
        out
    }
}

fn header(line: &str) -> Option<(&'static str, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = match name.trim().to_ascii_lowercase().as_str() {
        "from" | "sender" => "from",
        "subject" => "subject",
        "to" | "cc" | "bcc" | "date" | "sent" | "reply-to" => "other",
        _ => return None,
    };
    let value = value.trim();
    (!value.is_empty()).then_some((name, value))
}

fn topic(subject: &str) -> String {
    let mut rest = subject.trim();
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(cut) = ["re:", "fw:", "fwd:", "aw:"]
            .iter()
            .find(|p| lower.starts_with(**p))
        else {
            break;
        };
        rest = rest[cut.len()..].trim_start();
    }
    rest.to_lowercase()
}

pub(super) fn recognize(text: &str) -> Result<Shape, &'static str> {
    let mut messages = 0;
    let mut sender = None;
    let mut subject = None;
    let mut topics = Vec::<String>::new();
    let mut body = false;
    for row in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match header(row) {
            Some(("from", value)) => {
                messages += 1;
                sender.get_or_insert_with(|| value.to_owned());
            }
            Some(("subject", value)) => {
                let key = topic(value);
                if !key.is_empty() && !topics.contains(&key) {
                    topics.push(key);
                }
                subject.get_or_insert_with(|| value.to_owned());
            }
            Some(_) => {}
            None => body = true,
        }
    }
    if topics.len() > 1 || messages > MAX_MESSAGES || (messages > 1 && topics.is_empty()) {
        return Err(SEVERAL);
    }
    if messages == 0 || !body {
        return Err(LAYOUT);
    }
    Ok(Shape {
        messages,
        sender,
        subject,
    })
}

pub(in crate::shell) fn screen(text: &str) -> Result<(), &'static str> {
    if text.trim().is_empty() {
        return Err(NOTHING);
    }
    if text.len() > MAX_TEXT {
        return Err(LARGE);
    }
    if text.contains('\0') {
        return Err("This selection isn’t plain text.");
    }
    agents::check_shared_text(text)
}

pub(super) fn same_page(a: &Reference, b: &Reference) -> bool {
    a.tab == b.tab && a.revision == b.revision && a.site == b.site
}

pub(crate) struct Capture {
    profile: u64,
    space: u64,
    page: Reference,
    text: Option<String>,
}

pub(super) enum Offer {
    Paste {
        page: Reference,
        input: Entity<TextInput>,
        error: Option<&'static str>,
    },
    Review(Review),
}

pub(super) struct Review {
    page: Reference,
    text: Arc<str>,
    shape: Result<Shape, &'static str>,
    pasted: bool,
}

impl Review {
    fn new(page: Reference, text: String, pasted: bool) -> Self {
        let shape = recognize(&text);
        Self {
            page,
            text: text.into(),
            shape,
            pasted,
        }
    }
}

pub(super) struct Message {
    pub page: Reference,
    pub text: Arc<str>,
    shape: Option<Shape>,
    pasted: bool,
}
impl Message {
    pub fn kind(&self) -> &'static str {
        match (&self.shape, self.pasted) {
            (Some(s), true) if s.messages > 1 => "Pasted thread",
            (Some(_), true) => "Pasted message",
            (None, true) => "Pasted text",
            (Some(s), false) if s.messages > 1 => "Thread",
            (Some(_), false) => "Message",
            (None, false) => "Selected text",
        }
    }
    pub fn label(&self) -> String {
        format!("{} · {}", self.kind(), self.page.site)
    }
}

impl Shell {
    pub(super) fn message_page(&self, tab: u64, cx: &App) -> Result<Reference, &'static str> {
        if self.private || tab == 0 || !self.browser.space_agent(self.space).is_empty() {
            return Err(UNAVAILABLE);
        }
        let page = self.reference(tab).ok_or(PROTECTED)?;
        let url = &self.tabs.get(&tab).ok_or(PROTECTED)?.page.url;
        let agents = agents::global(cx).ok_or(UNAVAILABLE)?;
        let agents = agents.read(cx);
        if !agents.allows_selection(tab, self.space, url, &self.browser.pinned_url(tab)) {
            return Err(PROTECTED);
        }
        if !agents.threads() {
            return Err("Turn on tasks in Settings to use Ask.");
        }
        Ok(page)
    }

    pub(crate) fn message_capture(
        &self,
        selected: Option<&str>,
        cx: &App,
    ) -> Result<Capture, &'static str> {
        let profile = self.ask_profile().ok_or(UNAVAILABLE)?;
        let page = self.message_page(self.selected, cx)?;
        if let Some(text) = selected {
            screen(text)?;
        } else if !super::super::keys::OFF_THE_MAC {
            return Err(NOTHING);
        }
        Ok(Capture {
            profile,
            space: self.space,
            page,
            text: selected.map(str::to_owned),
        })
    }

    pub(crate) fn ask_about_message(
        &mut self,
        capture: Capture,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.desktop.ask.controlling() {
            return Err("Finish the current step in Ask first.");
        }
        if self.selected != capture.page.tab
            || self.space != capture.space
            || self.ask_profile() != Some(capture.profile)
            || !same_page(&self.message_page(capture.page.tab, cx)?, &capture.page)
        {
            return Err(CHANGED);
        }
        if let Some(text) = &capture.text {
            screen(text)?;
        }
        let scope = self.ask_scope(true, cx).ok_or(UNAVAILABLE)?;
        if self.desktop.ask.open != Some(scope) {
            self.open_page_ask(cx);
        }
        if self.desktop.ask.open != Some(scope) {
            return Err(UNAVAILABLE);
        }
        let editor = self
            .desktop
            .ask
            .drafts
            .get(&scope)
            .cloned()
            .ok_or(UNAVAILABLE)?;
        editor.update(cx, |editor, cx| {
            editor.offer_message(capture.page, capture.text, cx)
        })
    }
}

impl Composer {
    fn offer_message(
        &mut self,
        page: Reference,
        text: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if self.sending
            || !self.active
            || self.private()
            || matches!(self.scope.origin,Origin::Tab(tab) if tab!=page.tab)
        {
            return Err(CHANGED);
        }
        self.pages.retain(|p| p.tab != page.tab);
        self.invalidate();
        self.offer = Some(match text {
            Some(text) => Offer::Review(Review::new(page, text, false)),
            None => Offer::Paste {
                page,
                input: cx.new(|cx| {
                    TextInput::new("Paste one message or thread here", cx)
                        .spoken("Message to review")
                        .multi_line(5)
                }),
                error: None,
            },
        });
        self.menu = None;
        self.toggle(Menu::Offer, cx);
        Ok(())
    }

    fn message_current(&self, page: &Reference, cx: &App) -> Result<(), &'static str> {
        let owner = self.owner.upgrade().ok_or(CHANGED)?;
        let shell = owner.read(cx);
        if !self.active
            || shell.ask_profile() != Some(self.scope.profile)
            || shell.selected != page.tab
        {
            return Err(CHANGED);
        }
        if !same_page(&shell.message_page(page.tab, cx)?, page) {
            return Err(CHANGED);
        }
        Ok(())
    }

    pub(super) fn message_input(&self) -> Option<&Entity<TextInput>> {
        if let Some(Offer::Paste { input, .. }) = &self.offer {
            Some(input)
        } else {
            None
        }
    }

    fn review_paste(&mut self, cx: &mut Context<Self>) {
        let Some(Offer::Paste { page, input, .. }) = &self.offer else {
            return;
        };
        if self.sending || input.read(cx).composing() {
            return;
        }
        let text = input.read(cx).text();
        match self.message_current(page, cx).and_then(|_| screen(text)) {
            Ok(()) => {
                self.offer = Some(Offer::Review(Review::new(
                    page.clone(),
                    text.to_owned(),
                    true,
                )))
            }
            Err(why) => {
                if let Some(Offer::Paste { error, .. }) = &mut self.offer {
                    *error = Some(why);
                }
            }
        }
        cx.notify();
    }

    fn accept_message(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        let Some(Offer::Review(offer)) = self.offer.take() else {
            return;
        };
        self.menu = None;
        self.focus = true;
        let shape = match (offer.shape, manual) {
            (Ok(shape), false) => Some(shape),
            (Err(LAYOUT), true) => None,
            (Err(why), _) => {
                self.notice = Some(why.into());
                cx.notify();
                return;
            }
            (Ok(_), true) => {
                self.notice = Some(CHANGED.into());
                cx.notify();
                return;
            }
        };
        if let Err(why) = screen(&offer.text).and_then(|()| self.message_current(&offer.page, cx)) {
            self.notice = Some(why.into());
            cx.notify();
            return;
        }
        self.message = Some(Message {
            page: offer.page,
            text: offer.text,
            shape,
            pasted: offer.pasted,
        });
        self.notice = None;
        self.invalidate();
        cx.notify();
    }

    pub(super) fn message_ready(&self, shell: &Shell, cx: &App) -> Result<(), &'static str> {
        let Some(message) = &self.message else {
            return Ok(());
        };
        if self.pages.iter().any(|p| p.tab == message.page.tab) {
            return Err("Remove the whole page before sharing the selected message.");
        }
        let now = shell
            .message_page(message.page.tab, cx)
            .map_err(|_| STALE)?;
        if !same_page(&now, &message.page) {
            return Err(STALE);
        }
        screen(&message.text)
    }

    pub(super) fn message_material(&self) -> Option<serde_json::Value> {
        let m = self.message.as_ref()?;
        Some(serde_json::json!({"message":m.kind(),"site":m.page.site,"text":m.text.as_ref()}))
    }

    pub(super) fn offer_view(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        if let Some(Offer::Paste { page, input, error }) = &self.offer {
            let current = self.message_current(page, cx);
            return div().flex().flex_none().flex_col().gap(px(8.))
                .child(title("Ask about a copied message"))
                .child(note(t,format!("Paste one message from {}. Include From and Subject if available. Only the text you review and the site name will be attached.",page.site)))
                .child(field(t,"ask-message-paste","Message to review",input))
                .when_some(current.err().or(*error),|el,why|el.child(note(t,why)))
                .child(line().justify_end()
                    .child(button("ask-message-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Offer,cx))))
                    .child(button("ask-message-review",t,"Review",Weight::Quiet).disabled(current.is_err())
                        .on_press(cx.listener(|me,_,_,cx|me.review_paste(cx)))))
                .into_any_element();
        }
        let Some(Offer::Review(offer)) = &self.offer else {
            return note(t, CHANGED).into_any_element();
        };
        let current = self.message_current(&offer.page, cx);
        let heading = match &offer.shape {
            Ok(s) if s.messages > 1 => "Attach this thread?",
            Ok(_) => "Attach this message?",
            Err(LAYOUT) => "No message found",
            Err(_) => "Can’t attach this selection",
        };
        let detail = match &offer.shape {
            Ok(shape) => shape.summary(),
            Err(why) => (*why).to_owned(),
        };
        let attach = match &offer.shape {
            Ok(s) => Some((
                false,
                if s.messages > 1 {
                    "Attach thread"
                } else {
                    "Attach message"
                },
            )),
            Err(LAYOUT) => Some((
                true,
                if offer.pasted {
                    "Attach pasted text"
                } else {
                    "Attach exact selection"
                },
            )),
            Err(_) => None,
        };
        div().flex().flex_none().flex_col().gap(px(8.))
            .child(line().child(title(heading)))
            .child(note(t,format!("{} · {}",offer.page.site,offer.page.title)))
            .child(note(t,detail))
            .child(div().id("ask-message-text").max_h(px(200.)).overflow_y_scroll().p(px(8.))
                .rounded(px(crate::tokens::radius::CONTROL)).bg(rgba(t.fill))
                .text_size(px(text::BODY)).line_height(px(type_size::BODY_LINE)).child(offer.text.to_string()))
            .child(note(t,if offer.pasted {
                "Only the pasted text and site name will be attached. Review them before sending."
            } else {
                "This replaces the whole page with the selected text and site name. You can review attachments before sending."
            }))
            .when(self.message.is_some(),|el|el.child(note(t,"This replaces the message already attached.")))
            .when_some(current.err(),|el,why|el.child(note(t,why)))
            .child(line().justify_end()
                .child(button("ask-message-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Offer,cx))))
                .when_some(attach,|el,(manual,label)|el.child(button("ask-message-attach",t,label,Weight::Quiet)
                    .disabled(current.is_err()).on_press(cx.listener(move|me,_,_,cx|me.accept_message(manual,cx))))))
            .into_any_element()
    }

    pub(super) fn message_view(&self, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(message) = &self.message else {
            return note(t, "The message was removed.").into_any_element();
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .child(
                line().child(title(message.label())).child(
                    button("ask-message-done", t, "Done", Weight::Quiet)
                        .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Message, cx))),
                ),
            )
            .when_some(message.shape.as_ref(), |el, shape| {
                el.child(note(t, shape.summary()))
            })
            .child(
                div()
                    .id("ask-message-text")
                    .max_h(px(164.))
                    .overflow_y_scroll()
                    .text_size(px(text::BODY))
                    .line_height(px(type_size::BODY_LINE))
                    .child(message.text.to_string()),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMAIL: &str = "Quarterly fixture review\nFrom: Ada Example <ada@example.test>\nTo: team@example.test\nDate: Mon, 7 Dec 2026 09:14\nSubject: Fixture review notes\n\nHi team,\nThe fixture builds pass. Can we ship Thursday?\nAda";
    const THREAD: &str = "Subject: Lunch plan\nFrom: Ada <ada@example.test>\nNoon works?\nFrom: Bo <bo@example.test>\nSubject: Re: Lunch plan\nYes, see you there.\nFrom: Ada <ada@example.test>\nSubject: RE: Fwd: lunch plan\nGreat.";
    const INBOX: &str = "From: Ada\nSubject: Fixture review notes\nThe fixture builds pass\nFrom: Bo\nSubject: Invoice 42\nPlease find attached\nFrom: Cy\nSubject: Weekend\nAre you free";

    #[test]
    fn one_email_is_recognized_with_its_sender_and_subject() {
        let shape = recognize(EMAIL).unwrap();
        assert_eq!(
            shape,
            Shape {
                messages: 1,
                sender: Some("Ada Example <ada@example.test>".into()),
                subject: Some("Fixture review notes".into())
            }
        );
        assert!(screen(EMAIL).is_ok());
    }

    #[test]
    fn replies_with_one_subject_are_one_thread() {
        let shape = recognize(THREAD).unwrap();
        assert_eq!(shape.messages, 3);
        assert_eq!(shape.subject.as_deref(), Some("Lunch plan"));
        assert!(shape.summary().starts_with("Thread · 3 messages"));
    }

    #[test]
    fn a_mailbox_list_is_never_one_message() {
        assert_eq!(recognize(INBOX), Err(SEVERAL));
        let many = "From: a\nhello\n".repeat(MAX_MESSAGES + 1);
        assert_eq!(recognize(&many), Err(SEVERAL));
    }

    #[test]
    fn a_changed_layout_fails_instead_of_guessing() {
        for text in [
            "Ada Example · 9:14 AM\nThe fixture builds pass.",
            "Hello world",
            "From: Ada\nSubject: Only headers",
            "From:\nbody",
        ] {
            assert_eq!(recognize(text), Err(LAYOUT), "{text}");
        }
    }

    #[test]
    fn secrets_in_a_message_are_refused() {
        for text in [
            "From: Bank\nYour verification code is 482913.",
            "From: Bank\nYour verification code is 482 913.",
            "From: Site\nYour one-time code\n77-31-09",
            "From: Site\nYour login code\n５７９\u{202f}３１６",
            "From: Site\nYour one-time\npasscode\n 7731 09",
            "From: IT\nTemporary password: Hunter2!",
            "From: Shop\nCard 4111 1111 1111 1111 was charged",
            "From: App\nSign in: https://app.test/login?user=a&token=abc123",
            "From: Ops\nkey ghp_0123456789abcdefghijABCD",
            "-----BEGIN OPENSSH PRIVATE KEY-----\nabc",
        ] {
            assert!(screen(text).is_err(), "{text}");
        }
    }

    #[test]
    fn ordinary_numbers_and_links_still_pass() {
        for text in [
            "From: Ada\nOrder 1234 ships on 2026-12-09. Call +1 555 0100.",
            "From: Ada\nSee https://docs.test/guide?page=2&lang=en for details.",
            "From: Ada\nInvoice 4111 1111 1111 1112 is not a card.",
        ] {
            assert!(screen(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn empty_and_oversized_selections_are_refused() {
        assert_eq!(screen("  \n"), Err(NOTHING));
        assert_eq!(screen(&"a".repeat(MAX_TEXT + 1)), Err(LARGE));
        assert!(screen(&"a".repeat(MAX_TEXT)).is_ok());
    }

    #[test]
    fn a_message_goes_stale_when_its_page_moves_on() {
        let page = Reference {
            tab: 7,
            revision: 3,
            site: "mail.example.test".into(),
            title: "Inbox".into(),
        };
        let retitled = Reference {
            title: "Inbox (2)".into(),
            ..page.clone()
        };
        assert!(same_page(&page, &retitled));
        assert!(!same_page(
            &page,
            &Reference {
                revision: 4,
                ..page.clone()
            }
        ));
        assert!(!same_page(
            &page,
            &Reference {
                tab: 8,
                ..page.clone()
            }
        ));
        assert!(!same_page(
            &page,
            &Reference {
                site: "other.test".into(),
                ..page.clone()
            }
        ));
    }
}
