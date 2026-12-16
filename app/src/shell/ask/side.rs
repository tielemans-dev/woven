use super::*;
use crate::{
    agents::task::{
        Line, State,
        discussion::{Discussion, Topic},
    },
    selectable::Selection,
    tokens::{desktop as type_size, radius},
    woven2_settings::panels::{field, line, note, title},
};
use gpui::{KeyDownEvent, ScrollHandle, Window, rgba};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Side {
    topic: Topic,
    visible: bool,
    input: Entity<TextInput>,
    model: Option<Model>,
    picking: bool,
    chat: Option<Discussion>,
    question: Option<String>,
    notice: Option<&'static str>,
    scroll: ScrollHandle,
    selection: Selection,
}

impl Side {
    fn new(topic: Topic, model: Option<Model>, cx: &mut App) -> Self {
        Self {
            topic,
            visible: true,
            input: cx.new(|cx| {
                TextInput::new("Ask a related question…", cx)
                    .spoken("Side chat question")
                    .multi_line(4)
                    .with_history()
            }),
            model,
            picking: false,
            chat: None,
            question: None,
            notice: None,
            scroll: ScrollHandle::new(),
            selection: Selection::new(cx),
        }
    }

    pub(super) fn hide(&mut self) {
        self.visible = false;
        self.picking = false;
        self.notice = None;
        self.question = None;
        self.selection.clear();
    }

    pub(super) fn follow(&self) {
        if self.visible
            && self.chat.is_some()
            && self.selection.selected().is_none()
            && self.scroll.max_offset().y + self.scroll.offset().y <= px(16.)
        {
            self.scroll.scroll_to_bottom();
        }
    }

    fn send(
        &mut self,
        a: &mut Agents,
        space: u64,
        confirmed: bool,
        cx: &mut Context<Agents>,
    ) -> Result<(), &'static str> {
        if !self.visible || self.picking || self.input.read(cx).composing() {
            return Err("Finish editing first.");
        }
        let prompt = self.input.read(cx).text().trim().to_string();
        if prompt.len() > 64 * 1024 {
            return Err("Use a message under 64 KB.");
        }
        let model = self
            .model
            .as_ref()
            .filter(|m| options(a).contains(m))
            .ok_or("Choose an available text model. Your draft is still here.")?;
        if let Some(chat) = &self.chat {
            return a.discuss(space, &self.topic, chat, &prompt, cx);
        }
        if self.question.is_some() && !confirmed {
            return Err("Review the original question, then choose Send with question.");
        }
        self.chat = Some(a.start_discussion(
            space,
            &self.topic,
            (&model.provider, &model.id),
            &prompt,
            self.question.as_deref(),
            cx,
        )?);
        self.question = None;
        Ok(())
    }
}

fn eligible(model: &Model) -> bool {
    !model.id.is_empty() && Cli::from_id(&model.provider).is_none()
}

impl Composer {
    pub(super) fn side_open(&self) -> bool {
        self.side.as_ref().is_some_and(|side| side.visible)
    }

    pub(super) fn topic(&self, cx: &App) -> Option<Topic> {
        if !matches!(self.scope.origin, Origin::Task(_)) || !self.active {
            return None;
        }
        agents::global(cx)?
            .read(cx)
            .side_topic(self.space(cx)?, self.agent.as_deref()?)
    }

    pub(super) fn open_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(topic) = self.topic(cx) else {
            return;
        };
        self.end_preview(cx);
        self.menu = None;
        self.notice = None;
        self.focus = false;
        let model = self.model.as_ref().filter(|m| eligible(m)).cloned();
        if self.side.as_ref().is_none_or(|s| s.topic != topic) {
            self.side = Some(Side::new(topic, model, cx));
        }
        if let Some(side) = &mut self.side {
            side.visible = true;
            window.focus(&side.input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn close_side(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(side) = &mut self.side {
            side.hide();
        }
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn attach_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(a), Some(space), Some(topic)) =
            (agents::global(cx), self.space(cx), self.topic(cx))
        else {
            return;
        };
        let Some(side) = self
            .side
            .as_mut()
            .filter(|s| s.visible && s.topic == topic && s.chat.is_none())
        else {
            return;
        };
        side.notice = None;
        if side.question.take().is_none() {
            match a.read(cx).side_question(space, &topic) {
                Ok(question) => {
                    side.question = Some(question);
                    side.scroll.set_offset(Default::default());
                }
                Err(why) => side.notice = Some(why),
            }
        }
        window.focus(&side.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn send_side(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(a), Some(space), Some(topic)) =
            (agents::global(cx), self.space(cx), self.topic(cx))
        else {
            return;
        };
        let Some(side) = self.side.as_mut().filter(|s| s.topic == topic && s.visible) else {
            return;
        };
        match a.update(cx, |a, cx| side.send(a, space, confirmed, cx)) {
            Ok(()) => {
                side.input
                    .update(cx, |input, cx| input.reset("".into(), window, cx));
                side.scroll.scroll_to_bottom();
                side.notice = None;
                window.focus(&side.input.focus_handle(cx), cx);
            }
            Err(why) => side.notice = Some(why),
        }
        cx.notify();
    }

    fn side_id(&self, cx: &App) -> Option<String> {
        let side = self.side.as_ref()?;
        if !side.visible || self.topic(cx)? != side.topic {
            return None;
        }
        agents::global(cx)?
            .read(cx)
            .discussion(self.space(cx)?, side.chat.as_ref()?)
            .map(str::to_owned)
    }

    fn side_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.side.as_mut().filter(|s| s.visible) else {
            return;
        };
        if side.input.read(cx).composing() {
            return;
        }
        match e.keystroke.key.as_str() {
            "escape" if side.picking => {
                side.picking = false;
                cx.notify();
            }
            "escape" => self.close_side(window, cx),
            "enter"
                if !e.keystroke.modifiers.shift
                    && side.input.focus_handle(cx).is_focused(window) =>
            {
                self.send_side(false, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn with_side(
        &mut self,
        main: AnyElement,
        t: &'static Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.side_open() {
            return main;
        }
        let (Some(a), Some(space), Some(topic)) =
            (agents::global(cx), self.space(cx), self.topic(cx))
        else {
            self.side = None;
            return main;
        };
        let Some(side) = self.side.as_ref().filter(|s| s.topic == topic) else {
            self.side = None;
            return main;
        };
        let a = a.read(cx);
        let wide = window.viewport_size().width >= px(925.);
        let child = side
            .chat
            .as_ref()
            .and_then(|chat| a.discussion(space, chat));
        let running = self
            .agent
            .as_deref()
            .and_then(|id| a.task(id))
            .is_some_and(|task| task.state == State::Working);
        let header = line()
            .child(title("Side chat"))
            .when(child.is_some(), |line| {
                line.child(
                    button("side-expand", t, "Open task", Weight::Plain).on_press(cx.listener(
                        |me, _, _, cx| {
                            let Some(id) = me.side_id(cx) else {
                                return;
                            };
                            let owner = me.owner.clone();
                            cx.defer(move |cx| {
                                _ = owner.update(cx, |shell, cx| shell.resume_thread(&id, cx))
                            });
                        },
                    )),
                )
            })
            .child(
                button(
                    "side-close",
                    t,
                    if wide { "Hide" } else { "Back to task" },
                    Weight::Plain,
                )
                .on_press(cx.listener(|me, _, win, cx| me.close_side(win, cx))),
            );
        let mut panel = div()
            .id("side-chat")
            .relative()
            .role(gpui::Role::Group)
            .aria_label("Side chat")
            .children(woven_ui::probe::track(
                "side-chat",
                if running {
                    "Main task running"
                } else {
                    "Side chat"
                },
            ))
            .h_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(16.))
            .py(px(12.))
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .text_size(px(type_size::LABEL))
            .line_height(px(type_size::BODY_LINE))
            .when(wide, |p| {
                p.w(px(362.))
                    .flex_none()
                    .border_l_1()
                    .border_color(rgba(t.hair))
            })
            .when(!wide, |p| p.w_full())
            .capture_key_down(cx.listener(Self::side_key))
            .child(header);
        let name = side
            .model
            .as_ref()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "Choose a text model".into());
        let lost = side.chat.is_some() && child.is_none();
        let mut thread = div().flex().flex_col().w_full().gap(px(12.)).py(px(6.));
        let mut busy = false;
        side.selection
            .begin_frame(rgba(type_size::SELECTION).into());
        if let Some(id) = child {
            panel = panel.child(note(t, format!("{name} · Text only")));
            if let Some(c) = a.conversation(id, cx) {
                busy = c.stoppable;
                let mut messages = Vec::new();
                if !matches!(c.lines.first(),Some(Line::You(text,_)) if *text==c.asked) {
                    messages.push((true, c.asked));
                }
                for entry in c.lines {
                    match entry {
                        Line::You(text, _) => messages.push((true, text)),
                        Line::Said(text) => messages.push((false, text)),
                        _ => {}
                    }
                }
                for (i, (user, text)) in messages.into_iter().enumerate() {
                    if text.trim().is_empty() {
                        continue;
                    }
                    thread = thread.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .flex_none()
                            .min_w_0()
                            .when(user, |r| {
                                r.ml(px(14.))
                                    .p(px(10.))
                                    .rounded(px(radius::ROW))
                                    .bg(rgba(t.fill))
                            })
                            .child(note(t, if user { "You".into() } else { c.name.clone() }))
                            .child(side.selection.text(i as u64 + 1, 0, text)),
                    );
                }
            }
            if let Some(task) = a.task(id) {
                let state = match &task.state {
                    State::Working => Some("Replying…"),
                    State::Stopped => Some("Stopped"),
                    State::Failed { why, .. } => Some(why.as_ref()),
                    State::Limit { .. } => Some("This model reached its limit."),
                    _ => None,
                };
                if let Some(state) = state {
                    thread = thread.child(note(t, state.to_owned()));
                }
            }
        } else if lost {
            thread = thread.child(note(
                t,
                "This side chat is no longer available. Start another to keep talking.",
            ));
        } else {
            panel = panel.child(
                line().child(note(t, name).flex_1()).child(
                    button(
                        "side-model",
                        t,
                        if side.picking { "Done" } else { "Choose" },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        if let Some(side) = me.side.as_mut() {
                            side.picking = !side.picking;
                            side.notice = None;
                            side.scroll.set_offset(Default::default());
                        }
                        cx.notify();
                    })),
                ),
            );
            if side.picking || !self.models.iter().any(eligible) {
                thread=thread.child(note(t,"Choose a model connected directly in Settings. Side chats need text-only access, which command-line clients can’t enforce."));
                for (i, model) in self
                    .models
                    .iter()
                    .filter(|m| eligible(m))
                    .cloned()
                    .enumerate()
                {
                    let chosen = side.model.as_ref() == Some(&model);
                    thread = thread.child(
                        line().child(note(t, model.name.clone()).flex_1()).child(
                            button(
                                ("side-choice", i),
                                t,
                                if chosen { "Selected" } else { "Use" },
                                Weight::Quiet,
                            )
                            .on_press(cx.listener(
                                move |me, _, window, cx| {
                                    if let Some(side) =
                                        me.side.as_mut().filter(|s| s.chat.is_none() && s.picking)
                                    {
                                        side.model = Some(model.clone());
                                        side.notice = None;
                                        side.picking = false;
                                        window.focus(&side.input.focus_handle(cx), cx);
                                        side.scroll.set_offset(Default::default());
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                    );
                }
            } else if let Some(question) = &side.question {
                thread = thread
                    .child(note(
                        t,
                        "Original question · Review the text that will be shared.",
                    ))
                    .child(
                        div()
                            .rounded(px(radius::ROW))
                            .bg(rgba(t.fill))
                            .p(px(11.))
                            .child(side.selection.text(0, 0, question.clone())),
                    );
            } else {
                if running {
                    thread = thread.child(note(t, "Your main task is still running."));
                }
                thread=thread.child(note(t,"This chat is saved separately. It has no tools, pages or files. It only sees what you send here."));
            }
        }
        panel = panel.child(
            side.selection
                .keys(div())
                .id("side-log")
                .min_h_0()
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&side.scroll)
                .child(thread),
        );
        if let Some(why) = side.notice {
            panel = panel.child(note(t, why));
        }
        side.input.update(cx, |input, _| {
            input.set_colors(
                rgba(t.ink2).into(),
                rgba(t.ink).into(),
                rgba(type_size::SELECTION).into(),
            )
        });
        let mut actions = line().justify_between().flex_wrap();
        if lost {
            actions = actions.child(
                button("side-new", t, "Start another", Weight::Quiet).on_press(cx.listener(
                    |me, _, win, cx| {
                        if let Some(side) = &mut me.side {
                            side.chat = None;
                            side.selection.clear();
                            side.notice = None;
                            win.focus(&side.input.focus_handle(cx), cx);
                        }
                        cx.notify();
                    },
                )),
            );
        } else if !side.picking {
            if child.is_none() && side.model.is_some() {
                actions = actions.child(
                    button(
                        "side-question",
                        t,
                        if side.question.is_some() {
                            "Remove"
                        } else {
                            "Attach original question"
                        },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, win, cx| me.attach_question(win, cx))),
                );
            }
            if busy {
                actions = actions.child(
                    button("side-stop", t, "Stop reply", Weight::Quiet).on_press(cx.listener(
                        |me, _, _, cx| {
                            if let (Some(a), Some(id)) = (agents::global(cx), me.side_id(cx)) {
                                a.update(cx, |a, cx| a.stop_task(&id, cx));
                            }
                        },
                    )),
                );
            } else if side.model.is_some() {
                let confirm = side.question.is_some();
                actions = actions.child(
                    button(
                        "side-send",
                        t,
                        if confirm {
                            "Send with question"
                        } else {
                            "Send"
                        },
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(move |me, _, win, cx| me.send_side(confirm, win, cx))),
                );
            }
        }
        panel = panel
            .child(field(t, "side-input", "Side chat question", &side.input))
            .child(actions);
        if !wide {
            return panel.into_any_element();
        }
        div()
            .size_full()
            .flex()
            .child(div().flex_1().min_w_0().h_full().child(main))
            .child(panel)
            .into_any_element()
    }
}
