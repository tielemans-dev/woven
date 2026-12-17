mod ocr;
mod summary;
use super::{
    Services,
    lock::{Lock, Locked},
    panels::*,
};
use crate::{
    agents::{
        self,
        timeline::{Change, DAYS, History, Period, Status},
    },
    local_store::{Error, Store},
};
use chrono::{Local, TimeZone};
use gpui::{AnyElement, Context, Entity, Render, Window, div, prelude::*, px};
pub(crate) use ocr::review_ocr;
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

pub(super) struct Timeline {
    services: Services,
    lock: Lock,
    domain: Entity<TextInput>,
    filter: Entity<TextInput>,
    owner: String,
    status: Option<Error>,
    expanded: Option<u64>,
    question: Option<(String, Confirm)>,
    limit: usize,
    review: Option<summary::Review>,
    clip: Option<std::rc::Rc<ocr::Review>>,
}
#[derive(Clone, Copy)]
enum Confirm {
    Clear(Period),
    Remember(u64),
    Text(bool),
    Days(u8),
    Searches,
    Ocr,
}
impl Confirm {
    fn prompt(self) -> &'static str {
        match self {
            Self::Clear(_) => {
                "Delete this part of your timeline? Copies you saved to Memories are separate."
            }
            Self::Remember(_) => {
                "Copy this visit to Memories? It will be stored outside encrypted history until you delete that memory."
            }
            Self::Text(true) => {
                "Save up to 1 KB of readable text per visit? Web pages can include personal information."
            }
            Self::Text(false) => {
                "Stop saving readable page text and remove past page excerpts? Separate searches and Lasso entries will stay."
            }
            Self::Searches => {
                "Until the timeline locks, save short searches you submit in the address or New Tab field when the matching results load. Searches can include personal information. No Ask prompts, drafts or web forms."
            }
            Self::Ocr => {
                "Until the timeline locks, offer to save text from a page area you select with Lasso. Recognition runs on this device. Review each selection before saving. Images are never kept."
            }
            Self::Days(_) => "Shorten retention and delete all older visits?",
        }
    }
    fn change(self) -> Change {
        match self {
            Self::Clear(p) => Change::Clear(p),
            Self::Remember(id) => Change::Remember(id),
            Self::Text(on) => Change::Text(on),
            Self::Days(d) => Change::Retention(d),
            Self::Searches => Change::Searches(true),
            Self::Ocr => Change::Ocr(true),
        }
    }
}

const NO_FIELD_FOCUS: &str = "This engine can’t tell when you’re in a web field, so readable page text isn’t saved. Visits keep domains only.";
fn skips(fields: bool) -> &'static str {
    if fields {
        "Saves the domain of the foreground page when it loads. Skips private windows, agent tabs, protected sites and active forms. Stored on this device. Sharing visits with a model requires your review each time."
    } else {
        "Saves the domain of the foreground page when it loads. Skips private windows, agent tabs and protected sites. Stored on this device. Sharing visits with a model requires your review each time."
    }
}
fn never_records(fields: bool) -> &'static str {
    if fields {
        "Never records keystrokes, form values or screenshots. Focusing a field removes recent excerpts for that tab."
    } else {
        "Never records keystrokes, form values or screenshots."
    }
}

impl Locked for Timeline {
    type Data = History;
    fn lock(&mut self) -> &mut Lock {
        &mut self.lock
    }
    fn ready(
        &mut self,
        profile: String,
        store: Store,
        data: History,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        let agent = agents::global(cx).ok_or("History is unavailable.")?;
        agent.update(cx, |a, cx| a.open_history(profile, store, data, cx))
    }
}
impl Timeline {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        let filter = input(cx, "Find visits", "Search site names and saved text");
        cx.observe(&filter, Self::filter_changed).detach();
        Self {
            services,
            lock: Lock::new(cx),
            domain: input(cx, "Excluded domain", "example.org"),
            filter,
            owner: String::new(),
            status: None,
            expanded: None,
            question: None,
            limit: 25,
            review: None,
            clip: None,
        }
    }
    fn filter_changed(&mut self, input: Entity<TextInput>, cx: &mut Context<Self>) {
        if self
            .review
            .as_ref()
            .is_some_and(|r| r.query != input.read(cx).text().trim().to_lowercase())
        {
            self.review = None;
        }
        self.limit = 25;
        cx.notify();
    }
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.clip = None;
        self.lock = Lock::new(cx);
        self.domain = input(cx, "Excluded domain", "example.org");
        self.filter = input(cx, "Find visits", "Search site names and saved text");
        cx.observe(&self.filter, Self::filter_changed).detach();
        self.review = None;
        self.owner.clear();
        self.question = None;
        self.expanded = None;
        self.status = None;
        self.limit = 25;
        cx.notify();
    }
    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        self.clip = None;
        let Some(a) = agents::global(cx) else { return };
        let space = self.services.app.front_space(cx);
        let message = match change {
            Change::Remember(_) => Some("Saved separately in Memories."),
            Change::SavePage => Some("Saved this site locally."),
            _ => None,
        };
        self.review = None;
        self.question = None;
        self.status = a
            .update(cx, |a, cx| a.change_history(space, &self.owner, change, cx))
            .err()
            .or(message);
        cx.notify();
    }
    fn ask(&mut self, label: String, action: Confirm, cx: &mut Context<Self>) {
        self.question = Some((label, action));
        self.status = None;
        cx.notify();
    }
    fn confirm(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some((label, confirm)) = &self.question else {
            return div().into_any_element();
        };
        let action = *confirm;
        panel(t)
            .child(heading(label.clone()))
            .child(note(t, action.prompt()))
            .child(
                line()
                    .justify_end()
                    .child(
                        button("history-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
                            |me, _, _, cx| {
                                me.question = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("history-confirm", t, "Confirm", Weight::Quiet).on_press(
                            cx.listener(move |me, _, _, cx| me.change(action.change(), cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
    fn page(
        &self,
        t: &'static Theme,
        data: &History,
        bytes: usize,
        error: Option<Error>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let name = agents::global(cx)
            .and_then(|a| {
                a.read(cx)
                    .profile_choices(agents::profiles::THREADS)
                    .into_iter()
                    .find(|(p, _)| p.folder == self.owner)
            })
            .map(|(p, _)| p.name)
            .unwrap_or_else(|| self.owner.clone());
        let paused = data.paused();
        let state = if error.is_some() {
            "Saving stopped".to_string()
        } else if paused {
            data.pause_label()
        } else {
            "On · Browser pages only".to_string()
        };
        let mut pause = line();
        if paused {
            pause = pause.child(
                button("history-resume", t, "Resume", Weight::Quiet)
                    .on_press(cx.listener(|me, _, _, cx| me.change(Change::Resume, cx))),
            );
        } else {
            pause = pause.child(title("Pause"));
            for (i, (period, label)) in Period::choices().into_iter().enumerate() {
                pause = pause.child(
                    button(
                        ("history-pause", i),
                        t,
                        if period == Period::All {
                            "Until resumed"
                        } else {
                            label
                        },
                        Weight::Plain,
                    )
                    .on_press(
                        cx.listener(move |me, _, _, cx| me.change(Change::Pause(period), cx)),
                    ),
                );
            }
        }
        let text = data.text;
        let fields = agents::global(cx).is_some_and(|a| a.read(cx).field_focus());
        let mut controls = panel(t)
            .child(line().child(heading(format!("{name}  ·  {state}"))).child(
                button("history-lock", t, "Lock and stop", Weight::Plain).on_press(cx.listener(
                    |me, _, window, cx| {
                        me.change(Change::Lock, cx);
                        fill(&me.filter, "", window, cx);
                        fill(&me.domain, "", window, cx);
                        me.expanded = None;
                    },
                )),
            ))
            .children(error.map(|e| note(t, e)))
            .child(note(t, skips(fields)))
            .child(pause)
            .child(
                ruled(t)
                    .child(title("Readable page text"))
                    .child(
                        button("history-save", t, "Save current page", Weight::Quiet)
                            .disabled(paused || error.is_some())
                            .on_press(cx.listener(|me, _, _, cx| me.change(Change::SavePage, cx))),
                    )
                    .child(
                        setting_switch(t, "history-text", "Readable page text", text).on_change(
                            cx.listener(move |me, _: &bool, _, cx| {
                                me.ask("Readable page text".into(), Confirm::Text(!text), cx)
                            }),
                        ),
                    ),
            )
            .children((!fields).then(|| note(t, NO_FIELD_FOCUS)))
            .child(note(t, never_records(fields)))
            .children(self.status.map(|s| note(t, s)));
        let searches = data.searches;
        controls = controls.child(ruled(t).child(title("Submitted web searches")).child(
            setting_switch(t, "history-searches", "Submitted web searches", searches).on_change(
                cx.listener(move |me, _: &bool, _, cx| {
                    if searches {
                        me.change(Change::Searches(false), cx);
                    } else {
                        me.ask("Save submitted searches?".into(), Confirm::Searches, cx);
                    }
                }),
            ),
        ));
        if crate::shell::quick::recognition_available() {
            let ocr = data.ocr;
            controls = controls.child(
                ruled(t)
                    .child(title("On-device text recognition in Lasso"))
                    .child(
                        setting_switch(
                            t,
                            "history-ocr",
                            "On-device text recognition in Lasso",
                            ocr,
                        )
                        .on_change(cx.listener(
                            move |me, _: &bool, _, cx| {
                                if ocr {
                                    me.change(Change::Ocr(false), cx);
                                } else {
                                    me.ask("Review text from Lasso?".into(), Confirm::Ocr, cx);
                                }
                            },
                        )),
                    ),
            );
        }
        if data.searches || data.ocr {
            controls=controls.child(note(t,"Extra permissions end on lock. To delete past entries, use Clear or remove a visit."));
        }
        if matches!(
            self.question,
            Some((_, Confirm::Text(_) | Confirm::Searches | Confirm::Ocr))
        ) {
            controls = controls.child(self.confirm(t, cx));
        }
        let mut retention = ruled(t).child(title("Keep visits"));
        for days in DAYS {
            let shorter = days < data.days;
            let name = if days == 1 {
                "1 day".to_owned()
            } else {
                format!("{days} days")
            };
            retention = retention.child(
                button(
                    ("history-days", days as usize),
                    t,
                    name.clone(),
                    if days == data.days {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if shorter {
                        me.ask(format!("Keep only {name}"), Confirm::Days(days), cx)
                    } else {
                        me.change(Change::Retention(days), cx)
                    }
                })),
            );
        }
        let mut clear = ruled(t).child(title("Clear"));
        for (i, (period, label)) in Period::choices().into_iter().enumerate() {
            clear = clear.child(
                button(("history-clear", i), t, label, Weight::Plain)
                    .disabled(data.visits.is_empty())
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.ask(
                            format!("Clear history · {label}"),
                            Confirm::Clear(period),
                            cx,
                        )
                    })),
            );
        }
        let mut manage=panel(t)
            .child(line().child(heading("Local history")).child(note(t,format!("{} {}  ·  {} KB encrypted",data.visits.len(),if data.visits.len()==1{"visit"}else{"visits"},bytes.div_ceil(1024)))))
            .child(retention).child(clear)
            .child(note(t,"Keeps up to 512 visits. Expired visits are removed while unlocked and on the next unlock."));
        if matches!(
            self.question,
            Some((_, Confirm::Days(_) | Confirm::Clear(_)))
        ) {
            manage = manage.child(self.confirm(t, cx));
        }
        let mut block = panel(t)
            .child(heading("Excluded sites"))
            .child(note(
                t,
                "Excluding a domain also deletes existing visits to it and its subdomains.",
            ))
            .child(
                line()
                    .child(div().flex_1().min_w_0().child(field(
                        t,
                        "history-domain",
                        "Excluded domain",
                        &self.domain,
                    )))
                    .child(
                        button("history-exclude", t, "Exclude and clear", Weight::Quiet).on_press(
                            cx.listener(|me, _, window, cx| {
                                let value = me.domain.read(cx).text().to_string();
                                me.change(Change::Exclude(value), cx);
                                if me.status.is_none() {
                                    fill(&me.domain, "", window, cx);
                                }
                            }),
                        ),
                    ),
            );
        for (i, host) in data.excluded.iter().enumerate() {
            let host = host.clone();
            block = block.child(ruled(t).child(title(host.clone())).child(
                button(("history-allow", i), t, "Allow", Weight::Quiet).on_press(
                    cx.listener(move |me, _, _, cx| me.change(Change::Allow(host.clone()), cx)),
                ),
            ));
        }
        let query = self.filter.read(cx).text().trim().to_lowercase();
        let mut dates = panel(t)
            .child(line().child(heading("Timeline")).when(
                !data.visits.is_empty() && self.review.is_none() && error.is_none(),
                |row| row.child(self.summary_button(t, cx)),
            ))
            .child(search_field(
                t,
                "history-search",
                "Find visits",
                &self.filter,
            ));
        if self.review.is_some() {
            dates = dates.child(self.summary_panel(t, cx));
        } else if !data.visits.is_empty() {
            dates=dates.child(note(t,"Summaries use up to 12 of the latest matching visits. Review and remove entries before sharing."));
        }
        let mut day = None;
        let mut count = 0;
        for v in data.visits.iter().rev() {
            if !v.matches(&query) {
                continue;
            }
            if count >= self.limit {
                dates = dates.child(
                    button("history-more", t, "Show more", Weight::Plain).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.limit += 25;
                            cx.notify();
                        },
                    )),
                );
                break;
            }
            let Some(when) = Local.timestamp_opt(v.at, 0).single() else {
                continue;
            };
            if day != Some(when.date_naive()) {
                day = Some(when.date_naive());
                dates = dates.child(note(t, when.format("%A, %B %e").to_string()));
            }
            let id = v.id;
            let open = self.expanded == Some(id);
            dates = dates.child(
                line()
                    .child(note(t, when.format("%H:%M").to_string()))
                    .child(title(v.label()))
                    .child(
                        button(
                            ("visit", count),
                            t,
                            if open { "Hide" } else { "Details" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.expanded = (!open).then_some(id);
                            me.question = None;
                            cx.notify();
                        })),
                    ),
            );
            if open {
                let domain = v.domain.clone();
                dates = dates
                    .child(note(
                        t,
                        if v.excerpt.is_empty() {
                            "Site name only".to_string()
                        } else {
                            v.excerpt.clone()
                        },
                    ))
                    .child(
                        line()
                            .justify_end()
                            .child(button("visit-remove", t, "Delete", Weight::Plain).on_press(
                                cx.listener(move |me, _, _, cx| me.change(Change::Remove(id), cx)),
                            ))
                            .child(
                                button("visit-save", t, "Save as memory…", Weight::Quiet).on_press(
                                    cx.listener(move |me, _, _, cx| {
                                        me.ask(domain.clone(), Confirm::Remember(id), cx)
                                    }),
                                ),
                            ),
                    );
                if matches!(self.question,Some((_,Confirm::Remember(v))) if v==id) {
                    dates = dates.child(self.confirm(t, cx));
                }
            }
            count += 1;
        }
        if count == 0 {
            dates = dates.child(note(
                t,
                if query.is_empty() {
                    "No visits yet."
                } else {
                    "No matching visits."
                },
            ));
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(14.))
            .child(controls)
            .child(manage)
            .child(block)
            .child(dates)
            .into_any_element()
    }
}
impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let Some(a) = agents::global(cx) else {
            self.clip = None;
            return note(t, "History is unavailable.").into_any_element();
        };
        let space = self.services.app.front_space(cx);
        let Ok(profile) = a.read(cx).library_profile(space) else {
            if !self.owner.is_empty() || self.clip.is_some() {
                self.close(cx);
            }
            return note(t, "Open a regular window to manage local history.").into_any_element();
        };
        if self.owner != profile {
            if !self.owner.is_empty() {
                self.close(cx);
            }
            self.owner = profile.clone();
        }
        self.invalidate_summary(a.read(cx), space);
        if let Some(panel) = self.ocr_panel(t, cx) {
            return panel;
        }
        match a.read(cx).history_status(&profile){
            Ok(Status::Locked(path))=>self.lock.show(t,&profile,path,"Context Awareness","Save a history of sites you visit in this browser on this device. It starts with domain names only. Unlock it after each restart to resume capture. Other apps and private pages stay out.",cx),
            Ok(Status::Elsewhere(folder))=>{
                let name=a.read(cx).local_profile_name(folder);
                let folder=folder.to_owned();
                panel(t)
                    .child(title(format!("Timeline open in {name}")))
                    .child(note(t,"Visits in this profile aren’t being recorded. Lock the other timeline before starting here."))
                    .child(button("history-lock-other",t,"Lock and stop",Weight::Plain).on_press(cx.listener(move|_,_,_,cx|{
                        if let Some(a)=agents::global(cx)
                            && matches!(a.read(cx).history_status(&profile),Ok(Status::Elsewhere(current)) if current==folder){
                            a.update(cx,|v,cx|v.lock_history(cx));
                        }
                    }))).into_any_element()
            }
            Ok(Status::Ready(data,size,error))=>self.page(t,data,size,error,cx),
            Err(error)=>note(t,error).into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_claims_show_only_when_the_engine_reports_field_focus() {
        assert!(skips(true).contains("and active forms"));
        assert!(!skips(false).contains("forms"));
        assert!(never_records(true).contains("Focusing a field removes recent excerpts"));
        assert!(!never_records(false).contains("Focusing"));
    }
}
