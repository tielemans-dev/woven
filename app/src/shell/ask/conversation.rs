use super::*;
use crate::agents::task::{
    Conversation, Line, QueueChange, Queued, State, Trace, TraceItem, TraceStep, Who,
};
use crate::tokens::{desktop as type_size, radius};
use gpui::{EntityInputHandler, Window, rgba};
use woven_ui::button::{Weight, button, icon_button};
use woven_ui::icon::Icon;
use woven_ui::tokens::Theme;

fn quote(text: &str) -> String {
    let mut result = String::new();
    for line in text.lines() {
        result.push_str("> ");
        result.push_str(line);
        result.push('\n');
    }
    result.push('\n');
    result
}

fn summary(step: &TraceStep) -> String {
    let mark = if step.failed {
        "Failed"
    } else if step.running {
        "Working"
    } else {
        "Done"
    };
    let suffix = step
        .page
        .as_ref()
        .map(|p| format!(" · {}", p.site))
        .unwrap_or_default();
    format!("{mark} · {}{suffix}", step.title)
}

impl Composer {
    pub(super) fn at_end(&self) -> bool {
        self.scroll.max_offset().y + self.scroll.offset().y <= px(16.)
    }

    fn insert_reply(
        &mut self,
        text: &str,
        as_quote: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active || self.sending || self.input.read(cx).composing() || text.is_empty() {
            return;
        }
        let (Some(a), Some(id), Some(space)) =
            (agents::global(cx), self.agent.as_ref(), self.space(cx))
        else {
            return;
        };
        if !a.read(cx).task_in_profile(id, space) {
            return;
        }
        let editor = self.input.read(cx);
        let prefix = &editor.text()[..editor.selection().start];
        let join = if prefix.is_empty() || prefix.ends_with('\n') {
            ""
        } else if as_quote {
            "\n"
        } else if prefix.ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let payload = if as_quote {
            quote(text)
        } else {
            text.to_string()
        };
        if editor.text().len() + payload.len() + join.len() > 64 * 1024 {
            self.notice =
                Some("Select a shorter passage to stay within the 64 KB message limit.".into());
            cx.notify();
            return;
        }
        self.input.update(cx, |field, cx| {
            field.replace_text_in_range(None, &format!("{join}{payload}"), window, cx)
        });
        self.selection.clear();
        self.mention = None;
        self.menu = None;
        self.notice = None;
        self.focus = true;
        cx.notify();
    }

    pub(super) fn recall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(a), Some(id), Some(space)) =
            (agents::global(cx), self.agent.as_ref(), self.space(cx))
        else {
            return;
        };
        let a = a.read(cx);
        if !a.task_in_profile(id, space) {
            return;
        }
        let Some(task) = a
            .task(id)
            .filter(|t| !t.dismissed && !t.deleted && !t.private())
        else {
            return;
        };
        let text = task
            .messages
            .iter()
            .rev()
            .find(|m| m.who == Who::User)
            .map_or_else(|| task.asked.clone(), |m| m.text.clone());
        self.insert_reply(&text, false, window, cx);
    }

    pub(super) fn quote_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.selection.copied() {
            self.insert_reply(&text, true, window, cx);
        }
    }

    fn queue_change(
        &mut self,
        index: usize,
        old: &Queued,
        action: QueueChange<'_>,
        cx: &mut Context<Self>,
    ) {
        let (Some(a), Some(id), Some(space)) =
            (agents::global(cx), self.agent.as_deref(), self.space(cx))
        else {
            return;
        };
        self.notice = a
            .update(cx, |a, cx| {
                a.change_queue(space, id, index, old, action, cx)
            })
            .err()
            .map(Into::into);
        cx.notify();
    }

    fn queue_row(
        &self,
        i: usize,
        rows: &[Queued],
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let item = std::rc::Rc::new(rows[i].clone());
        let before = i.checked_sub(1).map(|p| rows[p].clone());
        let edit = item.clone();
        let send = item.clone();
        let up = item.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(format!("Queued · {}", item.text)),
            )
            .when_some(before, |row, prev| {
                row.child(
                    icon_button(("ask-queued-up", i), t, Icon::ArrowUp, "Move message up")
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.queue_change(i, &up, QueueChange::MoveBefore(&prev), cx)
                        })),
                )
            })
            .child(
                button(("ask-queued-edit", i), t, "Edit", Weight::Plain).on_press(cx.listener(
                    move |me, _, window, cx| me.edit_queued(i, (*edit).clone(), window, cx),
                )),
            )
            .child(
                button(("ask-queued-now", i), t, "Send now", Weight::Plain).on_press(cx.listener(
                    move |me, _, _, cx| me.queue_change(i, &send, QueueChange::Send, cx),
                )),
            )
            .child(
                icon_button(
                    ("ask-queued-remove", i),
                    t,
                    Icon::Close,
                    "Remove from queue",
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.queue_change(i, &item, QueueChange::Remove, cx)
                })),
            )
            .into_any_element()
    }

    fn trace(&self, trace: &Trace, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let key = trace.key;
        let open = self.expanded.contains(&key);
        let mut group = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .text_size(px(type_size::DETAIL))
            .line_height(px(type_size::DETAIL_LINE))
            .text_color(rgba(t.ink2))
            .child(
                button(
                    ("ask-steps", key),
                    t,
                    format!("{} {}", if open { "⌄" } else { "›" }, trace.line()),
                    Weight::Plain,
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if !me.expanded.remove(&key) {
                        me.expanded.insert(key);
                    }
                    cx.notify();
                })),
            );
        if open {
            for item in &trace.items {
                match item {
                    TraceItem::Step(step) => {
                        group = group.child(div().pl(px(12.)).child(summary(step)))
                    }
                    TraceItem::Helper {
                        number,
                        status,
                        name,
                        steps,
                        ..
                    } => {
                        let label = format!("Strand {number} · {}", status.label());
                        let label = if name.is_empty() {
                            label
                        } else {
                            format!("{label} · {name}")
                        };
                        group = group
                            .child(div().pl(px(12.)).text_color(rgba(t.ink)).child(label))
                            .children(steps.iter().map(|s| div().pl(px(25.)).child(summary(s))));
                    }
                    TraceItem::Said(_) | TraceItem::Thinking => {}
                }
            }
        }
        group.into_any_element()
    }

    pub(super) fn messages(
        &self,
        convo: &Conversation,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut lines = Vec::new();
        let say = |lines: &mut Vec<AnyElement>, user: bool, text: SharedString| {
            if text.trim().is_empty() {
                return;
            }
            let key = lines.len();
            let content = if user {
                self.selection
                    .text(key as u64 + 1, 0, text.clone())
                    .into_any_element()
            } else {
                self.answer(&text, key, t, cx)
            };
            let copy = text.clone();
            lines.push(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(5.))
                    .when(user, |row| {
                        row.ml(px(24.))
                            .bg(rgba(t.fill))
                            .rounded(px(radius::ROW))
                            .p(px(12.))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_color(rgba(t.ink3))
                            .text_size(px(type_size::CAPTION))
                            .child(div().flex_1().min_w_0().truncate().child(if user {
                                "You".into()
                            } else {
                                convo.name.clone()
                            }))
                            .when(
                                !convo.worker_run && !user && draft::looks_like_draft(&text),
                                |row| {
                                    let reply = text.clone();
                                    row.child(
                                        button(
                                            ("ask-review-draft", key),
                                            t,
                                            "Review draft",
                                            Weight::Quiet,
                                        )
                                        .on_press(
                                            cx.listener(move |me, _, window, cx| {
                                                me.prepare_draft(Some(&reply), window, cx)
                                            }),
                                        ),
                                    )
                                },
                            )
                            .when(!convo.worker_run, |row| {
                                row.child(
                                    button(
                                        ("ask-reuse", key),
                                        t,
                                        if user { "Use again" } else { "Quote" },
                                        Weight::Plain,
                                    )
                                    .on_press(cx.listener(
                                        move |me, _, window, cx| {
                                            if me.selection.selected().is_some_and(
                                                |(group, _, _)| group == key as u64 + 1,
                                            ) && let Some(part) = me.selection.copied()
                                            {
                                                me.insert_reply(&part, !user, window, cx);
                                            } else {
                                                me.insert_reply(&text, !user, window, cx);
                                            }
                                        },
                                    )),
                                )
                            })
                            .child(
                                icon_button(("ask-copy", key), t, Icon::Copy, "Copy message")
                                    .on_press(move |_, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            copy.to_string(),
                                        ))
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(type_size::PROSE))
                            .line_height(px(type_size::PROSE_LINE))
                            .child(content),
                    )
                    .into_any_element(),
            );
        };
        if !matches!(convo.lines.first(),Some(Line::You(t,_)) if *t==convo.asked) {
            say(&mut lines, true, convo.asked.clone());
        }
        for line in &convo.lines {
            match line {
                Line::You(text, _) => say(&mut lines, true, text.clone()),
                Line::Said(text) => say(&mut lines, false, text.clone()),
                Line::Trace(trace) if trace.steps() + trace.helpers() > 0 => {
                    lines.push(self.trace(trace, t, cx))
                }
                Line::Step(step) => lines.push(
                    div()
                        .text_color(rgba(t.ink3))
                        .child(summary(step))
                        .into_any_element(),
                ),
                _ => {}
            }
        }
        let status = agents::global(cx)
            .and_then(|a| a.read(cx).task(&convo.agent))
            .and_then(|task| match &task.state {
                State::Failed { why, .. } => Some((why.clone(), true)),
                State::Limit { resets } => Some((
                    resets.as_ref().map_or_else(
                        || "Provider limit reached. Retry later.".into(),
                        |at| format!("Provider limit reached. Retry after {at}.").into(),
                    ),
                    true,
                )),
                State::Stopped => Some(("Stopped".into(), false)),
                _ => None,
            });
        self.selection
            .keys(div())
            .id("ask-log")
            .min_h_0()
            .flex_1()
            .w_full()
            .max_w(px(768.))
            .overflow_y_scroll()
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(18.))
            .children(lines)
            .when(status.is_none() && !convo.about.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_color(rgba(t.ink3))
                        .child(convo.about.clone()),
                )
            })
            .when_some(status, |el, (text, retry)| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().min_w_0().child(text))
                        .when(retry, |row| {
                            row.child(button("ask-retry", t, "Retry", Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| me.task(TaskAction::Retry, cx)),
                            ))
                        }),
                )
            })
            .when(convo.stoppable, |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if convo.live.waits() {
                            "Waiting for you"
                        } else {
                            "Working…"
                        })
                        .child(
                            button("ask-stop", t, "Stop", Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| me.task(TaskAction::Stop, cx)),
                            ),
                        ),
                )
            })
            .children((0..convo.queued.len()).map(|i| self.queue_row(i, &convo.queued, t, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quoting_keeps_lines_and_ends_the_block() {
        assert_eq!(
            super::quote("One\n\n二\n> Three"),
            "> One\n> \n> 二\n> > Three\n\n"
        );
    }
}
