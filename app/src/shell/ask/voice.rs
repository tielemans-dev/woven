use super::*;
use crate::{
    dictation::{self, Event},
    woven2_settings::panels::{line, note, title},
};
use futures::StreamExt;
use gpui::{EntityInputHandler, Window};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

#[derive(Default)]
pub(super) enum Voice {
    #[default]
    Off,
    Ready,
    Failed(String),
    Capturing {
        session: dictation::Session,
        stamp: u64,
        caption: &'static str,
        words: String,
        finishing: bool,
        #[cfg(target_os = "linux")]
        _activation: gpui::Subscription,
    },
    Review(String),
}

impl Composer {
    pub(super) fn dictate(&mut self, cx: &mut Context<Self>) {
        if self.input.read(cx).composing()
            || self.private()
            || self.sending
            || self.draft_owner(cx).is_err()
        {
            return;
        }
        self.menu = None;
        self.mention = None;
        self.notice = None;
        self.voice = Voice::Ready;
        self.focus = false;
        cx.notify();
    }
    pub(super) fn silence(&mut self, cx: &mut Context<Self>) {
        self.voice = Voice::Off;
        self.focus = true;
        cx.notify();
    }
    fn begin_speech(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.voice, Voice::Ready) || self.input.read(cx).composing() {
            return;
        }
        if self.private() || self.draft_owner(cx).is_err() {
            self.silence(cx);
            return;
        }
        #[cfg(target_os = "linux")]
        if !_window.is_window_active() {
            self.voice = Voice::Failed("Return to this window to start dictation.".into());
            cx.notify();
            return;
        }
        let (session, mut incoming) = match dictation::begin() {
            Ok(pair) => pair,
            Err(e) => {
                self.voice = Voice::Failed(e.into());
                cx.notify();
                return;
            }
        };
        self.invalidate();
        let id = self.version;
        self.voice = Voice::Capturing {
            session,
            stamp: id,
            caption: "Checking microphone access…",
            words: String::new(),
            finishing: false,
            #[cfg(target_os = "linux")]
            _activation: cx.observe_window_activation(_window, |v, window, cx| {
                if !window.is_window_active() {
                    v.silence(cx);
                }
            }),
        };
        cx.notify();
        cx.spawn(async move |view, cx| {
            while let Some(event) = incoming.next().await {
                let still = view.update(cx, |v, cx| {
                    if !matches!(v.voice,Voice::Capturing{stamp,..} if stamp==id) {
                        return false;
                    }
                    if v.draft_owner(cx).is_err() {
                        v.silence(cx);
                        return false;
                    }
                    let Voice::Capturing {
                        caption, finishing, ..
                    } = &mut v.voice
                    else {
                        return false;
                    };
                    match event {
                        Event::Listening => {
                            if !*finishing {
                                *caption = "Listening on this device…";
                            }
                        }
                        #[cfg(target_os = "macos")]
                        Event::Words(text) => {
                            if let Voice::Capturing { words, .. } = &mut v.voice {
                                *words = text;
                            }
                        }
                        #[cfg(target_os = "linux")]
                        Event::Transcribing => {
                            *finishing = true;
                            *caption = "Transcribing on this device…";
                        }
                        Event::Review(text) => v.voice = Voice::Review(text),
                        Event::Error(e) => v.voice = Voice::Failed(e),
                        Event::Cancelled => v.silence(cx),
                    }
                    cx.notify();
                    matches!(v.voice, Voice::Capturing { .. })
                });
                if !still.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn insert_speech(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Voice::Review(text) = &self.voice else {
            return;
        };
        if self.input.read(cx).composing() {
            return;
        }
        if self.private() || self.draft_owner(cx).is_err() {
            self.silence(cx);
            return;
        }
        let field = self.input.read(cx);
        let pos = field.selection().start;
        let space = field
            .text()
            .get(..pos)
            .and_then(|s| s.chars().next_back())
            .is_some_and(|c| c.is_alphanumeric());
        let input = format!("{}{}", if space { " " } else { "" }, text.trim());
        self.input.update(cx, |field, cx| {
            field.replace_text_in_range(None, &input, window, cx)
        });
        self.silence(cx);
    }

    pub(super) fn voice_view(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let cancel = button("ask-voice-cancel", t, "Cancel", Weight::Plain)
            .on_press(cx.listener(|me, _, _, cx| me.silence(cx)));
        let mut card = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(7.))
            .p(px(7.))
            .w_full();
        card=match &self.voice{
            Voice::Off=>card,
            Voice::Failed(problem)=>card.child(title("Dictation stopped"))
                .child(note(t,problem.clone()))
                .child(line().justify_end().child(cancel)
                    .child(button("ask-voice-retry",t,"Try again",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.dictate(cx))))),
            Voice::Ready=>card.child(line().child(title("Dictate on this device")))
                .child(note(t,if cfg!(target_os="linux") {
                    "Use your microphone for up to 55 seconds. PipeWire and whisper.cpp process English on this device. Review the text before inserting it."
                } else {
                    "Use the microphone for up to 55 seconds. Recognition stays on this device. Review your words, then insert them into the draft."
                }))
                .child(line().justify_end().child(cancel)
                    .child(button("ask-voice-start",t,"Start listening",Weight::Quiet).on_press(cx.listener(|me,_,w,cx|me.begin_speech(w,cx))))),
            Voice::Capturing{caption,words,finishing,..}=>card.child(line().child(title(*caption)))
                .child(div().max_h(px(100.)).overflow_hidden().child(note(t,words.clone())))
                .child(line().justify_end().child(cancel)
                    .child(button("ask-voice-finish",t,"Stop",Weight::Quiet).disabled(*finishing).on_press(cx.listener(|me,_,_,cx|{
                        if let Voice::Capturing{session,caption,finishing,..}=&mut me.voice{*finishing=true;*caption="Finishing…";session.finish();cx.notify();}
                    })))),
            Voice::Review(text)=>card.child(line().child(title("Review transcript")))
                .child(div().id("ask-transcript").max_h(px(150.)).overflow_y_scroll().child(note(t,text.clone())))
                .child(line().justify_end().child(cancel)
                    .child(button("ask-voice-retry",t,"Try again",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.dictate(cx))))
                    .child(button("ask-voice-insert",t,"Insert",Weight::Quiet).on_press(cx.listener(|me,_,w,cx|me.insert_speech(w,cx))))),
        };
        card.into_any_element()
    }
}
