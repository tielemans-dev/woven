use super::*;
use crate::agents::library::knowledge::stores::{Adapter, Change as Action, Mode, Review, Store};
use zeroize::Zeroizing;

pub(super) enum Form {
    Setup {
        kind: Adapter,
        existing: Option<Store>,
        address: Entity<TextInput>,
        scope: Entity<TextInput>,
        token: Entity<TextInput>,
    },
    Confirm(Action),
    Editor(Pick, Entity<TextInput>),
}

fn capabilities(kind: Adapter) -> &'static str {
    match kind {
        Adapter::GBrain => {
            "Check up to 32 recent Markdown pages from one local GBrain source. Writing is off until you choose Ask first. Each replacement needs a separate review."
        }
        Adapter::Supermemory => {
            "Read up to 100 completed documents from one namespace on supermemory-server 0.0.9 or later. This connection is read only."
        }
    }
}
fn descriptor(t: &'static Theme, store: &Store) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(title(store.label()))
        .child(note(t, store.address.clone()))
}

impl LibraryView {
    fn store_setup(
        &mut self,
        kind: Adapter,
        existing: Option<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(Page::Linked(None), cx);
        let hint = match kind {
            Adapter::GBrain => "http://127.0.0.1:3131/mcp",
            Adapter::Supermemory => "http://127.0.0.1:6767",
        };
        let address = input(cx, "Local server", hint);
        let scope = input(cx, kind.scope(), kind.scope());
        let token = cx.new(|cx| {
            TextInput::new("This session only", cx)
                .spoken("Session credential")
                .secure(true)
        });
        window.focus(
            &if existing.is_some() {
                token.focus_handle(cx)
            } else {
                address.focus_handle(cx)
            },
            cx,
        );
        self.linked.service = Some(Form::Setup {
            kind,
            existing,
            address,
            scope,
            token,
        });
        cx.notify();
    }
    fn store_review(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.linked.service.as_ref() else {
            return;
        };
        let action = (|| match form {
            Form::Setup {
                kind,
                existing,
                address,
                scope,
                token,
            } => {
                if [address, scope, token]
                    .iter()
                    .any(|field| field.read(cx).composing())
                {
                    return Err("Finish composing the text first.");
                }
                let token = Zeroizing::new(token.read(cx).text().to_string());
                let store = if let Some(store) = existing {
                    store.clone()
                } else {
                    Store::new(
                        *kind,
                        address.read(cx).text().trim(),
                        scope.read(cx).text().trim(),
                    )?
                };
                store.check_token(&token)?;
                Ok(if existing.is_some() {
                    Action::Reconnect(store, token)
                } else {
                    Action::Link(store, token)
                })
            }
            Form::Editor(pick, input) => {
                if input.read(cx).composing() {
                    return Err("Finish composing the text first.");
                }
                let a = agents::global(cx).ok_or("The library is unavailable.")?;
                let owner = self
                    .owner
                    .as_deref()
                    .ok_or("Reopen Memories for this profile.")?;
                a.read(cx)
                    .review_store(
                        self.space(cx),
                        owner,
                        pick,
                        input.read(cx).text().to_owned(),
                    )
                    .map(Action::Save)
            }
            Form::Confirm(_) => return Err("Review the current source again."),
        })();
        match action {
            Ok(action) => self.store_prompt(action, cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn store_prompt(&mut self, action: Action, cx: &mut Context<Self>) {
        self.go(Page::Linked(None), cx);
        self.linked.service = Some(Form::Confirm(action));
        let generation = self.linked.generation;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(90))
                .await;
            _ = weak.update(cx, |v, cx| {
                if v.linked.generation == generation
                    && matches!(v.linked.service, Some(Form::Confirm(_)))
                {
                    v.go(Page::Linked(None), cx);
                    v.error = Some("The review expired. Check the source again.");
                }
            });
        })
        .detach();
    }
    fn store_apply(&mut self, action: Action, cx: &mut Context<Self>) {
        let (Some(a), Some(owner)) = (agents::global(cx), self.owner.clone()) else {
            return;
        };
        let space = self.space(cx);
        let result = a.update(cx, |a, cx| a.change_store(space, &owner, action, cx));
        self.go(Page::Linked(None), cx);
        self.error = result.err();
    }
    fn store_editor(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let space = self.space(cx);
        if !a.read(cx).store_editable(space, &pick) {
            return;
        }
        let Ok(body) = a.read(cx).material(space, &pick).map(str::to_owned) else {
            return;
        };
        let input = cx.new(|cx| {
            TextInput::new("Markdown", cx)
                .spoken("GBrain page")
                .multi_line(10)
                .with_history()
        });
        fill(&input, &body, window, cx);
        self.go(Page::Linked(None), cx);
        window.focus(&input.focus_handle(cx), cx);
        self.linked.service = Some(Form::Editor(pick, input));
    }
    fn save_preview(
        &self,
        t: &'static Theme,
        head: gpui::Div,
        agents: &Agents,
        review: &Review,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let Ok(before) = agents.material(self.space(cx), review.pick()) else {
            return head.child(note(t, "This source has changed. Check it again."));
        };
        head.child(descriptor(t,review.store()))
            .child(note(t,format!("Page · {}",review.slug())))
            .child(note(t,"Changes"))
            .child(div().id("store-changes").max_h(px(138.)).overflow_y_scroll().child(patch(before,review.after())))
            .child(note(t,"Full replacement"))
            .child(div().id("store-full-text").max_h(px(170.)).overflow_y_scroll().child(review.after().to_owned()))
            .child(note(t,concat!(env!("PRODUCT_TITLE"), " will check the page again and send one replacement for this revision. GBrain may run its configured indexing, Git and linking actions.")))
    }
    pub(super) fn service_flow(
        &self,
        t: &'static Theme,
        mut head: gpui::Div,
        agents: &Agents,
        form: &Form,
        cx: &Context<Self>,
    ) -> AnyElement {
        let label = match form {
            Form::Setup {
                kind,
                existing,
                address,
                scope,
                token,
            } => {
                head = head
                    .child(title(kind.label()))
                    .child(note(t, capabilities(*kind)))
                    .child(note(
                        t,
                        if cfg!(target_os = "macos") {
                            concat!(
                                "Use a loopback HTTP address with an explicit port. ",
                                env!("PRODUCT_TITLE"),
                                " forgets the credential on lock, disconnect or quit."
                            )
                        } else {
                            concat!(
                                "Use a loopback HTTP address with an explicit port. ",
                                env!("PRODUCT_TITLE"),
                                " forgets the credential on disconnect or quit."
                            )
                        },
                    ));
                if let Some(store) = existing {
                    head = head.child(descriptor(t, store));
                } else {
                    head = head
                        .child(note(t, "Local server"))
                        .child(field(t, "store-address", "Local server", address))
                        .child(note(t, kind.scope()))
                        .child(field(t, "store-scope", kind.scope(), scope));
                }
                head = head
                    .child(note(
                        t,
                        if *kind == Adapter::GBrain {
                            "Bearer token"
                        } else {
                            "Local API key"
                        },
                    ))
                    .child(field(t, "store-token", "Session credential", token));
                "Review"
            }
            Form::Editor(pick, input) => {
                head = head
                    .child(title(pick.name.clone()))
                    .child(note(
                        t,
                        "Edit the complete GBrain page, including its front matter.",
                    ))
                    .child(field(t, "store-body", "Markdown", input));
                "Review changes"
            }
            Form::Confirm(action) => match action {
                Action::Link(store, _) | Action::Reconnect(store, _) | Action::Check(store) => {
                    head=head.child(descriptor(t,store)).child(note(t,capabilities(store.kind)))
                        .child(note(t,"Send the credential to this local server. The address and source name stay on this device. Search results live in memory and go stale after 24 hours. You choose each note you share in Ask."));
                    "Connect and check"
                }
                Action::AllowEdit(store, on) => {
                    head = head.child(descriptor(t, store)).child(note(
                        t,
                        if *on {
                            concat!(
                                "Review and approve the full text before ",
                                env!("PRODUCT_TITLE"),
                                " replaces a GBrain page. Tasks can’t make changes."
                            )
                        } else {
                            "Remove editing controls and keep searching this source."
                        },
                    ));
                    if *on { "Ask first" } else { "Set to read only" }
                }
                Action::Disconnect(store) => {
                    head=head.child(descriptor(t,store)).child(note(t,"Remove this source, its search results and session credential. Any request already received by the server can still finish. Previously shared text stays in its task."));
                    "Disconnect"
                }
                Action::Save(review) => {
                    head = self.save_preview(t, head, agents, review, cx);
                    "Replace once"
                }
            },
        };
        let confirm = matches!(form, Form::Confirm(_));
        let unavailable = matches!(form,Form::Confirm(Action::Save(r)) if
            !agents.store_editable(self.space(cx),r.pick()) || agents.material(self.space(cx),r.pick()).is_err());
        head.child(
            line()
                .child(
                    button("store-cancel", t, "Cancel", Weight::Plain)
                        .on_press(cx.listener(|me, _, _, cx| me.go(Page::Linked(None), cx))),
                )
                .child(
                    button(
                        if confirm {
                            "store-confirm"
                        } else {
                            "store-review"
                        },
                        t,
                        label,
                        Weight::Quiet,
                    )
                    .disabled(unavailable)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        if confirm {
                            if let Some(Form::Confirm(action)) = me.linked.service.take() {
                                me.store_apply(action, cx);
                            }
                        } else {
                            me.store_review(cx);
                        }
                    })),
                ),
        )
        .into_any_element()
    }
    pub(super) fn service_buttons(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        line()
            .flex_wrap()
            .child(
                button("linked-gbrain", t, "GBrain…", Weight::Plain).on_press(cx.listener(
                    |me, _, window, cx| me.store_setup(Adapter::GBrain, None, window, cx),
                )),
            )
            .child(
                button("linked-supermemory", t, "Supermemory Local…", Weight::Plain).on_press(
                    cx.listener(|me, _, window, cx| {
                        me.store_setup(Adapter::Supermemory, None, window, cx)
                    }),
                ),
            )
            .into_any_element()
    }
    pub(super) fn service_note(
        &self,
        t: &'static Theme,
        agents: &Agents,
        pick: &Pick,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !agents.store_editable(self.space(cx), pick) {
            return None;
        }
        let pick = pick.clone();
        Some(
            button("store-edit", t, "Edit GBrain page…", Weight::Plain)
                .on_press(
                    cx.listener(move |v, _, window, cx| v.store_editor(pick.clone(), window, cx)),
                )
                .into_any_element(),
        )
    }
    pub(super) fn service_card(
        &self,
        t: &'static Theme,
        agents: &Agents,
        i: usize,
        store: &Store,
        cx: &Context<Self>,
    ) -> AnyElement {
        let status = agents.store_status(self.space(cx), store);
        let text = match status.mode {
            Mode::Stale => format!(
                "Stale since the last check on {}. Check now before sharing.",
                time(status.at)
            ),
            Mode::Fresh => format!(
                "{} indexed · {} skipped · Checked {}{}",
                status.count,
                status.skipped,
                time(status.at),
                if status.truncated {
                    " · Partial list"
                } else {
                    ""
                }
            ),
            Mode::Checking => "Checking…".into(),
            Mode::Writing => "Updating the reviewed page…".into(),
            Mode::Disconnected => status
                .message
                .unwrap_or("Disconnected · Enter a session credential to check.")
                .into(),
            Mode::Retry => status.message.unwrap_or("Check the source again.").into(),
        };
        let (check, reconnect, detach, edit) =
            (store.clone(), store.clone(), store.clone(), store.clone());
        let busy = matches!(status.mode, Mode::Checking | Mode::Writing);
        let label = if store.ask {
            "Edits · Ask first"
        } else {
            "Read only"
        };
        panel(t)
            .child(line().child(title(store.label())).child(note(t, label)))
            .child(note(t, store.address.clone()))
            .child(
                note(t, text.clone())
                    .children(woven_ui::probe::track(format!("store-status-{i}"), text)),
            )
            .child(
                line()
                    .flex_wrap()
                    .when(!busy && status.mode != Mode::Disconnected, |el| {
                        el.child(
                            button(("store-check", i), t, "Check now", Weight::Plain).on_press(
                                cx.listener(move |v, _, _, cx| {
                                    v.store_apply(Action::Check(check.clone()), cx)
                                }),
                            ),
                        )
                    })
                    .when(!busy, |el| {
                        el.child(
                            button(("store-reconnect", i), t, "Reconnect…", Weight::Plain)
                                .on_press(cx.listener(move |v, _, window, cx| {
                                    v.store_setup(
                                        reconnect.kind,
                                        Some(reconnect.clone()),
                                        window,
                                        cx,
                                    )
                                })),
                        )
                    })
                    .when(!busy && store.kind == Adapter::GBrain, |el| {
                        el.child(
                            button(
                                ("store-permission", i),
                                t,
                                if store.ask {
                                    "Read only…"
                                } else {
                                    "Ask first…"
                                },
                                Weight::Plain,
                            )
                            .on_press(cx.listener(
                                move |v, _, _, cx| {
                                    v.store_prompt(Action::AllowEdit(edit.clone(), !edit.ask), cx)
                                },
                            )),
                        )
                    })
                    .child(
                        button(("store-disconnect", i), t, "Disconnect…", Weight::Plain).on_press(
                            cx.listener(move |v, _, _, cx| {
                                v.store_prompt(Action::Disconnect(detach.clone()), cx)
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }
    pub(in crate::woven2_settings) fn close_memory_forms(
        &mut self,
        close_transfer: bool,
        cx: &mut Context<Self>,
    ) {
        if self.linked.service.is_some()
            || (close_transfer && matches!(self.page, Page::Linked(Some(_))))
        {
            self.go(Page::Linked(None), cx);
        }
        if close_transfer && self.transfer.is_some() {
            self.go(Page::List, cx);
        }
    }
}
