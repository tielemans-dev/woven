use super::*;

fn lines(s: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for ch in s.chars() {
        if n >= 60 {
            out.push('\n');
            n = 0;
        }
        if ch == '\n' {
            n = 0;
        } else {
            n += 1;
        }
        out.push(ch);
    }
    out
}
impl Manager {
    pub(super) fn index(
        &self,
        t: &'static Theme,
        servers: &[Server],
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut saved=panel(t).child(line().child(heading("MCP servers"))
            .child(button("mcp-add",t,"Add connector",Weight::Quiet).on_press(cx.listener(|me,_,w,cx|me.edit(None,0,w,cx)))))
            .child(note(t,"On this device and profile only. You choose when to connect, which tool to run and whether to attach its result."));
        for (i, s) in servers.iter().cloned().enumerate() {
            let subtitle = if !s.enabled {
                "Disabled"
            } else if s.transport == Transport::Command {
                "Local · approval required"
            } else if s.auth != Auth::None {
                "Credential required"
            } else {
                "Ready to test"
            };
            saved = saved.child(
                ruled(t)
                    .child(title(s.name.clone()))
                    .child(note(t, subtitle))
                    .child(
                        button(("mcp-open", i), t, "Details", Weight::Quiet)
                            .on_press(cx.listener(move |me, _, _, cx| me.open(s.clone(), cx))),
                    ),
            );
        }
        let mut presets = panel(t).child(line().child(heading("Available connections")));
        for (i, label, address) in [
            (1usize, "Figma Desktop", "Local server"),
            (2, "Figma", "Remote HTTPS"),
            (3, "Granola", "Remote HTTPS"),
            (4, "Blender", "Your own local bridge"),
        ] {
            presets = presets.child(
                ruled(t).child(title(label)).child(note(t, address)).child(
                    button(("mcp-preset", i), t, "Set up", Weight::Quiet)
                        .disabled(i == 4 && !cfg!(target_os = "macos"))
                        .on_press(cx.listener(move |me, _, w, cx| me.edit(None, i, w, cx))),
                ),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(12.))
            .child(saved)
            .child(presets)
            .into_any_element()
    }
    fn back_button(
        &self,
        t: &'static Theme,
        id: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> AnyElement {
        button(id, t, label, Weight::Plain)
            .on_press(cx.listener(|me, _, _, cx| me.back(cx)))
            .into_any_element()
    }
    pub(super) fn form(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let local = self.transport == Transport::Command;
        let editing = self.current.is_some();
        let valid = self.settings(cx);
        let mut mode = line().child(title("Type"));
        for (i, (kind, label)) in [
            (Transport::Http, "Remote HTTPS"),
            (Transport::Command, "Command"),
        ]
        .into_iter()
        .enumerate()
        {
            mode = mode.child(
                button(
                    ("mcp-mode", i),
                    t,
                    label,
                    if kind == self.transport {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .disabled(kind == Transport::Command && !cfg!(target_os = "macos"))
                .on_press(cx.listener(move |me, _, w, cx| {
                    if me.transport != kind {
                        me.transport = kind;
                        me.auth = Auth::None;
                        me.error = None;
                        fill(&me.address, "", w, cx);
                        cx.notify();
                    }
                })),
            );
        }
        let mut form = panel(t)
            .child(
                line()
                    .child(heading(if editing {
                        "Edit connector"
                    } else {
                        "Add connector"
                    }))
                    .child(self.back_button(t, "mcp-cancel", "Cancel", cx))
                    .child(
                        button(
                            "mcp-save",
                            t,
                            if editing { "Save" } else { "Add" },
                            Weight::Quiet,
                        )
                        .disabled(valid.is_err())
                        .on_press(cx.listener(|me, _, _, cx| me.save(cx))),
                    ),
            )
            .child(field(t, "mcp-name", "Name", &self.name))
            .child(mode)
            .child(note(
                t,
                if local {
                    "Absolute path to a standalone Mac executable"
                } else {
                    "Server URL"
                },
            ))
            .child(field(
                t,
                "mcp-address",
                "Server URL or local executable",
                &self.address,
            ));
        if local {
            form=form.child(note(t,"Each run needs your approval. The sandbox starts in / with an empty environment, no shell, network or access to personal files. No background launches."));
        } else {
            let mut auth = line().flex_wrap().child(title("Sign-in"));
            for (i, option) in [
                Auth::None,
                Auth::Bearer,
                Auth::ApiKey,
                Auth::Custom(String::new()),
            ]
            .into_iter()
            .enumerate()
            {
                let selected =
                    std::mem::discriminant(&option) == std::mem::discriminant(&self.auth);
                let label = if matches!(option, Auth::Custom(_)) {
                    "Custom header"
                } else {
                    option.label()
                };
                auth = auth.child(
                    button(
                        ("mcp-auth", i),
                        t,
                        label.to_owned(),
                        if selected {
                            Weight::Quiet
                        } else {
                            Weight::Plain
                        },
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.auth = option.clone();
                        cx.notify();
                    })),
                );
            }
            form=form.child(auth)
                .when(matches!(self.auth,Auth::Custom(_)),|form|form
                    .child(field(t,"mcp-header","Header name only",&self.header))
                    .child(note(t,"Use an X- header ending in -Key or -Token, or Api-Key, Api-Token or Private-Token. Only the name is saved.")))
                .child(note(t,"Use HTTPS or HTTP on loopback. Enter credentials at test time. Don’t include a secret in the address. Servers that require an OAuth flow need a compatible access token."));
        }
        form.when(!self.address.read(cx).text().is_empty(), |el| {
            el.children(valid.err().map(|msg| note(t, msg)))
        })
        .child(note(
            t,
            "This address stays on this device. Only an approved test contacts the server.",
        ))
        .into_any_element()
    }
    pub(super) fn detail(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let s = self.current.as_ref().unwrap();
        let mut card = panel(t)
            .child(
                line()
                    .child(heading(s.name.clone()))
                    .when(self.job.is_none(), |el| {
                        el.child(self.back_button(t, "mcp-back", "All servers", cx))
                    }),
            )
            .child(note(t, lines(&s.address)));
        if self.job.is_some() {
            return card
                .child(line().child(title("Waiting for the connector…")).child(
                    button("mcp-stop", t, "Stop", Weight::Quiet).on_press(cx.listener(
                        |me, _, _, cx| {
                            me.reset(cx);
                            me.error = Some(
                                "Stopped waiting. A sent request can still finish on the server.",
                            );
                        },
                    )),
                ))
                .into_any_element();
        }
        if self.remove {
            return card.child(note(t,"Remove this device’s connector settings and forget the credential? This leaves the external service unchanged."))
                .child(line().child(button("mcp-remove-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.remove=false;cx.notify();})))
                    .child(button("mcp-remove-confirm",t,"Remove",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|me.update_server(None,cx))))).into_any_element();
        }
        card =
            card.child(
                line()
                    .child(
                        button(
                            "mcp-toggle",
                            t,
                            if s.enabled { "Disable" } else { "Enable" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(|me, _, _, cx| {
                            if let Some(mut item) = me.current.clone() {
                                item.enabled = !item.enabled;
                                item.drafts = false;
                                me.update_server(Some(item), cx)
                            }
                        })),
                    )
                    .child(button("mcp-edit", t, "Edit", Weight::Plain).on_press(
                        cx.listener(|me, _, w, cx| me.edit(me.current.clone(), 0, w, cx)),
                    ))
                    .child(button("mcp-remove", t, "Remove…", Weight::Plain).on_press(
                        cx.listener(|me, _, _, cx| {
                            me.remove = true;
                            cx.notify();
                        }),
                    )),
            );
        if !s.enabled {
            return card
                .child(note(t, "Disabled on this device. Enable to test again."))
                .into_any_element();
        }
        if s.auth != Auth::None {
            card = card
                .child(note(
                    t,
                    format!(
                        "{} · cleared on cancellation, expiry or leaving this connection",
                        s.auth.label()
                    ),
                ))
                .child(field(t, "mcp-secret", "Session credential", &self.secret));
        }
        card = card
            .child(
                ruled(t).child(title("Use results in new tasks")).child(
                    button(
                        "mcp-drafts",
                        t,
                        if s.drafts { "Allowed" } else { "Off" },
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        if let Some(mut item) = me.current.clone() {
                            item.drafts = !item.drafts;
                            me.update_server(Some(item), cx)
                        }
                    })),
                ),
            )
            .child(
                line()
                    .child(title(match &self.tools {
                        None => "Tools".into(),
                        Some(list) => format!("{} tools", list.len()),
                    }))
                    .child(
                        button(
                            "mcp-test",
                            t,
                            if self.tools.is_some() {
                                "Refresh tools"
                            } else {
                                "Test connection"
                            },
                            Weight::Quiet,
                        )
                        .on_press(cx.listener(|me, _, _, cx| me.review(cx))),
                    ),
            );
        if let Some(tools) = &self.tools {
            if tools.len() > 6 {
                card = card.child(search_field(t, "mcp-filter", "Filter tools", &self.filter));
            }
            let q = self.filter.read(cx).text().to_lowercase();
            for (i, tool) in tools
                .iter()
                .enumerate()
                .filter(|(_, tool)| tools.len() <= 6 || tool.name.to_lowercase().contains(&q))
            {
                let allowed = tool.available();
                card = card.child(
                    ruled(t).child(title(tool.name.clone())).child(
                        button(
                            ("mcp-tool", i),
                            t,
                            if allowed { "Review…" } else { "Unavailable" },
                            Weight::Plain,
                        )
                        .disabled(!allowed)
                        .on_press(cx.listener(move |me, _, w, cx| {
                            me.chosen = me.tools.as_ref().and_then(|tools| tools.get(i)).cloned();
                            if me.chosen.is_some() {
                                fill(&me.arguments, "{}", w, cx);
                                me.error = None;
                                me.page = Page::Tool;
                                cx.notify();
                            }
                        })),
                    ),
                );
            }
        }
        card.into_any_element()
    }
    pub(super) fn tool(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let tool = self.chosen.as_ref().unwrap();
        let schema = tool.schema.to_string();
        let supported = schema.len() <= 16 * 1024;
        panel(t)
            .child(
                line()
                    .child(heading(tool.name.clone()))
                    .child(self.back_button(t, "mcp-tool-back", "Back", cx))
                    .child(
                        button("mcp-review", t, "Review call", Weight::Quiet)
                            .disabled(!supported)
                            .on_press(cx.listener(|me, _, _, cx| me.review(cx))),
                    ),
            )
            .child(note(
                t,
                "Arguments · JSON object. Never enter passwords, private keys or login codes.",
            ))
            .child(field(t, "mcp-arguments", "JSON arguments", &self.arguments))
            .when(
                self.current.as_ref().is_some_and(|s| s.auth != Auth::None),
                |el| el.child(field(t, "mcp-secret", "Session credential", &self.secret)),
            )
            .child(note(t, lines(&tool.description)))
            .child(note(
                t,
                if supported {
                    lines(&schema)
                } else {
                    "This schema is too large to review.".to_string()
                },
            ))
            .into_any_element()
    }
    pub(super) fn confirmation(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let review = self.review.as_ref().unwrap();
        let expires = review.expires;
        let call = matches!(review.request, Action::Call(..));
        let local = review.server.transport == Transport::Command;
        let mut card = panel(t)
            .child(line().child(heading(if call {
                "Review one tool call"
            } else {
                "Review connection test"
            })))
            .child(note(
                t,
                format!("{} · {}", review.server.name, review.server.auth.label()),
            ))
            .child(note(t, lines(&review.server.address)));
        if local {
            card=card.child(note(t,"This program runs once inside the Mac sandbox without arguments or environment variables. Only continue if you trust the program."));
        }
        if let Action::Call(tool, args) = &review.request {
            card=card.child(line().child(title(tool.name.clone()))).child(note(t,lines(&args.to_string())))
                .child(note(t,"This call can change data on the service. No result goes to a model automatically. Approval expires in 90 seconds."));
        } else {
            card=card.child(note(t,"The browser will identify itself and request a list of tools. No tools will run or receive browser or conversation data. Approval expires in 90 seconds."));
        }
        card.child(
            line()
                .justify_end()
                .child(self.back_button(t, "mcp-review-cancel", "Cancel", cx))
                .child(
                    button(
                        "mcp-confirm",
                        t,
                        if call {
                            "Run once"
                        } else if local {
                            "Trust and test once"
                        } else {
                            "Connect once"
                        },
                        Weight::Quiet,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| me.send(expires, cx))),
                ),
        )
        .into_any_element()
    }
    pub(super) fn result(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let s = self.current.as_ref().unwrap();
        panel(t)
            .child(
                line()
                    .child(heading("Connector result"))
                    .child(self.back_button(t, "mcp-result-back", "Done", cx))
                    .when(s.drafts, |el| {
                        el.child(
                            button("mcp-new-task", t, "Attach to new task", Weight::Quiet)
                                .on_press(cx.listener(|me, _, _, cx| me.draft(cx))),
                        )
                    }),
            )
            .child(note(
                t,
                "Review this untrusted response before sharing. Only text is shown.",
            ))
            .child(note(t, lines(self.output.as_deref().unwrap_or_default())))
            .into_any_element()
    }
}
