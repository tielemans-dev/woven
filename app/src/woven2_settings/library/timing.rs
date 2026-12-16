use super::*;
use crate::agents::library::routines::{Automation, Limits, Model, Repeat, Rule, WorkerReview};
use crate::agents::task::TaskAction;
use crate::tokens::radius;
use chrono::{Local, Utc};

pub(super) struct TimerEditor {
    when: Entity<TextInput>,
    source: Entity<TextInput>,
    limits: Limits,
    pub(super) memory: Entity<TextInput>,
    pub(super) compare: bool,
    repeat: Repeat,
    utc: bool,
    model: Option<Model>,
    pub(super) state: Option<Option<Approval>>,
    pub(super) worker: Option<WorkerReview>,
}
#[derive(Clone)]
pub(super) struct Approval {
    limits: Limits,
    rule: Rule,
    model: Model,
    revision: Pick,
    project: Option<u64>,
}

impl TimerEditor {
    pub fn new(cx: &mut Context<LibraryView>) -> Self {
        let when = input(cx, "Schedule", "Enter date or time");
        cx.observe(&when, |_, _, cx| cx.notify()).detach();
        let source = input(
            cx,
            "Local event source",
            "Source and account, e.g. Builds work",
        );
        cx.observe(&source, |_, _, cx| cx.notify()).detach();
        let memory = cx.new(|cx| {
            TextInput::new("Details to keep for future runs", cx)
                .spoken("Routine memory")
                .multi_line(4)
                .with_history()
        });
        Self {
            when,
            source,
            limits: Limits::default(),
            memory,
            compare: false,
            repeat: Repeat::Daily,
            utc: false,
            model: None,
            state: None,
            worker: None,
        }
    }
}
fn date(sec: i64) -> String {
    chrono::DateTime::<Utc>::from_timestamp(sec, 0)
        .map(|d| {
            d.with_timezone(&Local)
                .format("%a %e %b · %H:%M %Z")
                .to_string()
        })
        .unwrap_or_default()
}
impl LibraryView {
    fn remember_run(
        &mut self,
        pick: &Pick,
        run: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.space(cx);
        let agents = a.read(cx);
        if agents.library_profile(space).ok() != self.owner {
            return;
        }
        let Some(entry) = agents.library(space).ok().and_then(|list| {
            list.iter()
                .find(|e| e.pick() == *pick && !e.current.archived)
        }) else {
            return;
        };
        let Some(row) = agents
            .routine_runs(space, &entry.id)
            .into_iter()
            .find(|r| r.id == run && r.task.is_some() && !r.clipped && !r.text.trim().is_empty())
        else {
            return;
        };
        let memory = format!("{}\n\n{}", entry.current.memory, row.text);
        let entry = entry.clone();
        self.edit(
            Some(&entry),
            &entry.current.name,
            &entry.current.body,
            window,
            cx,
        );
        fill(&self.timer.memory, memory.trim(), window, cx);
        window.focus(&self.timer.memory.focus_handle(cx), cx);
        cx.notify();
    }

    fn configure_timer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else { return };
        let space = self.space(cx);
        let agents = a.read(cx);
        let saved = agents
            .schedule(space, id)
            .filter(|s| s.rule.repeat != Repeat::Manual);
        let rule = saved.map(|s| s.rule.clone()).unwrap_or(Rule {
            at: "09:00".to_string(),
            ..Default::default()
        });
        self.timer.limits = saved.map(|s| s.limits).unwrap_or_default();
        self.timer.repeat = rule.repeat;
        self.timer.utc = rule.utc;
        self.timer.model = saved.map(|s| s.model.clone()).or_else(|| {
            let preferred = agents.connections().preferred.as_ref()?;
            agents
                .routine_models()
                .into_iter()
                .find(|m| m.source == preferred.0 && m.model == preferred.1)
        });
        self.timer.state = Some(None);
        self.error = None;
        let event = rule.repeat == Repeat::Event;
        fill(
            &self.timer.when,
            if event { "09:00" } else { &rule.at },
            window,
            cx,
        );
        fill(
            &self.timer.source,
            if event { &rule.at } else { "" },
            window,
            cx,
        );
        cx.notify();
    }
    fn change_timer(&mut self, pick: &Pick, choice: Option<Approval>, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else { return };
        let space = self.space(cx);
        if a.read(cx).library_profile(space).ok() != self.owner {
            return;
        }
        let result = a.update(cx, |a, cx| {
            a.set_schedule(
                space,
                pick,
                choice.map(|r| Automation {
                    rule: r.rule,
                    model: r.model,
                    project: r.project,
                    limits: r.limits,
                }),
                cx,
            )
        });
        self.error = result.err();
        if self.error.is_none() {
            self.timer.state = None;
        }
        cx.notify();
    }
    pub(super) fn timing(
        &self,
        t: &'static Theme,
        entry: &Entry,
        project: Option<&Entry>,
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let space = self.space(cx);
        let state = agents.schedule(space, &entry.id);
        let mut card = panel(t);
        if let Some(review) = &self.timer.worker {
            let device = &review.worker;
            let current = entry.pick() == review.entry
                && agents
                    .review_worker_run(space, &review.entry, &device.id)
                    .as_ref()
                    == Ok(review);
            let name = format!("Run once on {}?", device.name);
            let destination = format!(
                "{} · {} profile · {}",
                device.address, device.profile, device.status.model
            );
            let expires = date(device.expires as i64);
            return card.child(title(name)).child(note(t,destination))
                .child(note(t,format!("{} · Pairing ends {expires}",review.limits.describe())))
                .child(note(t,"This sends only the text below. The worker and its model server can keep a copy. No browser sessions, file access or tools are shared. Your result will be saved here."))
                .child(title("Instructions"))
                .child(note(t,review.instructions()))
                .child(title("Prompt and saved reference text"))
                .child(div().id("worker-review-text").w_full().min_w_0().flex_none()
                    .max_h(px(210.)).overflow_y_scroll().bg(rgba(t.page)).rounded(px(radius::CONTROL)).p(px(9.)).child(note(t,review.prompt.clone())))
                .when(!current,|card|card.child(note(t,"The routine or the worker changed. Cancel and review this run again.")))
                .child(line().justify_end()
                    .child(button("worker-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{
                        me.timer.worker=None;me.error=None;cx.notify();
                    })))
                    .child(button("worker-run",t,"Send and run once",Weight::Quiet).disabled(!current).on_press(cx.listener(|me,_,_,cx|{
                        let Some(review)=me.timer.worker.take() else{return;};
                        let Some(a)=agents::global(cx)else{return;};
                        let space=me.space(cx);
                        if a.read(cx).library_profile(space).ok()!=me.owner{return;}
                        me.error=a.update(cx,|v,cx|v.approve_worker_run(space,&review,cx)).err();
                        cx.notify();
                    })))).into_any_element();
        }
        if let Some(review) = &self.timer.state {
            let models = agents.routine_models();
            if let Some(a) = review {
                let approval = a.clone();
                let event = a.rule.repeat == Repeat::Event;
                let next = a.rule.next(Utc::now().timestamp());
                let when = if event {
                    a.rule.describe()
                } else {
                    format!(
                        "{} · {}",
                        a.rule.describe(),
                        next.as_ref().map_or_else(|e| e.to_string(), |s| date(*s))
                    )
                };
                let profile = agents.local_profile_name(self.owner.as_deref().unwrap_or_default());
                card=card.child(title("Allow automatic runs on this computer?"))
                    .child(note(t,format!("{profile} profile · {when}")))
                    .child(note(t,a.limits.describe()))
                    .child(title(a.model.label.clone()))
                    .child(note(t,a.model.origin.clone()))
                    .child(note(t,"Each run sends the saved prompt, routine memory and any linked project instructions to this provider. The provider may charge for use."))
                    .when(event,|card|card
                        .child(note(t,"Allow one named source to start this routine for 30 days, including after a restart. Apps running as you can also use its local connection file. No inbox is connected. The sender supplies a delivery key and receives only the run status."))
                        .child(note(t,if cfg!(target_os="macos"){concat!("Locking this Mac revokes access. Keep ", env!("PRODUCT_TITLE"), " open. Events are never queued or sent to another computer.")}else{concat!("Keep ", env!("PRODUCT_TITLE"), " open. Events are never queued or sent to another computer.")})))
                    .when(!event,|card|card.child(note(t,concat!("Keep ", env!("PRODUCT_TITLE"), " open. Missed scheduled runs combine into one when it resumes."))))
                    .when(state.is_some_and(|s|s.trigger.is_some()),|card|card.child(note(t,"Enabling this setup revokes the existing event connection.")))
                    .child(note(t,"Each run starts a separate text-only task. No browser, desktop, folder, sign-in or command access. Editing the routine or project pauses the schedule."))
                    .when(!entry.current.memory.is_empty(),|card|card.child(div().id("timer-review-memory").max_h(px(100.)).overflow_y_scroll()
                        .child(note(t,format!("Routine memory · {}",entry.current.memory)))))
                    .when_some(project,|card,project|card.child(div().id("timer-instructions").max_h(px(112.)).overflow_y_scroll()
                        .child(note(t,format!("{} · {}",project.current.name,project.current.body)))))
                    .child(line()
                        .child(button("timer-previous",t,"Back",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.timer.state=Some(None);cx.notify();})))
                        .child(button("timer-confirm",t,if event{"Enable trigger"}else{"Enable schedule"},Weight::Quiet).disabled((!event && next.is_err()) || !models.contains(&a.model))
                            .on_press(cx.listener(move|me,_,_,cx|me.change_timer(&approval.revision,Some(approval.clone()),cx)))));
            } else {
                let event = self.timer.repeat == Repeat::Event;
                let input = if event {
                    &self.timer.source
                } else {
                    &self.timer.when
                };
                let rule = Rule {
                    repeat: self.timer.repeat,
                    utc: !event && self.timer.utc,
                    at: input.read(cx).text().trim().to_string(),
                };
                let now = Utc::now().timestamp();
                let first = if event {
                    agents::local_access::client_name(&rule.at).map(|_| now)
                } else {
                    rule.next(now)
                };
                let mut times = Vec::new();
                let mut cursor = now;
                for _ in 0..3 {
                    let Ok(next) = rule.next(cursor) else {
                        break;
                    };
                    times.push(date(next));
                    cursor = next;
                }
                let allowed = self.timer.model.as_ref().filter(|m| models.contains(m));
                let candidate = allowed.map(|model| Approval {
                    limits: self.timer.limits,
                    rule: rule.clone(),
                    model: model.clone(),
                    revision: entry.pick(),
                    project: project.map(|p| p.current.number),
                });
                let zone = if rule.utc { "UTC" } else { "Local time" };
                card=card.child(line().child(title("Run on this computer"))
                    .child(button("timer-close",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.timer.state=None;me.error=None;cx.notify();}))))
                    .child(line().flex_wrap().children(Repeat::ALL.into_iter().enumerate().map(|(i,freq)|{
                        button(("timer-frequency",i),t,freq.label(),if freq==rule.repeat{Weight::Quiet}else{Weight::Plain})
                            .on_press(cx.listener(move|me,_,_,cx|{me.timer.repeat=freq;cx.notify();}))
                    })))
                    .child(note(t,rule.repeat.hint()))
                    .when(event,|card|card.child(field(t,"timer-source","Source and account",&self.timer.source)))
                    .when(!event,|card|card.child(line().child(div().min_w_0().flex_1().child(field(t,"timer-time","Date and time",&self.timer.when)))
                        .when(rule.repeat!=Repeat::Interval,|el|el.child(button("timer-zone",t,zone,Weight::Quiet)
                            .on_press(cx.listener(|me,_,_,cx|{me.timer.utc=!me.timer.utc;cx.notify();}))))))
                    .child(note(t,first.map_or_else(|e|e.to_owned(),|_|if event{"One local connection per routine. Choose which events to send in the sending app.".to_owned()}else{format!("Next runs in local time · {}",times.join("    "))})))
                    .child(line().flex_wrap().child(title("Runs per 24 hours")).children(Limits::COUNTS.into_iter().enumerate().map(|(i,count)|{
                        button(("timer-count",i),t,count.to_string(),if count==self.timer.limits.per_day{Weight::Quiet}else{Weight::Plain})
                            .on_press(cx.listener(move|me,_,_,cx|{me.timer.limits.per_day=count;cx.notify();}))
                    })))
                    .child(line().flex_wrap().child(title("Time per run")).children(Limits::MINUTES.into_iter().enumerate().map(|(i,minutes)|{
                        button(("timer-limit",i),t,format!("{minutes} min"),if minutes==self.timer.limits.minutes{Weight::Quiet}else{Weight::Plain})
                            .on_press(cx.listener(move|me,_,_,cx|{me.timer.limits.minutes=minutes;cx.notify();}))
                    })))
                    .child(title("Model"))
                    .when(models.is_empty(),|el|el.child(note(t,"Connect a personal model under Models first.")))
                    .child(div().id("timer-models").flex().flex_none().flex_col().items_start().max_h(px(140.)).overflow_y_scroll()
                        .children(models.iter().cloned().enumerate().map(|(i,m)|{
                            button(("timer-model",i),t,m.label.clone(),if Some(&m)==allowed{Weight::Quiet}else{Weight::Plain})
                                .on_press(cx.listener(move|me,_,_,cx|{me.timer.model=Some(m.clone());cx.notify();}))
                        })))
                    .child(line().child(note(t,"Text only · no tools"))
                        .child(button("timer-review",t,if event{"Review trigger"}else{"Review schedule"},Weight::Quiet).disabled(input.read(cx).composing() || candidate.is_none() || first.is_err())
                            .on_press(cx.listener(move|me,_,_,cx|{me.timer.state=Some(candidate.clone());cx.notify();}))));
            }
            return card.into_any_element();
        }
        let runs = agents.routine_runs(space, &entry.id);
        let status = match state {
            _ if runs.first().is_some_and(|r| r.can_stop) => runs[0].label,
            Some(s) if s.rule.repeat == Repeat::Manual => "Manual",
            Some(s) if s.attention => "Needs attention",
            Some(s) if s.trigger.is_some() && !s.paused() => "Waiting for events",
            Some(s) if s.trigger.is_some() => "Suspended",
            Some(s) if s.rule.repeat == Repeat::Event => "Disconnected",
            Some(s) if !s.paused() => "Scheduled",
            Some(s) if s.rule.repeat == Repeat::Once && !s.runs.is_empty() => "Completed schedule",
            Some(_) => "Paused",
            None => "Manual",
        };
        let id = entry.id.clone();
        let p = entry.pick();
        card = card.child(
            line()
                .child(title(format!("This device · {status}")))
                .when(state.is_some_and(|s| !s.paused()), |line| {
                    line.child(
                        button(
                            "timer-pause",
                            t,
                            if state.is_some_and(|s| s.trigger.is_some()) {
                                "Suspend"
                            } else {
                                "Pause"
                            },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| me.change_timer(&p, None, cx))),
                    )
                })
                .child(
                    button(
                        "timer-open",
                        t,
                        if state.is_none_or(|s| s.rule.repeat == Repeat::Manual) {
                            "Set schedule…"
                        } else if state.is_some_and(|s| s.rule.repeat == Repeat::Event) {
                            "Review trigger…"
                        } else {
                            "Review schedule…"
                        },
                        Weight::Quiet,
                    )
                    .on_press(
                        cx.listener(move |me, _, window, cx| me.configure_timer(&id, window, cx)),
                    ),
                ),
        );
        for (i, worker) in agents.ready_workers(space).into_iter().enumerate() {
            let pick = entry.pick();
            let busy = runs.iter().any(|r| r.can_stop) || agents.worker_busy(&worker.id);
            card = card.child(
                line()
                    .child(title(format!("{} · {}", worker.name, worker.status.model)))
                    .child(
                        button(
                            gpui::SharedString::from(format!("worker-review-{i}")),
                            t,
                            "Run on worker…",
                            Weight::Quiet,
                        )
                        .disabled(busy)
                        .on_press(cx.listener(move |me, _, _, cx| {
                            let Some(a) = agents::global(cx) else {
                                return;
                            };
                            let space = me.space(cx);
                            if a.read(cx).library_profile(space).ok() != me.owner {
                                return;
                            }
                            match a.read(cx).review_worker_run(space, &pick, &worker.id) {
                                Ok(review) => {
                                    me.timer.worker = Some(review);
                                    me.error = None;
                                }
                                Err(why) => me.error = Some(why),
                            }
                            cx.notify();
                        })),
                    ),
            );
        }
        if let Some(s) = state {
            if s.rule.repeat != Repeat::Manual {
                card = card.child(note(
                    t,
                    format!("{} · {}", s.model.label, s.rule.describe()),
                ));
            }
            card = card.child(note(t, s.limits.describe()));
            if let Some(next) = s.next {
                card = card.child(note(t, format!("Next · {}", date(next))));
            }
            if let Some(trigger) = &s.trigger {
                let grant = trigger.id.clone();
                let revoke = grant.clone();
                let revision = entry.pick();
                card=card.child(note(t,format!("Expires {}. Open Developers → Local clients → Show setup for the command. Revoke also stops an active run.",date(trigger.expires()))))
                    .child(line().flex_wrap()
                        .when(trigger.suspended && !s.attention,|line|line.child(button("timer-resume",t,"Resume",Weight::Quiet)
                            .on_press(cx.listener(move|me,_,_,cx|{
                                let Some(a)=agents::global(cx)else{return;};
                                let space=me.space(cx);
                                if a.read(cx).library_profile(space).ok()!=me.owner{return;}
                                me.error=a.update(cx,|v,cx|v.resume_event(space,&revision,&grant,cx)).err();
                                cx.notify();
                            }))))
                        .child(button("timer-revoke",t,"Revoke",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|{
                            let Some(a)=agents::global(cx)else{return;};
                            let space=me.space(cx);
                            if a.read(cx).library_profile(space).ok()!=me.owner{return;}
                            me.error=(!a.update(cx,|v,cx|v.revoke_local(space,&revoke,cx))).then_some("This trigger is no longer available.");
                            cx.notify();
                        }))));
            }
            if s.attention {
                card=card.child(note(t,"This schedule needs review after a change or an interrupted run. Check the project and provider before enabling it."));
            }
            if !runs.is_empty() {
                let profile = agents.local_profile_name(self.owner.as_deref().unwrap_or_default());
                card = card.child(title("Run history")).child(note(t, format!(
                    "This computer · {profile} profile. Estimates use the remaining usage records and your current prices."
                )));
            }
            let last_pair = runs
                .iter()
                .filter(|run| !run.text.is_empty())
                .take(2)
                .collect::<Vec<_>>();
            if last_pair.len() == 2 {
                let clipped = last_pair.iter().any(|r| r.clipped);
                let changed = last_pair[0].text != last_pair[1].text;
                card = card.child(
                    line()
                        .child(title(match (changed, clipped) {
                            (true, _) => "The latest result changed",
                            (false, true) => "The previews match",
                            (false, false) => "No change in the latest result",
                        }))
                        .child(
                            button(
                                "timer-compare",
                                t,
                                if self.timer.compare {
                                    "Hide comparison"
                                } else {
                                    "Compare"
                                },
                                Weight::Plain,
                            )
                            .on_press(cx.listener(|me, _, _, cx| {
                                me.timer.compare = !me.timer.compare;
                                cx.notify();
                            })),
                        ),
                );
                if self.timer.compare {
                    let diff = difference(&last_pair[1].text, &last_pair[0].text);
                    card=card.child(line().items_start().children(last_pair.iter().rev().map(|run|{
                        div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).rounded(px(radius::ROW)).p(px(9.)).bg(rgba(t.page)).child(note(t,date(run.at))).child(div().line_clamp(6).child(run.text.clone()))
                    }))).when(!diff.is_empty(),|card|card.child(note(t,diff)))
                    .when(clipped,|card|card.child(note(t,"Comparing the first 1,000 characters. Open each task for the full result.")));
                }
            }
            let costs = agents.routine_usage(space, runs.iter().filter_map(|r| r.task.as_deref()));
            for (i, run) in runs.into_iter().enumerate() {
                let id = run.task.clone();
                let cost = id
                    .as_ref()
                    .and_then(|key| costs.get(key))
                    .map(|(counts, estimate)| {
                        let cost = if counts.pending > 0 {
                            "Cost pending".to_string()
                        } else {
                            estimate
                                .map(|n| format!("Est. USD {}", agents::usage::cost(n)))
                                .unwrap_or_else(|| "Cost unknown".into())
                        };
                        let requests = if counts.calls == 1 {
                            "request"
                        } else {
                            "requests"
                        };
                        format!("{} {requests} · {cost}", counts.calls)
                    });
                let pick = entry.pick();
                let run_id = run.id;
                let available = !run.clipped && !run.text.trim().is_empty() && run.task.is_some();
                card = card.child(
                    line()
                        .flex_wrap()
                        .child(title(date(run.at)))
                        .child(note(
                            t,
                            run.source.as_deref().unwrap_or("Schedule").to_owned(),
                        ))
                        .child(note(t, run.label))
                        .child(note(t, cost.unwrap_or_else(|| "No usage record".into())))
                        .when(available, |el| {
                            el.child(
                                button(("timer-remember", i), t, "Use in memory…", Weight::Plain)
                                    .on_press(cx.listener(move |me, _, window, cx| {
                                        me.remember_run(&pick, &run_id, window, cx)
                                    })),
                            )
                        })
                        .when(run.can_stop, |el| {
                            el.child(
                                button(("timer-stop", i), t, "Stop", Weight::Quiet).on_press(
                                    cx.listener(move |_, _, _, cx| {
                                        if let (Some(a), Some(id)) = (agents::global(cx), &id) {
                                            a.update(cx, |a, cx| {
                                                _ = a.task_action(id, TaskAction::Stop, cx)
                                            });
                                        }
                                    }),
                                ),
                            )
                        })
                        .when_some(run.task, |el, id| {
                            el.child(
                                button(("timer-task", i), t, "Open", Weight::Plain).on_press(
                                    cx.listener(move |me, _, _, cx| {
                                        me.open(
                                            Launch {
                                                task: Some(id.clone()),
                                                ..Default::default()
                                            },
                                            cx,
                                        )
                                    }),
                                ),
                            )
                        }),
                );
            }
        }
        card.into_any_element()
    }
}
