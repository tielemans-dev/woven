use super::*;
use crate::tokens::{desktop as type_size, radius};
use crate::{
    agents::{
        model::http::Cancel,
        outputs::{Action, ResultData, Reviewed, Route},
    },
    woven2_settings::panels::{field, line, note, title},
};
use gpui::{KeyDownEvent, Window, rgba};
use std::sync::Arc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Temporary {
    allowed: bool,
    route: Option<Route>,
    messages: Vec<(String, String)>,
    running: Option<Arc<Cancel>>,
    opted_in: bool,
    problem: Option<&'static str>,
}

impl Temporary {
    pub fn new(cx: &mut Context<Composer>) -> Self {
        let agents = agents::global(cx);
        let allowed = agents
            .as_ref()
            .is_some_and(|a| a.read(cx).private_ask_enabled(cx));
        let route = if allowed {
            cx.observe_global::<Ui2Prefs>(|view, cx| view.check_private_access(cx))
                .detach();
            if let Some(a) = &agents {
                cx.observe(a, |view, _, cx| view.check_private_access(cx))
                    .detach();
            }
            agents.and_then(|a| a.read(cx).output_route(Action::Private))
        } else {
            None
        };
        Self {
            allowed,
            route,
            messages: vec![],
            running: None,
            opted_in: false,
            problem: None,
        }
    }

    fn stop(&mut self) {
        if let Some(cancel) = self.running.take() {
            cancel.cancel();
        }
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        self.stop();
    }
}

#[gpui::test]
fn revoking_either_permission_cancels_the_private_job_and_discards_consent(
    cx: &mut gpui::TestAppContext,
) {
    let agents = cx.update(|cx| agents::tests::stand_in(Vec::new(), cx).0);
    let host = std::rc::Rc::new(crate::shell::recorder::Recorder::default());
    let owner = cx.new(|cx| Shell::private_window(host, 9, "Private".into(), 1, cx));
    for disable_tasks in [false, true] {
        agents.update(cx, |a, cx| a.set_threads(true, cx));
        cx.update(|cx| {
            cx.set_global(Ui2Prefs {
                private_threads: true,
                ..Default::default()
            })
        });
        let scope = Scope {
            profile: 0,
            origin: Origin::Private,
        };
        let editor = cx.new(|cx| Composer::new(owner.downgrade(), scope, None, cx));
        let pending = Arc::new(Cancel::new(std::time::Duration::from_secs(60)));
        editor.update(cx, |view, cx| {
            view.activate(true, cx);
            let session = view.temporary.as_mut().unwrap();
            assert!(session.allowed && !session.opted_in);
            session.opted_in = true;
            session.messages.push(("draft".into(), "reply".into()));
            session.running = Some(pending.clone());
        });
        assert!(!pending.cancelled());
        if disable_tasks {
            agents.update(cx, |a, cx| a.set_threads(false, cx));
        } else {
            cx.update(|cx| cx.set_global(Ui2Prefs::default()));
        }
        cx.run_until_parked();
        assert!(pending.cancelled());
        editor.read_with(cx, |view, _| {
            assert!(view.temporary.is_none() && !view.active);
        });
    }
}

impl Composer {
    fn check_private_access(&mut self, cx: &mut Context<Self>) {
        if self.temporary.is_some()
            && self.active
            && !agents::global(cx).is_some_and(|a| a.read(cx).private_ask_enabled(cx))
        {
            self.close(cx);
        }
    }

    fn private_space(&self, cx: &App) -> Option<u64> {
        if !agents::global(cx)?.read(cx).private_ask_enabled(cx) {
            return None;
        }
        let shell = self.owner.upgrade()?;
        let owner = shell.read(cx);
        (self.active && owner.private && self.private()).then_some(owner.space)
    }

    fn private_submit(&mut self, cx: &mut Context<Self>) {
        let Some(space) = self.private_space(cx) else {
            return;
        };
        let Some(view) = self
            .temporary
            .as_mut()
            .filter(|v| v.opted_in && v.running.is_none())
        else {
            return;
        };
        let text = self.input.read(cx).text().to_string();
        if text.trim().is_empty() || self.input.read(cx).composing() {
            return;
        }
        if super::slash::Shortcut::read(&text).is_some() {
            view.problem = Some("Task commands aren’t available in private Ask. Nothing was sent.");
            cx.notify();
            return;
        }
        let (Some(a), Some(route)) = (agents::global(cx), view.route.clone()) else {
            return;
        };
        let request = Reviewed {
            space,
            agent: None,
            action: Action::Private,
            route: route.clone(),
            text: text.clone(),
            picture: None,
            history: view.messages.clone(),
        };
        let job = match a.update(cx, |a, cx| a.direct_output(request, cx)) {
            Err(e) => {
                view.problem = Some(e);
                cx.notify();
                return;
            }
            Ok(job) => job,
        };
        view.running = Some(job.stop.clone());
        view.problem = None;
        cx.spawn(async move |me, cx| {
            let reply = job.answer.await.unwrap_or(Err("Connection closed."));
            _ = me.update(cx, |v, cx| {
                if v.private_space(cx) != Some(space) {
                    return;
                }
                let Some(state) = v.temporary.as_mut().filter(|state| {
                    state
                        .running
                        .as_ref()
                        .is_some_and(|job_id| Arc::ptr_eq(job_id, &job.stop))
                }) else {
                    return;
                };
                state.running = None;
                if job.stop.cancelled()
                    || a.read(cx).output_route(Action::Private).as_ref() != Some(&route)
                {
                    state.problem =
                        Some("The model changed. Close this conversation and try again.");
                } else {
                    match reply {
                        Ok(ResultData::Text(answer)) => {
                            state.messages.push((text.clone(), answer));
                            v.clear = Some(text);
                            v.scroll.scroll_to_bottom();
                        }
                        Ok(_) => state.problem = Some("Unexpected result."),
                        Err(e) => state.problem = Some(e),
                    }
                }
                v.focus = true;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn private_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(v) = &self.temporary else {
            return div().into_any_element();
        };
        let t = Theme::of(true);
        self.input.update(cx, |input, cx| {
            input.set_colors(
                rgba(t.ink2).into(),
                rgba(t.ink).into(),
                rgba(type_size::SELECTION).into(),
            );
            if let Some(sent) = self.clear.take()
                && input.text() == sent
            {
                input.reset("".into(), window, cx);
            }
        });
        if std::mem::take(&mut self.focus) && v.opted_in {
            window.focus(&self.input.focus_handle(cx), cx);
        }
        let mut body = div()
            .id("private-ask")
            .relative()
            .children(woven_ui::probe::track("private-ask", "Private Ask"))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(26.))
            .gap(px(16.))
            .bg(rgba(t.page))
            .text_color(rgba(t.ink))
            .text_size(px(type_size::PROSE))
            .line_height(px(type_size::SUMMARY_LINE))
            .capture_key_down(cx.listener(|me, e: &KeyDownEvent, _, cx| {
                if me.input.read(cx).composing() {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "escape" => me.close(cx),
                    "enter" if !e.keystroke.modifiers.shift => me.private_submit(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                line().w_full().child(title("Private Ask")).child(
                    button("private-close", t, "Close and clear", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.close(cx))),
                ),
            );
        if !v.allowed {
            return body.child(div().flex().flex_col().max_w(px(455.)).gap(px(14.))
                .child(title("Private Ask is off"))
                .child(note(t, "Enable tasks and allow Private Ask in Task defaults. You’ll still choose whether to share each conversation."))
                .child(button("private-settings", t, "Open Task defaults", Weight::Quiet)
                    .on_press(cx.listener(|me, _, _, cx| me.show_settings(cx))))).into_any_element();
        }
        let Some(route) = &v.route else {
            return body
                .child(note(
                    t,
                    "Choose a default personal chat model in a regular window to use Private Ask.",
                ))
                .into_any_element();
        };
        body = body.child(note(t, format!("{} · {}", route.label(), route.base)));
        if !v.opted_in {
            return body.justify_center().child(div().max_w(px(455.)).flex_1().flex().flex_col().justify_center().gap(px(15.))
                .child(div().flex_none().text_size(px(type_size::HEADING)).font_weight(gpui::FontWeight::SEMIBOLD).child("Ask without saving a task"))
                .child("Only what you type and the previous turns in this conversation are sent. Your selected provider may keep requests and charge for usage.")
                .child(note(t,"No tools, page, files or memories. This conversation is cleared on close."))
                .child(button("private-start",t,"Use for this conversation",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                    if me.private_space(cx).is_some() && let Some(v)=me.temporary.as_mut(){
                        v.opted_in=true;me.focus=true;cx.notify();
                    }
                })))).into_any_element();
        }
        let busy = v.running.is_some();
        let log = self
            .selection
            .keys(div())
            .id("private-log")
            .w_full()
            .max_w(px(710.))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(px(15.));
        self.selection
            .begin_frame(rgba(type_size::SELECTION).into());
        let turns = v.messages.iter().enumerate().flat_map(|(i, (q, a))| {
            [
                div()
                    .flex_none()
                    .ml(px(32.))
                    .rounded(px(radius::ROW))
                    .bg(rgba(t.fill))
                    .p(px(11.))
                    .child(self.selection.text(i as u64 + 1, 0, q.clone())),
                div()
                    .flex_none()
                    .child(self.selection.text(i as u64 + 1, 1, a.clone())),
            ]
        });
        body.child(log.children(turns))
            .children(v.problem.map(|e| note(t, e)))
            .child(
                div()
                    .w_full()
                    .max_w(px(710.))
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(8.))
                    .child(field(t, "private-input", "Ask privately", &self.input))
                    .child(
                        line()
                            .justify_between()
                            .child(note(
                                t,
                                "Cleared when closed. Your provider may retain messages.",
                            ))
                            .when(busy, |row| {
                                row.child(
                                    button("private-stop", t, "Stop", Weight::Quiet).on_press(
                                        cx.listener(|me, _, _, cx| {
                                            if let Some(v) = me.temporary.as_mut() {
                                                v.stop();
                                                cx.notify();
                                            }
                                        }),
                                    ),
                                )
                            })
                            .when(!busy, |row| {
                                row.child(
                                    button("private-send", t, "Send", Weight::Quiet)
                                        .disabled(self.input.read(cx).text().trim().is_empty())
                                        .on_press(
                                            cx.listener(|me, _, _, cx| me.private_submit(cx)),
                                        ),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}
