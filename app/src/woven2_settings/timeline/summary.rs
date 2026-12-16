use super::*;
use crate::agents::{
    Agents,
    library::{Edit, Kind},
    model::http::Cancel,
    outputs::{Action, ResultData, Reviewed, Route},
    timeline::Visit,
};
use gpui::AppContext;
use std::sync::Arc;

pub(super) struct Review {
    space: u64,
    pub(super) query: String,
    visits: Vec<Visit>,
    route: Option<Route>,
    running: Option<Arc<Cancel>>,
    result: Option<Entity<TextInput>>,
    name: Option<Entity<TextInput>>,
    error: Option<Error>,
}
impl Drop for Review {
    fn drop(&mut self) {
        if let Some(job) = self.running.take() {
            job.cancel();
        }
    }
}

impl Review {
    fn matches(&self, a: &Agents, owner: &str, space: u64) -> bool {
        self.space == space
            && a.library_profile(space).as_deref() == Ok(owner)
            && matches!(a.history_status(owner),Ok(Status::Ready(h,_,None)) if h.reviewed(&self.visits))
            && a.output_route(Action::Summary) == self.route
    }
    fn text(&self) -> String {
        self.visits
            .iter()
            .map(Visit::summary_text)
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

impl Timeline {
    pub(super) fn invalidate_summary(&mut self, a: &Agents, space: u64) {
        if self
            .review
            .as_ref()
            .is_some_and(|r| !r.matches(a, &self.owner, space))
        {
            self.review = None;
            self.status = Some("The visits or model changed. Review the timeline again.");
        }
    }

    fn review_summary(&mut self, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.services.app.front_space(cx);
        let agents = a.read(cx);
        if agents.library_profile(space).ok().as_ref() != Some(&self.owner) {
            return;
        }
        let Ok(Status::Ready(data, _, None)) = agents.history_status(&self.owner) else {
            return;
        };
        let query = self.filter.read(cx).text().trim().to_lowercase();
        let visits = data
            .visits
            .iter()
            .rev()
            .filter(|v| v.matches(&query))
            .take(12)
            .cloned()
            .collect::<Vec<_>>();
        if !data.reviewed(&visits) {
            self.status = Some("No current visits match this search.");
            cx.notify();
            return;
        }
        self.review = Some(Review {
            space,
            query,
            visits,
            route: agents.output_route(Action::Summary),
            running: None,
            result: None,
            name: None,
            error: None,
        });
        self.question = None;
        self.status = None;
        cx.notify();
    }

    fn summarize(&mut self, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.services.app.front_space(cx);
        self.invalidate_summary(a.read(cx), space);
        let Some(review) = self.review.as_mut() else {
            cx.notify();
            return;
        };
        if review.running.is_some() || review.result.is_some() {
            return;
        }
        let Some(route) = review.route.clone() else {
            return;
        };
        let request = Reviewed {
            space,
            action: Action::Summary,
            route: route.clone(),
            text: review.text(),
            agent: None,
            picture: None,
            history: Vec::new(),
        };
        let job = match a.update(cx, |agents, cx| agents.direct_output(request, cx)) {
            Ok(job) => job,
            Err(e) => {
                review.error = Some(e);
                cx.notify();
                return;
            }
        };
        let stop = job.stop.clone();
        review.running = Some(job.stop);
        review.error = None;
        cx.spawn(async move |me, cx| {
            let response = job.answer.await.unwrap_or(Err("Connection closed."));
            _ = me.update(cx, |me, cx| {
                let now = me.services.app.front_space(cx);
                me.invalidate_summary(a.read(cx), now);
                let Some(review) = me.review.as_mut().filter(|review| {
                    review
                        .running
                        .as_ref()
                        .is_some_and(|s| Arc::ptr_eq(s, &stop))
                }) else {
                    return;
                };
                review.running = None;
                if stop.cancelled() {
                    review.error = Some("Summary cancelled.");
                } else {
                    match response {
                        Ok(ResultData::Text(body)) => {
                            review.result = Some(cx.new(|cx| {
                                TextInput::new("Edit the summary…", cx)
                                    .spoken("Timeline summary")
                                    .multi_line(8)
                                    .with_draft(body.into())
                                    .with_history()
                            }));
                        }
                        Ok(_) => review.error = Some("The model did not return a text summary."),
                        Err(e) => review.error = Some(e),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_summary(&mut self, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.services.app.front_space(cx);
        self.invalidate_summary(a.read(cx), space);
        let Some(review) = self.review.as_mut() else {
            cx.notify();
            return;
        };
        let (Some(name), Some(body)) = (&review.name, &review.result) else {
            return;
        };
        if name.read(cx).composing() || body.read(cx).composing() {
            return;
        }
        let change = Edit::Save {
            original: None,
            kind: Kind::Memory,
            name: name.read(cx).text().to_owned(),
            body: body.read(cx).text().to_owned(),
            project: None,
            memory: String::new(),
        };
        match a.update(cx, |agents, cx| {
            agents.edit_library(space, &self.owner, change, cx)
        }) {
            Ok(_) => {
                self.review = None;
                self.status = Some("Saved separately in Memories.");
            }
            Err(e) => review.error = Some(e),
        }
        cx.notify();
    }

    pub(super) fn summary_panel(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some(review) = &self.review else {
            return div().into_any_element();
        };
        let working = review.running.is_some();
        let mut view = panel(t).child(
            line()
                .child(title(if working {
                    "Summarizing…"
                } else if review.result.is_some() {
                    "Timeline summary"
                } else {
                    "Review visits"
                }))
                .child(
                    button(
                        "history-review-cancel",
                        t,
                        if working { "Stop" } else { "Close" },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        me.review = None;
                        cx.notify();
                    })),
                ),
        );
        if let Some(error) = review.error {
            view = view.child(note(t, error));
        }
        let Some(route) = &review.route else {
            return view
                .child(note(
                    t,
                    concat!(
                        "Choose a Light model in Settings → Models to summarize visits. ",
                        env!("PRODUCT_TITLE"),
                        " won’t use another model in its place."
                    ),
                ))
                .into_any_element();
        };
        let local = route.loopback();
        view = view
            .child(title(route.label()))
            .child(note(t, route.base.clone()));
        if let Some(result) = &review.result {
            view = view.child(field(
                t,
                "history-summary-result",
                "Editable summary",
                result,
            ));
            if let Some(name) = &review.name {
                view=view.child(field(t,"history-summary-name","Name for this memory",name))
                    .child(note(t,"This saves a separate note outside encrypted history. Clearing your timeline won’t delete that note."))
                    .child(line().justify_end()
                        .child(button("history-summary-back",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{
                            if let Some(review)=&mut me.review{review.name=None;review.error=None;}cx.notify();
                        }))).child(button("history-summary-save",t,"Save memory",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.save_summary(cx)))));
            } else {
                view = view.child(line().justify_end().child(
                    button("history-summary-keep", t, "Save as memory…", Weight::Quiet).on_press(
                        cx.listener(|me, _, _, cx| {
                            if let Some(review) = &mut me.review {
                                let title = Local::now()
                                    .format("Timeline / %Y-%m-%d %H-%M-%S")
                                    .to_string();
                                review.name = Some(cx.new(|cx| {
                                    TextInput::new("Name this memory", cx)
                                        .spoken("Name for this memory")
                                        .with_text(title.into())
                                }));
                            }
                            cx.notify();
                        }),
                    ),
                ));
            }
        } else {
            let count = review.visits.len();
            let label = if local {
                "Send to local endpoint"
            } else {
                "Send to provider"
            };
            let detail = if local {
                "Check your local service’s privacy settings."
            } else {
                "Your provider may store this text or charge for use."
            };
            view=view.child(note(t,format!("Only the entries below will be shared. No tools or other history are included. {detail}")))
                .child(div().id("history-sources").max_h(px(205.)).overflow_y_scroll().flex().flex_none().flex_col().gap(px(8.))
                    .children(review.visits.iter().enumerate().map(|(i,visit)|{
                        let id=visit.id;
                        line().items_start().child(note(t,visit.summary_text()).flex_1()).when(count>1&&!working,|row|row
                            .child(button(("history-omit",i),t,"Remove",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|{
                                if let Some(review)=&mut me.review && review.running.is_none() && review.visits.len()>1{
                                    review.visits.retain(|v|v.id!=id);cx.notify();
                                }
                            }))))
                    })))
                .when(!working,|view|view.child(line().justify_end()
                    .child(button("history-summary-send",t,label,Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.summarize(cx))))));
        }
        view.into_any_element()
    }

    pub(super) fn summary_button(
        &self,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        button("history-recall", t, "Summarize…", Weight::Quiet)
            .on_press(cx.listener(|me, _, _, cx| me.review_summary(cx)))
    }
}
