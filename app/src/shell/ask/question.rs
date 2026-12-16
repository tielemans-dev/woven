use super::*;
use crate::{
    agents::task::Clarification,
    woven2_settings::panels::{field, fill, line, note, panel, title},
};
use gpui::{KeyDownEvent, Window};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Response {
    prompt: Clarification,
    input: Entity<TextInput>,
    error: Option<&'static str>,
}

impl Composer {
    fn prompt(&self, cx: &App) -> Option<Clarification> {
        if self.private() || !self.active {
            return None;
        }
        agents::global(cx)?
            .read(cx)
            .clarification(self.agent.as_ref()?, self.space(cx)?)
    }
    pub(super) fn check_question(&mut self, cx: &mut Context<Self>) {
        if self.response.is_some()
            && self.response.as_ref().map(|r| &r.prompt) != self.prompt(cx).as_ref()
        {
            self.response = None;
            if self.menu == Some(Menu::Question) {
                self.menu = None;
                self.focus = true;
            }
        }
    }
    pub(super) fn reveal_question(
        &mut self,
        number: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(prompt) = self.prompt(cx).filter(|p| p.number == number) else {
            return;
        };
        if self.sending || self.input.read(cx).composing() {
            return;
        }
        if self.response.as_ref().is_none_or(|r| r.prompt != prompt) {
            let input = cx.new(|cx| {
                TextInput::new("Type an answer…", cx)
                    .spoken("Reply to task question")
                    .multi_line(3)
                    .with_history()
            });
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            self.response = Some(Response {
                input,
                prompt,
                error: None,
            });
        }
        self.menu = Some(Menu::Question);
        self.mention = None;
        self.notice = None;
        self.focus = false;
        if let Some(r) = &self.response {
            window.focus(&r.input.focus_handle(cx), cx);
        }
        cx.notify();
    }
    fn choose_answer(
        &mut self,
        number: u64,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(r) = self.response.as_mut().filter(|r| r.prompt.number == number) else {
            return;
        };
        if r.input.read(cx).composing() {
            return;
        }
        if let Some(text) = r.prompt.answers.get(index) {
            r.error = None;
            fill(&r.input, text, window, cx);
            window.focus(&r.input.focus_handle(cx), cx);
            cx.notify();
        }
    }
    fn close_question(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.focus = true;
        cx.notify();
    }
    fn answer_question(&mut self, number: u64, skip: bool, cx: &mut Context<Self>) {
        let Some((id, space)) = self.agent.clone().zip(self.space(cx)) else {
            return;
        };
        let Some(r) = self.response.as_ref().filter(|r| r.prompt.number == number) else {
            return;
        };
        if !self.active
            || self.menu != Some(Menu::Question)
            || r.input.read(cx).composing()
            || self.sending
        {
            return;
        }
        let text = (!skip).then(|| r.input.read(cx).text().to_string());
        let Some(a) = agents::global(cx) else {
            return;
        };
        match a.update(cx, |v, cx| {
            v.reply_to_question(&id, space, number, text.as_deref(), cx)
        }) {
            Ok(()) => {
                self.response = None;
                self.close_question(cx);
            }
            Err(why) => {
                if let Some(r) = &mut self.response {
                    r.error = Some(why);
                }
                cx.notify();
            }
        }
    }
    pub(super) fn question_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(r) = &self.response else {
            return;
        };
        if r.input.read(cx).composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.close_question(cx),
            "enter" if !event.keystroke.modifiers.shift => {
                self.answer_question(r.prompt.number, false, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }
    pub(super) fn question_bar(&self, t: &'static Theme, cx: &Context<Self>) -> Option<AnyElement> {
        if self.menu.is_some() {
            return None;
        }
        let prompt = self.prompt(cx)?;
        let number = prompt.number;
        Some(
            line()
                .w_full()
                .max_w(px(730.))
                .child(title(prompt.question))
                .child(
                    button("ask-question", t, "Answer…", Weight::Quiet)
                        .disabled(self.sending)
                        .on_press(cx.listener(move |v, _, w, cx| v.reveal_question(number, w, cx))),
                )
                .into_any_element(),
        )
    }
    pub(super) fn question_view(
        &self,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let r = self.response.as_ref()?;
        let number = r.prompt.number;
        let mut card = panel(t)
            .child(
                line().child(title("Task question")).child(
                    button("question-back", t, "Back to draft", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.close_question(cx))),
                ),
            )
            .child(div().child(r.prompt.question.clone()));
        if !r.prompt.answers.is_empty() {
            card = card.child(line().flex_wrap().children(
                r.prompt.answers.iter().enumerate().map(|(i, label)| {
                    button(("question-choice", i), t, label.clone(), Weight::Quiet).on_press(
                        cx.listener(move |v, _, window, cx| v.choose_answer(number, i, window, cx)),
                    )
                }),
            ));
        }
        let card=card.child(field(t,"question-answer","Answer",&r.input))
            .child(note(t,r.error.unwrap_or("Your answer goes to the model. Enter passwords, codes and payment details only on the website.")))
            .child(line().flex_wrap().justify_end()
                .child(button("question-skip",t,"Skip question",Weight::Plain)
                    .on_press(cx.listener(move|v,_,_,cx|v.answer_question(number,true,cx))))
                .child(button("question-submit",t,"Send answer",Weight::Quiet).disabled(r.input.read(cx).text().trim().is_empty())
                    .on_press(cx.listener(move|v,_,_,cx|v.answer_question(number,false,cx)))));
        Some(
            div()
                .id("question-card")
                .w_full()
                .max_w(px(730.))
                .max_h(px(320.))
                .flex_none()
                .overflow_y_scroll()
                .child(card)
                .into_any_element(),
        )
    }
}
