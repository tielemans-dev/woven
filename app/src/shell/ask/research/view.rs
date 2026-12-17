use super::*;
use crate::{
    tokens::{desktop as type_size, radius},
    woven2_settings::panels::{field, line, note, panel, title},
};
use gpui::rgba;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

impl Composer {
    fn select_source(&mut self, source: Reference, cx: &mut Context<Self>) {
        let Some(study) = self.study.as_mut().filter(|s| s.prompt.is_none()) else {
            return;
        };
        if let Some(i) = study.selected.iter().position(|p| p.tab == source.tab) {
            study.selected.remove(i);
        } else if study.selected.len() < sources::MAX_PAGES {
            study.selected.push(source);
        }
        study.notice = None;
        cx.notify();
    }

    fn show_source(&mut self, source: &Reference, cx: &mut Context<Self>) {
        if let Err(why) = self.check_research(cx) {
            if let Some(study) = &mut self.study {
                study.notice = Some(why);
            }
            cx.notify();
            return;
        }
        let profile = self.scope.profile;
        let owner = self.owner.clone();
        let source = source.clone();
        self.close(cx);
        cx.defer(move |cx| {
            _ = owner.update(cx, |shell, cx| {
                if shell.ask_profile() == Some(profile)
                    && shell.reference(source.tab).as_ref() == Some(&source)
                {
                    shell.select(source.tab, cx);
                }
            })
        });
    }

    fn follow_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checked = self.check_research(cx);
        let Some(study) = self.study.as_mut().filter(|s| s.done()) else {
            return;
        };
        if let Err(why) = checked {
            study.notice = Some(why);
            cx.notify();
            return;
        }
        let text = study.report();
        if self.attached.len() >= sources::MAX_FILES
            || self.attached.iter().map(|f| f.source.size()).sum::<usize>() + text.len()
                > sources::MAX_BYTES
        {
            study.notice = Some("Remove an attachment to add the report.");
            cx.notify();
            return;
        }
        if study.prompt.as_deref() == Some(self.input.read(cx).text().trim()) {
            self.input
                .update(cx, |input, cx| input.reset("".into(), window, cx));
            self.previous.clear();
        }
        self.pages
            .retain(|p| !study.selected.iter().any(|source| source.tab == p.tab));
        self.add_files(
            vec![Attachment::Document("Research report".into(), text.into())],
            0,
            cx,
        );
        self.notice = Some("Report attached. Review it before sending a follow-up.".into());
        cx.notify();
    }

    fn review_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(study) = self.study.as_mut().filter(|s| s.done()) else {
            return;
        };
        let text = snapshot::redact(&study.report());
        let editor = cx.new(|cx| {
            TextInput::new("Export text", cx)
                .multi_line(12)
                .with_history()
                .with_draft(text.into())
                .spoken("Report text")
        });
        window.focus(&editor.focus_handle(cx), cx);
        self.review.list_output = false;
        study.export = Some(editor);
        study.notice = None;
        cx.notify();
    }

    fn save_report(&mut self, cx: &mut Context<Self>) {
        if self.menu != Some(Menu::Research) || self.space(cx).is_none() {
            return;
        }
        let Some(study) = self.study.as_mut().filter(|s| s.done() && !s.saving) else {
            return;
        };
        let Some(editor) = study.export.clone() else {
            return;
        };
        if editor.read(cx).composing() {
            return;
        }
        let text = editor.read(cx).text().to_string();
        if text.trim().is_empty() || text.len() > 512 * 1024 {
            study.notice = Some("Choose up to 512 KB of plain text.");
            cx.notify();
            return;
        }
        let hidden = agents::personal::private_test();
        let test_path = (!cfg!(feature = "prod") && hidden)
            .then(|| std::env::var_os("BROWSER_EXPORT_FILE").map(std::path::PathBuf::from))
            .flatten();
        let home = std::env::var_os("HOME").unwrap_or_default();
        let prompt = (!hidden)
            .then(|| cx.prompt_for_new_path(std::path::Path::new(&home), Some("Research.txt")));
        let keep = self.review.list_output;
        let sites = study.selected.iter().map(|r| r.site.clone()).collect();
        study.saving = true;
        cx.notify();
        cx.spawn(async move |me, cx| {
            let path = match prompt {
                Some(chosen) => chosen.await.ok().and_then(Result::ok).flatten(),
                None => test_path,
            };
            let valid = me
                .update(cx, |v, cx| {
                    v.active
                        && v.menu == Some(Menu::Research)
                        && v.study.as_ref().is_some_and(|s| {
                            s.export.as_ref() == Some(&editor)
                                && Some(s.space) == v.space(cx)
                                && s.saving
                        })
                        && editor.read(cx).text() == text
                })
                .unwrap_or(false);
            let result = if !valid {
                Err(CHANGED)
            } else if let Some(path) = path {
                cx.background_spawn(async move {
                    gallery::save(
                        path,
                        gallery::Format::Research,
                        text.as_bytes(),
                        sites,
                        keep,
                    )
                })
                .await
                .map(Some)
            } else {
                Ok(None)
            };
            _ = me.update(cx, |me, cx| {
                if !me
                    .study
                    .as_ref()
                    .is_some_and(|s| s.export.as_ref() == Some(&editor))
                {
                    return;
                }
                let result = result.map(|row| {
                    row.map(|row| me.remember_output(row, "Saved a plain text report.", cx))
                });
                if let Some(study) = &mut me.study {
                    study.saving = false;
                    match result {
                        Ok(Some(status)) => {
                            study.export = None;
                            study.notice = Some(status);
                        }
                        Err(e) => study.notice = Some(e),
                        Ok(None) => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn setup_research(&self, study: &Study, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let mut pages = self.pages.clone();
        pages.extend(self.candidates(cx));
        let query = study.filter.read(cx).text().trim().to_lowercase();
        let mut available = pages
            .into_iter()
            .filter(|page| {
                !study.selected.iter().any(|p| p.tab == page.tab)
                    && (query.is_empty()
                        || format!("{} {}", page.title, page.site)
                            .to_lowercase()
                            .contains(&query))
            })
            .take(32)
            .peekable();
        let row = |page: Reference, chosen: bool| {
            let name = if chosen { "Remove" } else { "Add" };
            let id = if chosen {
                "research-remove"
            } else {
                "research-add"
            };
            line()
                .flex_none()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(div().truncate().child(page.title.clone()))
                        .child(note(t, page.site.clone()).truncate()),
                )
                .child(
                    button(
                        (id, page.tab),
                        t,
                        name,
                        if chosen { Weight::Quiet } else { Weight::Plain },
                    )
                    .disabled(!chosen && study.selected.len() >= sources::MAX_PAGES)
                    .on_press(cx.listener(move |me, _, _, cx| me.select_source(page.clone(), cx))),
                )
        };
        let empty = available.peek().is_none();
        let mut limit = line().child(title("Max requests"));
        for max in [3usize, 5, 9] {
            limit = limit.child(
                button(
                    ("research-limit", max),
                    t,
                    max.to_string(),
                    if study.limit == max {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if let Some(s) = &mut me.study {
                        s.limit = max;
                        s.notice = None;
                    }
                    cx.notify();
                })),
            );
        }
        let needed = study.selected.len() + 1;
        panel(t)
            .child(title("Question"))
            .child(field(
                t,
                "research-question",
                "Research question",
                &study.question,
            ))
            .child(limit)
            .child(note(
                t,
                if study.selected.len() < 2 {
                    "Choose at least two open pages. One request per tab, then a comparison."
                        .to_owned()
                } else {
                    format!("This needs {needed} requests. Retries also count.")
                },
            ))
            .child(title(format!("Sources · {} of 8", study.selected.len())))
            .children(study.selected.iter().cloned().map(|page| row(page, true)))
            .child(field(t, "research-filter", "Find a source", &study.filter))
            .when(empty, |el| {
                el.child(note(
                    t,
                    "No more matching tabs. Open another readable page to include it.",
                ))
            })
            .children(available.map(|page| row(page, false)))
            .into_any_element()
    }

    fn render_report(&self, study: &Study, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let mut summary = panel(t).child(title("Findings")).child(note(
            t,
            "Quotes match the shared text. Check the interpretation against the originals.",
        ));
        for finding in &study.findings {
            summary = summary.child(
                div()
                    .flex_none()
                    .child(note(t, finding.label(&study.quotes)))
                    .child(div().child(finding.numbered())),
            );
        }
        let mut excerpts = panel(t).child(title("Sources"));
        for (i, page) in study.selected.iter().enumerate() {
            let source = page.clone();
            excerpts = excerpts.child(
                line()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(title(page.title.clone()))
                            .child(note(t, page.site.clone()).truncate()),
                    )
                    .child(
                        button(("research-open", i), t, "Open tab", Weight::Plain)
                            .on_press(cx.listener(move |me, _, _, cx| me.show_source(&source, cx))),
                    ),
            );
            let mut used = false;
            for (at, q) in study
                .quotes
                .iter()
                .enumerate()
                .filter(|(_, q)| q.source == i)
            {
                excerpts = excerpts.child(
                    note(t, format!("[{}] “{}”", at + 1, q.text))
                        .pl(px(8.))
                        .border_l_2()
                        .border_color(rgba(t.hair)),
                );
                used = true;
            }
            if !used {
                excerpts = excerpts.child(note(t, "No relevant excerpts returned."));
            }
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(summary)
            .child(excerpts)
            .into_any_element()
    }

    pub(in crate::shell::ask) fn research_view(
        &self,
        t: &'static Theme,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let study = self.study.as_ref()?;
        let running = study.run.is_some();
        let starting = study.prompt.is_none();
        let reviewed = study.prompt.as_ref();
        let done = study.done();
        let mut head = line()
            .w_full()
            .child(
                button("research-back", t, "Back", Weight::Plain)
                    .on_press(cx.listener(|me, _, _, cx| me.leave_research(cx))),
            )
            .child(title("Research with sources"));
        if !running && study.export.is_none() {
            head = head.child(
                button("research-reset", t, "Reset…", Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        if let Some(s) = &mut me.study {
                            s.reset = !s.reset;
                        }
                        cx.notify();
                    },
                )),
            );
        }
        let mut body = div()
            .id(if starting {
                "research-setup"
            } else {
                "research-report"
            })
            .min_h_0()
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pr(px(2.));
        let mut foot = div().flex().flex_col().flex_none().w_full().gap(px(8.));
        if study.reset {
            body=body.child(panel(t).child(title("Discard this research?")).child(note(t,"This removes the source selection, excerpts and report from this session. Your original draft stays."))
                .child(line().child(button("research-reset-no",t,"Keep",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.leave_research(cx))))
                    .child(button("research-reset-yes",t,"Discard research",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                        me.study=None;me.menu=None;me.focus=true;cx.notify();
                    })))));
        } else if let Some(editor) = &study.export {
            body = body.child(
                panel(t)
                    .child(title("Review report"))
                    .child(note(
                        t,
                        "Edit private details before saving a plain text file.",
                    ))
                    .child(field(t, "research-copy", "Report text", editor)),
            );
            foot = foot
                .child(note(
                    t,
                    "Listing the report also keeps the source site names in this profile.",
                ))
                .child(
                    line()
                        .justify_end()
                        .child(self.keep_button(t, study.saving, cx))
                        .child(
                            button("research-save", t, "Save as…", Weight::Quiet)
                                .disabled(study.saving)
                                .on_press(cx.listener(|me, _, _, cx| me.save_report(cx))),
                        ),
                );
        } else if starting {
            body = body.child(self.setup_research(study, t, cx));
            let q = study.question.read(cx).text().trim();
            let disabled = study.selected.len() < 2
                || study.selected.len() >= study.limit
                || q.is_empty()
                || q.len() > MAX_QUESTION;
            foot=foot.child(note(t,"Shares your question and up to 8 KB of text per chosen tab with the model above. No other attachments, browsing or tools."))
                .child(line().justify_end().child(button("research-start",t,"Share and start",Weight::Quiet).disabled(disabled)
                    .on_press(cx.listener(|me,_,_,cx|me.start_research(cx)))));
        } else if done {
            body = body
                .child(
                    div()
                        .flex_none()
                        .child(reviewed.cloned().unwrap_or_default()),
                )
                .child(self.render_report(study, t, cx));
            foot = foot.child(
                line()
                    .justify_end()
                    .child(
                        button("research-export", t, "Export…", Weight::Plain).on_press(
                            cx.listener(|me, _, window, cx| me.review_report(window, cx)),
                        ),
                    )
                    .child(
                        button("research-follow", t, "Ask a follow-up", Weight::Quiet)
                            .on_press(cx.listener(|me, _, window, cx| me.follow_up(window, cx))),
                    ),
            );
        } else {
            let mut plan = panel(t).child(div().child(reviewed.cloned().unwrap_or_default()));
            for (i, source) in study.selected.iter().enumerate() {
                let status = if i < study.examined {
                    "Read"
                } else if running && i == study.examined {
                    "Reading…"
                } else {
                    "Waiting"
                };
                plan = plan.child(
                    line()
                        .child(title(source.title.clone()))
                        .child(note(t, status)),
                );
            }
            plan = plan.child(line().child(title("Cross-check excerpts")).child(note(
                t,
                if running && study.examined == study.selected.len() {
                    "Comparing…"
                } else {
                    "Waiting"
                },
            )));
            body = body.child(plan);
            if running {
                foot = foot.child(line().justify_end().child(
                    button("research-stop", t, "Stop", Weight::Quiet).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.pause_research(
                                "Stopped. Completed excerpts are kept in this draft.",
                            );
                            cx.notify();
                        },
                    )),
                ));
            } else {
                foot = foot.child(
                    line()
                        .justify_end()
                        .child(
                            button("research-extend", t, "+1 request", Weight::Plain)
                                .disabled(study.limit >= 16)
                                .on_press(cx.listener(|me, _, _, cx| {
                                    if let Some(s) = &mut me.study {
                                        s.limit = (s.limit + 1).min(16);
                                        s.notice = None;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            button("research-resume", t, "Resume", Weight::Quiet)
                                .disabled(study.limit <= study.budget.used())
                                .on_press(cx.listener(|me, _, _, cx| me.start_research(cx))),
                        ),
                );
            }
        }
        let counts = format!("{} / {} requests", study.budget.used(), study.limit);
        Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .size_full()
                .child(
                    div()
                        .w_full()
                        .max_w(px(710.))
                        .h_full()
                        .gap(px(10.))
                        .p(px(12.))
                        .flex()
                        .flex_col()
                        .line_height(px(type_size::BODY_LINE))
                        .child(head)
                        .child(
                            line()
                                .child(note(t, study.route.label()).flex_1().truncate())
                                .child(note(t, counts)),
                        )
                        .child(body)
                        .children(study.notice.map(|s| {
                            note(t, s)
                                .p(px(8.))
                                .bg(rgba(t.fill))
                                .rounded(px(radius::CONTROL))
                        }))
                        .child(foot),
                )
                .into_any_element(),
        )
    }
}
