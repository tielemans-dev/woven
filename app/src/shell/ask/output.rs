use super::*;
use crate::{
    agents::{
        library::Edit,
        model::http::Cancel,
        outputs::{Action, ResultData, Reviewed, Route},
        picture::{Kind, Picture},
    },
    woven2_settings::panels::{field, line, note, title},
};
use gpui::{RenderImage, Window};
use std::sync::Arc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

pub(super) struct Workspace {
    pub editor: Entity<TextInput>,
    action: Action,
    route: Option<Route>,
    running: Option<Arc<Cancel>>,
    image: Option<(Arc<RenderImage>, Picture)>,
    source: Option<Picture>,
    done: bool,
    saving: bool,
    error: Option<&'static str>,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if let Some(job) = self.running.take() {
            job.cancel();
        }
    }
}

fn label(action: Action) -> &'static str {
    match action {
        Action::Summary => "Summary",
        Action::Memory => "Memory",
        Action::Title => "Title",
        Action::Image => "Image",
        Action::Private => "Private",
        Action::Evidence | Action::Compare => "Research",
    }
}

pub(super) fn save_png(path: &std::path::Path, image: &[u8]) -> Result<(), &'static str> {
    use std::io::Write;
    if !path.is_absolute()
        || path
            .extension()
            .and_then(|v| v.to_str())
            .is_none_or(|v| !v.eq_ignore_ascii_case("png"))
    {
        return Err("Choose a new PNG file.");
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "Choose a new file in a writable location.")?;
    file.write_all(image)
        .and_then(|_| file.sync_all())
        .map_err(|_| "Couldn’t finish saving. Check your disk space.")
}

impl Composer {
    pub(super) fn open_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending || !self.active {
            return;
        }
        let prompt = self
            .selection
            .copied()
            .unwrap_or_else(|| self.input.read(cx).text().to_string());
        let action = if self
            .attached
            .iter()
            .any(|a| matches!(a.source, Attachment::Image(_)))
        {
            Action::Image
        } else {
            Action::Summary
        };
        let editor = cx.new(|cx| {
            TextInput::new("Type or paste what you want to send…", cx)
                .multi_line(5)
                .with_history()
                .with_draft(prompt.into())
                .spoken("Text to send")
        });
        let route = agents::global(cx).and_then(|a| a.read(cx).output_route(action));
        window.focus(&editor.focus_handle(cx), cx);
        self.review.list_output = false;
        self.output = Some(Workspace {
            action,
            editor,
            saving: false,
            route,
            running: None,
            source: None,
            image: None,
            done: false,
            error: None,
        });
        self.menu = Some(Menu::Output);
        self.notice = None;
        self.focus = false;
        self.mention = None;
        cx.notify();
    }

    fn set_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(work) = self.output.as_mut().filter(|w| w.running.is_none()) else {
            return;
        };
        work.action = action;
        work.error = None;
        work.image = None;
        work.source = None;
        work.done = false;
        work.route = agents::global(cx).and_then(|a| a.read(cx).output_route(action));
        cx.notify();
    }

    fn generate(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(space)) = (agents::global(cx), self.space(cx)) else {
            return;
        };
        if !self.active || self.menu != Some(Menu::Output) {
            return;
        }
        let Some(work) = self.output.as_mut().filter(|w| w.running.is_none()) else {
            return;
        };
        let Some(route) = work.route.clone() else {
            return;
        };
        if work.editor.read(cx).composing() {
            return;
        }
        let req = Reviewed {
            space,
            history: Vec::new(),
            action: work.action,
            agent: self.agent.clone(),
            route: route.clone(),
            text: work.editor.read(cx).text().into(),
            picture: work.source.clone(),
        };
        let job = match a.update(cx, |a, cx| a.direct_output(req, cx)) {
            Err(e) => {
                work.error = Some(e);
                cx.notify();
                return;
            }
            Ok(job) => job,
        };
        let job_id = job.stop.clone();
        work.running = Some(job.stop);
        work.error = None;
        work.image = None;
        work.done = false;
        cx.spawn(async move |me, cx| {
            let response = job.answer.await.unwrap_or(Err("Connection closed."));
            let result = match response {
                Ok(data) => match data {
                    ResultData::Text(body) => Ok((Some(body), None)),
                    ResultData::Png(bytes) => {
                        cx.background_executor()
                            .spawn(async move {
                                let thumb = review::thumbnail(&bytes)
                                    .ok_or("The returned image is invalid or too large.")?;
                                Ok((
                                    None,
                                    Some((
                                        thumb,
                                        Picture {
                                            bytes: bytes.into(),
                                            kind: Kind::Png,
                                            name: Some("Generated image.png".into()),
                                        },
                                    )),
                                ))
                            })
                            .await
                    }
                },
                Err(e) => Err(e),
            };
            _ = me.update(cx, |v, cx| {
                let allowed =
                    v.active && v.menu == Some(Menu::Output) && v.space(cx) == Some(space);
                let Some(work) = v.output.as_mut().filter(|w| {
                    w.running
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(&job_id, job))
                }) else {
                    return;
                };
                work.running = None;
                if !allowed
                    || job_id.cancelled()
                    || a.read(cx).output_route(work.action).as_ref() != Some(&route)
                {
                    work.error = Some("The destination changed or this request was stopped.");
                } else {
                    match result {
                        Ok((body, image)) => {
                            if let Some(body) = body {
                                work.editor = cx.new(|cx| {
                                    TextInput::new("Edit the result", cx)
                                        .spoken("Generated text")
                                        .multi_line(7)
                                        .with_history()
                                        .with_draft(body.into())
                                });
                            }
                            work.image = image;
                            work.done = true;
                        }
                        Err(e) => work.error = Some(e),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn use_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.space(cx) else {
            return;
        };
        let Some(work) = self
            .output
            .as_ref()
            .filter(|w| w.done && w.running.is_none())
        else {
            return;
        };
        let action = work.action;
        let result = work.editor.read(cx).text().to_string();
        if action == Action::Image {
            if let Some((_, pic)) = &work.image {
                let attached = pic.clone();
                self.output = None;
                self.add_files(vec![Attachment::Image(attached)], 0, cx);
            }
            return;
        }
        if result.trim().is_empty() {
            return;
        }
        let ok = match action {
            Action::Title if self.agent.is_some() => {
                let Some(id) = &self.agent else {
                    return;
                };
                let Some(a) = agents::global(cx) else {
                    return;
                };
                a.update(cx, |a, cx| {
                    a.organize(space, id, Organization::Rename(result), cx)
                })
                .map(|_| "Task renamed.")
            }
            Action::Memory => {
                let Some(a) = agents::global(cx) else {
                    return;
                };
                a.update(cx, |a, cx| {
                    let profile = a.library_profile(space)?;
                    let name = format!(
                        "Notes / {}",
                        chrono::Local::now().format("%b %d %Y %H.%M.%S")
                    );
                    a.edit_library(
                        space,
                        &profile,
                        Edit::Save {
                            original: None,
                            kind: Material::Memory,
                            name,
                            body: result,
                            project: None,
                            memory: String::new(),
                        },
                        cx,
                    )?;
                    Ok("Saved to Memories.")
                })
            }
            _ => {
                self.input.update(cx, |input, cx| {
                    use gpui::EntityInputHandler;
                    input.replace_text_in_range(None, &result, window, cx);
                });
                Ok("Inserted into your draft.")
            }
        };
        match ok {
            Ok(note) => {
                self.output = None;
                self.menu = None;
                self.focus = true;
                self.notice = Some(note.into());
            }
            Err(e) => {
                if let Some(work) = &mut self.output {
                    work.error = Some(e);
                }
            }
        }
        cx.notify();
    }

    fn save_result(&mut self, cx: &mut Context<Self>) {
        if self.space(cx).is_none() || self.private() {
            return;
        }
        let Some(work) = self.output.as_mut().filter(|w| w.done && !w.saving) else {
            return;
        };
        let editor = work.editor.clone();
        if editor.read(cx).composing() {
            return;
        }
        let (kind, bytes) = if let Some((_, pic)) = &work.image {
            (gallery::Format::Image, pic.bytes.clone())
        } else {
            let body = editor.read(cx).text();
            if body.trim().is_empty() {
                work.error = Some("Enter text to save.");
                cx.notify();
                return;
            }
            let kind = if work.action == Action::Summary {
                gallery::Format::Summary
            } else {
                gallery::Format::Text
            };
            (kind, Arc::from(body.as_bytes()))
        };
        let name = format!("{}.{}", kind.label(), kind.extension());
        work.saving = true;
        let keep = self.review.list_output;
        let hidden = agents::personal::private_test();
        let test = (!cfg!(feature = "prod") && hidden)
            .then(|| std::env::var_os("BROWSER_EXPORT_FILE").map(std::path::PathBuf::from))
            .flatten();
        let picker = (!hidden).then(|| {
            cx.prompt_for_new_path(
                std::path::Path::new(&std::env::var_os("HOME").unwrap_or_default()),
                Some(&name),
            )
        });
        cx.spawn(async move |me, cx| {
            let path = match picker {
                Some(p) => p.await.ok().and_then(Result::ok).flatten(),
                None => test,
            };
            let current = me
                .update(cx, |v, cx| {
                    v.active
                        && v.space(cx).is_some()
                        && v.menu == Some(Menu::Output)
                        && v.output.as_ref().is_some_and(|w| {
                            w.editor == editor
                                && w.saving
                                && w.image.as_ref().map_or_else(
                                    || editor.read(cx).text().as_bytes() == bytes.as_ref(),
                                    |(_, p)| Arc::ptr_eq(&bytes, &p.bytes),
                                )
                        })
                })
                .unwrap_or(false);
            let result = if !current {
                Err("The result changed. Review it again.")
            } else if let Some(path) = path {
                cx.background_spawn(async move { gallery::save(path, kind, &bytes, vec![], keep) })
                    .await
                    .map(Some)
            } else {
                Ok(None)
            };
            _ = me.update(cx, |v, cx| {
                if !v
                    .output
                    .as_ref()
                    .is_some_and(|w| w.editor == editor && w.saving)
                {
                    return;
                }
                let status = match result {
                    Ok(Some(record)) => Some(v.remember_output(
                        record,
                        if kind == gallery::Format::Image {
                            "Image saved."
                        } else {
                            "Text saved."
                        },
                        cx,
                    )),
                    Ok(None) => None,
                    Err(e) => Some(e),
                };
                if let Some(work) = v.output.as_mut() {
                    work.saving = false;
                    work.error = status;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn output_view(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let Some(w) = &self.output else {
            return note(t, "Reopen the tool.").into_any_element();
        };
        let mut card = div().flex().flex_none().flex_col().gap(px(8.));
        let running = w.running.is_some();
        let close = button(
            "output-close",
            t,
            if running {
                "Stop"
            } else if w.done {
                "Discard"
            } else {
                "Cancel"
            },
            Weight::Plain,
        )
        .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Output, cx)));
        if !w.done && !running {
            let choices = [
                ("output-summary", Action::Summary),
                ("output-image", Action::Image),
                ("output-memory", Action::Memory),
                ("output-title", Action::Title),
            ];
            card = card.child(line().flex_wrap().children(choices.into_iter().map(
                |(key, action)| {
                    button(
                        key,
                        t,
                        label(action),
                        if action == w.action {
                            Weight::Quiet
                        } else {
                            Weight::Plain
                        },
                    )
                    .on_press(cx.listener(move |v, _, _, cx| v.set_action(action, cx)))
                },
            )));
        }
        card = card.child(
            line()
                .child(title(
                    w.route
                        .as_ref()
                        .map_or_else(|| "No model selected".into(), Route::label),
                ))
                .child(close),
        );
        if let Some(route) = &w.route {
            if running {
                card = card.child(note(
                    t,
                    "Waiting for a response… Stopping cannot recall a request already sent.",
                ));
            } else if w.done {
                let label = match w.action {
                    Action::Image => "Attach to draft",
                    Action::Memory => "Save in Memories",
                    Action::Title if self.agent.is_some() => "Rename task",
                    _ => "Insert in draft",
                };
                card = card.child(
                    line()
                        .flex_wrap()
                        .child(
                            button("output-use", t, label, Weight::Quiet)
                                .on_press(cx.listener(|v, _, win, cx| v.use_result(win, cx))),
                        )
                        .child(
                            button(
                                "output-save",
                                t,
                                if w.image.is_some() {
                                    "Save PNG…"
                                } else {
                                    "Save text…"
                                },
                                Weight::Plain,
                            )
                            .disabled(w.saving)
                            .on_press(cx.listener(|v, _, _, cx| v.save_result(cx))),
                        )
                        .child(self.keep_button(t, w.saving, cx)),
                );
                if let Some((preview, _)) = &w.image {
                    card = card.child(
                        gpui::img(preview.clone())
                            .w_full()
                            .h(px(230.))
                            .object_fit(gpui::ObjectFit::Contain),
                    );
                } else {
                    card = card.child(field(t, "output-result", "Edit result", &w.editor));
                }
            } else {
                card=card.child(note(t,format!("Send only the text below{} to {}. No page, tools or conversation history.",if w.source.is_some(){" and the chosen image"}else{""},route.base)))
                    .child(field(t,"output-text","Review text",&w.editor));
                if w.action == Action::Image {
                    let options = self.attached.iter().enumerate().filter_map(|(i, f)| {
                        let Attachment::Image(pic) = &f.source else {
                            return None;
                        };
                        let chosen = w.source.as_ref() == Some(pic);
                        let pic = pic.clone();
                        Some(
                            button(
                                ("output-source", i),
                                t,
                                format!("{} {}", if chosen { "Remove" } else { "Use" }, f.label()),
                                if chosen { Weight::Quiet } else { Weight::Plain },
                            )
                            .on_press(cx.listener(
                                move |v, _, _, cx| {
                                    if let Some(w) = &mut v.output {
                                        w.source = (!chosen).then(|| pic.clone());
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                    });
                    card = card.child(line().flex_wrap().children(options));
                }
                card = card.child(
                    line().justify_end().child(
                        button("output-run", t, "Send to this model", Weight::Quiet)
                            .on_press(cx.listener(|v, _, _, cx| v.generate(cx))),
                    ),
                );
            }
        } else {
            card = card
                .child(note(
                    t,
                    if w.action == Action::Image {
                        "Choose an image model on your compatible connection first."
                    } else {
                        "Choose a light model for text actions first."
                    },
                ))
                .child(
                    button("output-models", t, "Open Models", Weight::Quiet)
                        .on_press(cx.listener(|v, _, _, cx| v.show_settings(cx))),
                );
        }
        card.children(w.error.map(|e| note(t, e)))
            .into_any_element()
    }
}
