use super::panels::*;
use crate::agents::{
    self,
    tool_policy::{self, Decision, Review, Rule},
};
use crate::tokens::{desktop as type_size, radius};
use gpui::{AnyElement, Context, Entity, FontWeight, Render, Window, div, prelude::*, px, rgba};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

pub(crate) fn approval(t: &'static Theme, space: u64, review: Review) -> AnyElement {
    let id = review.id;
    let key = id as usize;
    let answer = move |yes: bool, cx: &mut gpui::App| {
        if let Some(agents) = agents::global(cx) {
            agents.update(cx, |v, cx| v.answer_tool_in(space, id, yes, cx));
        }
    };
    let title_text = match review.action.as_str() {
        "read_file" => "Share these lines?".to_string(),
        "edit_file" => "Save this change?".to_string(),
        "memory_read" => "Share this memory?".to_string(),
        "open_tab" => "Open this page?".to_string(),
        "navigate" => "Go to this page?".to_string(),
        "read_page" => "Read this page?".to_string(),
        "page_log" => "Read this page’s diagnostics?".to_string(),
        "snapshot" => "Inspect this page?".to_string(),
        "screenshot" => "View a screenshot of this page?".to_string(),
        "request" if review.confirm == "Send once" => "Send these changes?".to_string(),
        "close_tab" if review.confirm == "Discard changes" => {
            "Discard unsaved changes?".to_string()
        }
        "open_your_tab" => "Open a copy of this tab?".to_string(),
        "sign_in" => "Use a saved login once?".to_string(),
        "hand_off" if review.confirm == "Review on page" => "Finish on the page?".to_string(),
        "skills_show" => "Share this skill?".to_string(),
        "history_read" => "Share this visit?".to_string(),
        "channel_message" => "Review this message".to_string(),
        "task_submit" => "Start this task?".to_string(),
        "task_queue" => "Queue this follow-up?".to_string(),
        "task_steer" => "Send this follow-up now?".to_string(),
        "task_resume" => "Continue this task?".to_string(),
        "task_read" => "Share this result?".to_string(),
        "task_archive" => "Archive this task?".to_string(),
        "task_delete" => "Permanently delete this task?".to_string(),
        _ => format!("Review · {}", review.action),
    };
    callout(t)
        .max_w(px(710.))
        .p(px(12.))
        .gap(px(5.))
        .mb(px(8.))
        .child(line().child(title(title_text)).when(
            !review.reason.starts_with("Ask · ") && review.reason != "Finish on the page",
            |row| row.child(note(t, review.reason)),
        ))
        .child(note(t, review.source))
        .child(
            div()
                .id(("tool-review", key))
                .w_full()
                .max_h(px(166.))
                .overflow_y_scroll()
                .bg(rgba(t.page))
                .rounded(px(radius::CONTROL))
                .p(px(7.))
                .text_size(px(type_size::DETAIL))
                .line_height(px(type_size::CAPTION_LINE))
                .child(review.detail),
        )
        .child(
            line()
                .justify_end()
                .flex_wrap()
                .child(
                    button(("tool-decline", key), t, "Decline", Weight::Plain)
                        .on_press(move |_, _, cx| answer(false, cx)),
                )
                .child(
                    button(("tool-once", key), t, review.confirm, Weight::Quiet)
                        .on_press(move |_, _, cx| answer(true, cx)),
                ),
        )
        .into_any_element()
}

pub(super) struct Editor {
    name: Entity<TextInput>,
    decision: Decision,
    preview: Option<(Rule, bool)>,
    message: Option<&'static str>,
    directory: bool,
}
impl Editor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let name = input(cx, "Tool name or pattern", "Tool name or pattern");
        cx.observe(&name, |me, _, cx| {
            if me.preview.as_ref().is_some_and(|(r, remove)| {
                !*remove && me.name.read(cx).text().trim().to_ascii_lowercase() != r.pattern
            }) {
                me.preview = None;
            }
            cx.notify();
        })
        .detach();
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        Self {
            name,
            decision: Decision::Ask,
            preview: None,
            message: None,
            directory: false,
        }
    }
    fn save(&mut self, win: &Window, cx: &mut Context<Self>) {
        let Some((rule, remove)) = self.preview.take() else {
            return;
        };
        if !remove
            && (self.name.read(cx).composing()
                || Rule::new(self.name.read(cx).text(), self.decision).as_ref() != Ok(&rule))
        {
            return;
        }
        let Some(a) = agents::global(cx) else {
            return;
        };
        match a.update(cx, |a, cx| a.save_rule(rule, remove, cx)) {
            Err(reason) => self.message = Some(reason),
            Ok(()) => {
                self.message = Some(if remove {
                    "Rule removed."
                } else {
                    "Rule added."
                });
                self.directory = false;
                fill(&self.name, "", win, cx);
            }
        }
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let Some(a) = agents::global(cx) else {
            return div().into_any_element();
        };
        let agent = a.read(cx);
        let (rules, invalid) = agent.rules();
        let query = self.name.read(cx).text().trim().to_ascii_lowercase();
        let root = div().flex().flex_none().flex_col().gap(px(8.)).min_w_0();
        let mut editor=panel(t).child(line().child(heading("Tool rules"))
            .child(button("policy-directory",t,if self.directory{"Hide tools"}else{"Browse tools"},Weight::Quiet)
                .on_press(cx.listener(|me,_,_,cx|{me.directory=!me.directory;cx.notify();}))))
            .child(note(t,"Decide when a tool can run on this device. Rules apply to all tasks and connected clients."))
            .when(invalid,|row|row.child(note(t,"The saved rules could not be read. All tools are blocked until you replace the protective rule.")))
            .child(field(t,"policy-pattern","Tool name or pattern",&self.name))
            .child(note(t,"Enter a name like mcp.lookup, or use * to match several tools, like read_*."));
        if self.directory {
            let mut list = div()
                .id("policy-directory-items")
                .flex()
                .flex_col()
                .max_h(px(174.))
                .overflow_y_scroll();
            for (i, key) in tool_policy::names()
                .iter()
                .enumerate()
                .filter(|(_, key)| key.contains(query.trim_matches('*')))
            {
                let matched = agent
                    .matched_rule(key)
                    .map(|rule| format!("{} · {}", rule.decision.label(), rule.pattern));
                list = list.child(
                    line()
                        .py(px(2.))
                        .child(
                            button(("policy-tool", i), t, key.clone(), Weight::Plain).on_press(
                                cx.listener(move |me, _, w, cx| {
                                    fill(&me.name, key, w, cx);
                                    me.directory = false;
                                    me.preview = None;
                                    me.message = None;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(note(
                            t,
                            matched.unwrap_or_else(|| "Standard permissions".into()),
                        )),
                );
            }
            editor = editor.child(list);
        }
        let mut picks = choices(t);
        for (i, option) in Decision::ALL.into_iter().enumerate() {
            picks = picks.child(
                button(
                    ("policy-choice", i),
                    t,
                    option.label(),
                    if self.decision == option {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.decision = option;
                    me.preview = None;
                    me.message = None;
                    cx.notify();
                })),
            );
        }
        editor = editor.child(
            line().child(picks).child(div().flex_1()).child(
                button("policy-add", t, "Add rule…", Weight::Quiet)
                    .disabled(query.is_empty())
                    .on_press(cx.listener(|me, _, _, cx| {
                        if me.name.read(cx).composing() {
                            return;
                        }
                        match Rule::new(me.name.read(cx).text(), me.decision) {
                            Ok(rule) => {
                                me.preview = Some((rule, false));
                                me.message = None;
                            }
                            Err(why) => {
                                me.preview = None;
                                me.message = Some(why);
                            }
                        }
                        cx.notify();
                    })),
            ),
        );
        if let Some((rule, removing)) = &self.preview {
            let verb = if *removing { "Remove" } else { "Add" };
            editor=editor.child(div().flex().flex_col().gap(px(6.)).p(px(10.)).rounded(px(radius::ROW)).bg(rgba(t.fill))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{verb} the “{}” rule for {}?",rule.decision.label(),rule.pattern)))
                .child(note(t,"Any pending tool approvals and connector calls will be cancelled. Changes take effect immediately."))
                .child(line().justify_end().child(button("policy-cancel",t,"Cancel",Weight::Plain)
                    .on_press(cx.listener(|me,_,_,cx|{me.preview=None;cx.notify();})))
                    .child(button("policy-confirm",t,verb,Weight::Quiet).on_press(cx.listener(|me,_,win,cx|me.save(win,cx))))));
        }
        if let Some(message) = self.message {
            editor = editor.child(note(t, message));
        }
        for (index, rule) in rules.iter().cloned().enumerate() {
            editor = editor.child(
                ruled(t)
                    .child(title(rule.pattern.clone()))
                    .child(note(t, rule.decision.label()))
                    .child(
                        button(("policy-remove", index), t, "Remove", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.message = None;
                                me.preview = Some((rule.clone(), true));
                                cx.notify();
                            }),
                        ),
                    ),
            );
        }
        root.child(editor.child(note(t,"Deny overrides Ask, and Ask overrides Allow. Other permissions still apply. Connectors and site changes need separate approval. Review purchases, posts and deletions on the page yourself."))).into_any_element()
    }
}
