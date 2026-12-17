use super::*;
use crate::agents::{
    library::consolidation::{Plan, Status},
    outputs::Route,
};

#[derive(Default)]
pub(super) struct Combine {
    selected: Vec<Pick>,
    route: Option<Route>,
    delay: i64,
    plan: Option<Plan>,
    editing: Option<String>,
}

impl LibraryView {
    pub(super) fn combine_button(
        &self,
        t: &'static Theme,
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let text = match agents
            .planned_notes(self.space(cx))
            .map(|(_, status)| status)
        {
            None => "Combine notes…",
            Some(Status::Running) => "Combining…",
            Some(Status::Scheduled) => "Scheduled draft",
            Some(Status::Stopped(_)) => "Check draft",
            Some(Status::Ready(_)) => "Review draft",
        };
        button("memory-combine", t, text, Weight::Quiet)
            .on_press(cx.listener(|me, _, _, cx| me.go(Page::Combine, cx)))
            .into_any_element()
    }

    fn review_combination(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(owner), Some(route)) = (
            agents::global(cx),
            self.owner.as_deref(),
            self.combine.route.clone(),
        ) else {
            return;
        };
        let at = chrono::Utc::now().timestamp() + self.combine.delay;
        self.error = None;
        match a.read(cx).review_notes(
            self.space(cx),
            owner,
            route,
            self.combine.selected.clone(),
            at,
        ) {
            Ok(plan) => self.combine.plan = Some(plan),
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }
    fn start_combination(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(owner), Some(plan)) = (
            agents::global(cx),
            self.owner.as_deref(),
            self.combine.plan.take(),
        ) else {
            return;
        };
        let space = self.space(cx);
        match a.update(cx, |agents, cx| {
            agents.consolidate_notes(space, owner, plan, cx)
        }) {
            Ok(()) => self.go(Page::Combine, cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn discard_combination(&mut self, id: &str, cx: &mut Context<Self>) {
        let (Some(a), Some(owner)) = (agents::global(cx), self.owner.as_deref()) else {
            return;
        };
        let space = self.space(cx);
        match a.update(cx, |agents, cx| agents.discard_draft(space, owner, id, cx)) {
            Ok(()) => self.go(Page::List, cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn save_combination(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(owner), Some(id)) = (
            agents::global(cx),
            self.owner.as_deref(),
            self.combine.editing.as_deref(),
        ) else {
            return;
        };
        if self.body.read(cx).composing() || self.name.read(cx).composing() {
            return;
        }
        let name = self.name.read(cx).text().to_string();
        let body = self.body.read(cx).text().to_string();
        let space = self.space(cx);
        match a.update(cx, |agents, cx| {
            agents.keep_draft(space, owner, id, name, body, cx)
        }) {
            Ok(pick) => self.go(Page::Inspect(pick.id), cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    pub(super) fn combine_page(
        &mut self,
        t: &'static Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let space = self.space(cx);
        let mut card = panel(t).child(
            line()
                .child(
                    button("combine-back", t, "‹ Memories", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.go(Page::List, cx))),
                )
                .child(title("Combine notes")),
        );
        let Some(a) = agents::global(cx) else {
            return card.into_any_element();
        };
        let agents = a.read(cx);
        if !agents.memories_on(space) {
            return card
                .child(note(t, "Memories in Ask are off."))
                .into_any_element();
        }
        if let Some((plan, status)) = agents.planned_notes(space) {
            let id = plan.id.clone();
            let caption = match status {
                Status::Scheduled => "Cancel schedule",
                Status::Running => "Stop",
                Status::Ready(_) => "Discard",
                Status::Stopped(_) => "Dismiss",
            };
            let action = button("combine-discard", t, caption, Weight::Plain)
                .on_press(cx.listener(move |me, _, _, cx| me.discard_combination(&id, cx)));
            card = card
                .child(line().child(title(plan.route.label())).child(action))
                .child(note(
                    t,
                    plan.notes
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" · "),
                ));
            return match status{
                Status::Scheduled=>card.child(note(t,format!("Scheduled once for {}. Changing a selected note or turning off memories cancels this run.",time(plan.at)))),
                Status::Running=>card.child(note(t,"Preparing a draft locally…")),
                Status::Stopped(reason)=>card.child(note(t,reason)),
                Status::Ready(text)=>{
                    if self.combine.editing.as_deref()!=Some(&plan.id){
                        let body=text.to_owned();
                        self.combine.editing=Some(plan.id.clone());
                        fill(&self.name,"",window,cx);
                        fill(&self.body,&body,window,cx);
                    }
                    card.child(note(t,"Review the draft and give it a name. Save creates a separate note and leaves the originals in place. Unsaved drafts close when you quit."))
                        .child(field(t,"combine-name","New note name",&self.name))
                        .child(field(t,"combine-body","Review draft",&self.body))
                        .child(line().child(button("combine-save",t,"Save new note",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.save_combination(cx)))))
                }
            }.into_any_element();
        }
        if let Some(plan) = &self.combine.plan {
            card=card.child(title(plan.route.label())).child(note(t,plan.route.base.clone()))
                .child(note(t,concat!(env!("PRODUCT_TITLE"), " will send only the text below to this local server. No tools or automatic edits. Check whether your server forwards requests elsewhere.")));
            let mut rows = div()
                .id("combine-reading")
                .max_h(px(240.))
                .overflow_y_scroll();
            for pick in &plan.notes {
                let Ok(text) = agents.material(space, pick) else {
                    return card
                        .child(note(
                            t,
                            "A note changed. Return to Memories and choose again.",
                        ))
                        .into_any_element();
                };
                rows = rows
                    .child(title(pick.name.clone()))
                    .child(note(t, text.to_owned()));
            }
            let scheduled = self.combine.delay > 0;
            return card.child(rows)
                .when(scheduled,|el|el.child(note(t,format!(concat!("Once at {} local time, or the next time ", env!("PRODUCT_NAME"), " is open within 24 hours. If this model is unavailable, the run stops."),time(plan.at)))))
                .child(line().child(button("combine-edit",t,"Back",Weight::Plain)
                    .on_press(cx.listener(|me,_,_,cx|{me.combine.plan=None;cx.notify();})))
                    .child(button("combine-confirm",t,if scheduled{"Schedule once"}else{"Run locally"},Weight::Quiet)
                        .on_press(cx.listener(|me,_,_,cx|me.start_combination(cx))))).into_any_element();
        }
        let choices = agents.local_memory_models();
        card=card.child(note(t,"Select two to eight personal notes. A local model will suggest a new note for you to review."))
            .child(title("Local model"));
        if choices.is_empty() {
            return card.child(note(t,"Connect a compatible model on this device in Settings → Models. Use a loopback address such as 127.0.0.1. Remote models are excluded.")).into_any_element();
        }
        let mut models = line().flex_wrap();
        for (i, route) in choices.into_iter().enumerate() {
            let active = self.combine.route.as_ref() == Some(&route);
            models = models.child(
                button(
                    ("combine-model", i),
                    t,
                    route.label(),
                    if active { Weight::Quiet } else { Weight::Plain },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.combine.route = Some(route.clone());
                    me.error = None;
                    cx.notify();
                })),
            );
        }
        let mut timing = line().flex_wrap();
        for (i, (delay, label)) in [(0, "Now"), (3600, "In an hour"), (86400, "Tomorrow")]
            .into_iter()
            .enumerate()
        {
            timing = timing.child(
                button(
                    ("combine-when", i),
                    t,
                    label,
                    if delay == self.combine.delay {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.combine.delay = delay;
                    cx.notify();
                })),
            );
        }
        card = card
            .child(models)
            .child(timing)
            .child(
                line()
                    .child(title(format!("{} selected", self.combine.selected.len())))
                    .child(
                        button("combine-review", t, "Review…", Weight::Quiet)
                            .disabled(
                                self.combine.route.is_none() || self.combine.selected.len() < 2,
                            )
                            .on_press(cx.listener(|me, _, _, cx| me.review_combination(cx))),
                    ),
            )
            .child(search_field(
                t,
                "combine-search",
                "Search notes",
                &self.filter,
            ));
        let query = self.filter.read(cx).text();
        let entries = agents.library(space).unwrap_or_default();
        let mut count = 0;
        for (i, entry) in entries
            .iter()
            .filter(|e| {
                e.kind == Kind::Memory
                    && !e.current.archived
                    && (self.combine.selected.contains(&e.pick()) || e.matches(query))
            })
            .take(40)
            .enumerate()
        {
            count += 1;
            let pick = entry.pick();
            let used = self.combine.selected.contains(&pick);
            card = card.child(
                ruled(t).child(title(pick.name.clone())).child(
                    button(
                        ("combine-note", i),
                        t,
                        if used { "Remove" } else { "Add" },
                        if used { Weight::Quiet } else { Weight::Plain },
                    )
                    .disabled(!used && self.combine.selected.len() >= 8)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        if used {
                            me.combine.selected.retain(|p| p != &pick);
                        } else if me.combine.selected.len() < 8 {
                            me.combine.selected.push(pick.clone());
                        }
                        me.error = None;
                        cx.notify();
                    })),
                ),
            );
        }
        card.when(count == 0, |el| {
            el.child(note(t, "There are no matching notes."))
        })
        .into_any_element()
    }
}
