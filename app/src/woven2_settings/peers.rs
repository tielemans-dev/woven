use super::Services;
use super::panels::{field, heading, input, line, note, panel, section, setting, theme, title};
use crate::agents::{
    self,
    local_access::{ConnectionState, PeerReview, PeerRow, RemoteOptions, Route},
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, Render, SharedString, Task, Window, div,
    prelude::*, px,
};
use woven_agents::peer::{self, Role};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

const OFF: &str = "Open a regular profile to manage its channels.";
const LOST: &str = "This pairing is no longer available.";
type Result<T = ()> = std::result::Result<T, &'static str>;

pub(super) struct Channels {
    services: Services,
    owner: Option<String>,
    invitation: Entity<TextInput>,
    device: Entity<TextInput>,
    adding: bool,
    worker: bool,
    role: Role,
    review: Option<PeerReview>,
    expiry: Option<Task<()>>,
    status: Option<&'static str>,
    copied: bool,
    opened: Option<String>,
}

pub(super) fn date(when: u64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(when as i64, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%a %e %b · %H:%M %Z")
                .to_string()
        })
        .unwrap_or_default()
}

fn authority(role: Role) -> &'static str {
    match role {
        Role::Owner => {
            "The owner can request, follow and stop its own tasks. Archiving and deleting a task need separate approval."
        }
        Role::Member => {
            "A member can request, follow and stop its own tasks. It can’t archive or delete them."
        }
        Role::Status => {
            "This sender can only check the status of its existing tasks. It can’t start, change, stop or read them."
        }
    }
}

fn toggle(
    t: &'static Theme,
    id: impl Into<SharedString>,
    label: &'static str,
    on: bool,
    cx: &mut Context<Channels>,
    change: impl Fn(&mut Channels, bool, &mut Context<Channels>) -> Result + 'static,
) -> AnyElement {
    let id = id.into();
    let control = woven_ui::skin::switch(id.clone(), on, t.ink, move |on, progress| {
        woven_ui::settings::toggle(t, on, progress)
    })
    .on_change(cx.listener(move |me, on: &bool, _, cx| {
        cx.stop_propagation();
        me.status = change(me, *on, cx).err();
        cx.notify();
    }));
    line()
        .child(title(label))
        .child(
            div()
                .relative()
                .children(woven_ui::probe::track(id, label))
                .child(control),
        )
        .into_any_element()
}

impl Channels {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        Self {
            services,
            owner: None,
            invitation: input(
                cx,
                "Pairing request",
                "Paste the request from the other device",
            ),
            device: input(cx, "This computer’s name", "For example, Studio"),
            adding: false,
            worker: false,
            role: Role::Owner,
            review: None,
            expiry: None,
            status: None,
            copied: false,
            opened: None,
        }
    }

    fn clear(&mut self, cx: &mut App) {
        self.invitation = input(
            cx,
            "Pairing request",
            "Paste the request from the other device",
        );
        self.device = input(cx, "This computer’s name", "For example, Studio");
        self.adding = false;
        self.worker = false;
        self.role = Role::Owner;
        self.review = None;
        self.expiry = None;
        self.copied = false;
        self.opened = None;
        self.status = None;
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.owner = None;
        cx.notify();
    }

    fn current(&self, cx: &App) -> Result<(Entity<agents::Agents>, u64)> {
        let a = agents::global(cx).ok_or(OFF)?;
        let space = self.services.app.front_space(cx);
        if a.read(cx).library_profile(space).ok().as_ref() != self.owner.as_ref()
            || self.owner.is_none()
        {
            return Err(OFF);
        }
        Ok((a, space))
    }

    fn settings(
        &mut self,
        on: bool,
        change: impl FnOnce(&mut RemoteOptions),
        cx: &mut Context<Self>,
    ) -> Result {
        let (a, space) = self.current(cx)?;
        let mut options = a.read(cx).remote_options(space).unwrap_or_default();
        change(&mut options);
        a.update(cx, |v, cx| v.set_remote(space, on.then_some(options), cx))?;
        if !on || !options.members && self.role != Role::Owner {
            self.clear(cx);
        }
        Ok(())
    }

    fn review(&mut self, cx: &mut Context<Self>) -> Result {
        let (a, space) = self.current(cx)?;
        let text = self.invitation.read(cx).text();
        let name = self.device.read(cx).text();
        let proposal = a.read(cx).review_peer(space, &text, &name, self.role)?;
        if proposal.worker() != self.worker {
            return Err(if self.worker {
                "Choose a request from the worker command."
            } else {
                "Use Pair a worker for this request."
            });
        }
        let seconds = proposal.until().saturating_sub(peer::now());
        self.review = Some(proposal);
        self.expiry = Some(cx.spawn(async move |me, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(seconds))
                .await;
            _ = me.update(cx, |me, cx| {
                me.clear(cx);
                me.status = Some("The request expired. Start a new pairing on the other device.");
                cx.notify();
            });
        }));
        Ok(())
    }

    fn copy(&mut self, cx: &mut Context<Self>) -> Result {
        let review = self.review.as_ref().ok_or(LOST)?;
        let (a, space) = self.current(cx)?;
        if a.read(cx).remote_options(space).is_none() || peer::now() >= review.until() {
            return Err(LOST);
        }
        let response = review.answer();
        if agents::personal::private_test() {
            if !cfg!(feature = "prod") && std::env::var_os("BROWSER_PEER_FIXTURE").is_some() {
                let path =
                    std::path::PathBuf::from(woven_core_ffi::profile_dir()).join("PairingResponse");
                woven_agents::clients::write_private(&path, response.as_bytes())
                    .map_err(|_| LOST)?;
            }
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(response));
        }
        self.copied = true;
        Ok(())
    }

    fn connect(&mut self, cx: &mut Context<Self>) -> Result {
        let (a, space) = self.current(cx)?;
        let review = self.review.as_ref().ok_or(LOST)?;
        let id = a.update(cx, |a, cx| a.approve_peer(space, review, cx))?;
        self.clear(cx);
        self.opened = Some(id);
        Ok(())
    }

    fn roles(
        &self,
        t: &'static Theme,
        id: Option<&str>,
        selected: Role,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let controls = [Role::Owner, Role::Member, Role::Status]
            .into_iter()
            .enumerate()
            .map(|(i, role)| {
                let key = SharedString::from(format!(
                    "peer-role-{}-{i}",
                    if id.is_some() { "edit" } else { "new" }
                ));
                let id = id.map(str::to_owned);
                button(
                    key,
                    t,
                    role.label(),
                    if role == selected {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    if let Some(id) = &id {
                        me.status = me
                            .current(cx)
                            .and_then(|(a, space)| {
                                a.update(cx, |v, cx| v.change_peer_role(space, id, role, cx))
                            })
                            .err();
                    } else {
                        me.role = role;
                        me.status = None;
                    }
                    cx.notify();
                }))
            });
        line().flex_wrap().children(controls).into_any_element()
    }

    fn pairing(
        &self,
        t: &'static Theme,
        options: RemoteOptions,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cancel = button("peer-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
            |me, _, _, cx| {
                me.clear(cx);
                cx.notify();
            },
        ));
        if let Some(review) = &self.review {
            return panel(t)
                .child(title(format!("Pair with {}?",review.sender())))
                .child(note(t,format!("{} · {} · Request expires {}",review.address(),review.host().role.label(),date(review.until()))))
                .when(review.worker(),|card|card
                    .child(note(t,format!("{} will see “{}” and the profile name “{}”.",review.sender(),review.host().device,review.host().profile)))
                    .child(note(t,"This device can run one text request at a time on its own model. It can’t start tasks here or access browser sessions, files, tools, alerts or other conversations."))
                    .child(note(t,"Review each run in Routines. The other computer can keep a copy of the text you send. Access ends within eight hours. Pause or revoke to stop an active run.")))
                .when(!review.worker(),|card|card
                .child(note(t,format!("The sender will see “{}” and the profile name “{}”.",review.host().device,review.host().profile)))
                .child(note(t,authority(review.host().role)))
                .child(note(t,format!("If this role allows prompts, you review each send and each answer before sharing. Requests to {} may cost money.",review.model())))
                .child(note(t,concat!("No browser, files, tools or other conversations. Access lasts up to eight hours. Revoking stops these temporary tasks and removes them from ", env!("PRODUCT_TITLE"), ".")))
                .child(note(t,"The sender can see its own model ID, effort options and token counts. Group messages need an @mention to start a conversation."))
                .child(toggle(t,"peer-mentions","Require a mention for every group message",review.require_mentions,cx,|me,on,_|{
                    me.review.as_mut().ok_or(LOST)?.require_mentions=on;Ok(())
                }))
                .when(!review.choices().is_empty(),|card|card
                    .child(toggle(t,"peer-models","Allow other models on this connection",review.allow_models,cx,|me,on,_|{
                        me.review.as_mut().ok_or(LOST)?.allow_models=on;Ok(())
                    }))
                    .when(review.allow_models,|p|p.child(note(t,format!("Also available for new conversations · {}",review.choices().join(", ")))))))
                .child(line().child(title("Verify both devices")).child(button("peer-copy",t,if self.copied{"Copy again"}else{"Copy response"},Weight::Quiet)
                    .on_press(cx.listener(|me,_,_,cx|{me.status=me.copy(cx).err();cx.notify();}))))
                .child(note(t,"Paste the response into the listening terminal. Connect only if the codes on both devices match."))
                .child(div().child(review.verification()))
                .child(line().justify_end().child(cancel)
                    .child(button("peer-connect",t,"Codes match · Connect",Weight::Quiet).disabled(!self.copied)
                        .on_press(cx.listener(|me,_,_,cx|{me.status=me.connect(cx).err();cx.notify();}))))
                .into_any_element();
        }
        panel(t).child(heading(if self.worker{"Pair a worker"}else{"Pair a personal assistant"}))
            .child(note(t,"Run this command on the other computer with its private IP address. Port 0 picks an available port."))
            .when(self.worker,|p|p
                .child(div().child(concat!(env!("COMMAND_NAME"), " host work Studio 192.168.1.20:0 http://127.0.0.1:11434/v1 my-model")))
                .child(note(t,"Use the local model server’s port and exact model ID. It must support OpenAI-compatible requests without a key. Only this computer can send reviewed text to the worker. Type stop in that terminal to disconnect.")))
            .when(!self.worker,|p|p.child(div().child(concat!(env!("COMMAND_NAME"), " host listen Laptop 192.168.1.20:0"))))
            .child(note(t,"Exchange the two pairing texts directly or over a trusted channel. Requests expire in one hour."))
            .child(field(t,"peer-invitation","Pairing request",&self.invitation))
            .child(field(t,"peer-device","This computer’s name",&self.device))
            .when(!self.worker && options.members,|p|p.child(self.roles(t,None,self.role,cx)))
            .when(!self.worker,|p|p.child(note(t,authority(self.role))))
            .child(line().justify_end().child(cancel)
                .child(button("peer-review",t,"Review pairing…",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                    me.status=me.review(cx).err();cx.notify();
                })))).into_any_element()
    }

    fn sender(
        &self,
        t: &'static Theme,
        number: usize,
        row: &PeerRow,
        options: RemoteOptions,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id.clone();
        let open = self.opened.as_ref() == Some(&id);
        let state = match row.state {
            ConnectionState::Connecting => "Connecting…",
            ConnectionState::Online => "Connected",
            ConnectionState::Offline if row.verified => "Offline",
            ConnectionState::Offline => "Couldn’t verify",
        };
        let mut card = panel(t)
            .child(
                line()
                    .child(title(row.name.clone()))
                    .child(note(t, state))
                    .child(
                        button(
                            SharedString::from(format!("peer-show-{number}")),
                            t,
                            if open { "Hide" } else { "Details" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.opened = (!open).then(|| id.clone());
                            me.status = None;
                            cx.notify();
                        })),
                    ),
            )
            .child(note(
                t,
                format!(
                    "{} · {} · Expires {}",
                    if row.worker {
                        "Private worker"
                    } else {
                        row.host.role.label()
                    },
                    row.address,
                    date(row.until)
                ),
            ));
        if open {
            if row.worker {
                card = card.child(note(
                    t,
                    format!(
                        "{} · {} profile · One owner",
                        row.host.device, row.host.profile
                    ),
                ));
                if row.state == ConnectionState::Online {
                    if let Some(info) = &row.availability {
                        let ready = if row.active || info.busy {
                            "Busy"
                        } else if info.ready() {
                            "Ready"
                        } else {
                            "Model unavailable"
                        };
                        let context = info
                            .context
                            .map(|n| format!(" · {n} tokens"))
                            .unwrap_or_default();
                        card = card
                            .child(note(
                                t,
                                format!(
                                    "{} · {} · {} logical CPUs",
                                    info.system, info.architecture, info.processors
                                ),
                            ))
                            .child(
                                line()
                                    .child(title(format!("{} · {ready}{context}", info.model)))
                                    .child(
                                        button("worker-check", t, "Check now", Weight::Plain)
                                            .disabled(row.active || info.busy)
                                            .on_press(cx.listener({
                                                let id = row.id.clone();
                                                move |me, _, _, cx| {
                                                    me.status = me
                                                        .current(cx)
                                                        .and_then(|(a, space)| {
                                                            a.update(cx, |v, cx| {
                                                                v.check_worker(space, &id, cx)
                                                            })
                                                        })
                                                        .err();
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            );
                    } else {
                        card = card.child(note(t, "Checking the local model…"));
                    }
                    if row.active {
                        let id = row.id.clone();
                        card = card.child(line().child(
                            button("worker-stop", t, "Stop run", Weight::Quiet).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    me.status = me
                                        .current(cx)
                                        .and_then(|(a, space)| {
                                            a.update(cx, |v, cx| v.stop_worker(space, &id, cx))
                                        })
                                        .err();
                                    cx.notify();
                                }),
                            ),
                        ));
                    }
                }
            } else {
                card = card.child(note(
                    t,
                    format!(
                        "{} · {} profile · {}",
                        row.host.device, row.host.profile, row.model
                    ),
                ));
                if options.members {
                    card = card.child(self.roles(t, Some(&row.id), row.host.role, cx));
                }
                card = card.child(note(t, authority(row.host.role)));
            }
            if row.state == ConnectionState::Offline {
                card=card.child(note(t,"Check that the original terminal is still listening. Reconnect uses the same keys and profile. Interrupted prompts won’t be resent."));
            }
            if row.verified && !row.worker {
                card=card.child(note(t,"Use these commands on the paired device for its task list and MCP connection."))
                    .child(div().child(format!(concat!(env!("COMMAND_NAME"), " --host {} task list"),row.name)))
                    .child(div().child(format!(concat!(env!("COMMAND_NAME"), " --host {} --mcp"),row.name)));
                if row.host.role.allows(peer::message::TOOL) {
                    let mention = if row.require_mentions {
                        "Start every group message with @bot."
                    } else {
                        "Start each group conversation with @bot."
                    };
                    card = card
                        .child(div().child(format!(concat!(env!("COMMAND_NAME"), " --host {} message"), row.name)))
                        .child(note(t,format!("Send one JSON message on standard input. {mention} Use /sessions, /model, /effort and /usage within each conversation.")))
                        .child(note(t,format!("Allowed models · {}",row.models)));
                }
                if options.route != Route::Off {
                    let id = row.id.clone();
                    card = card.child(toggle(
                        t,
                        "peer-alerts",
                        "Allow status alerts",
                        row.alerts,
                        cx,
                        move |me, on, cx| {
                            let (a, space) = me.current(cx)?;
                            a.update(cx, |v, cx| v.set_peer_alerts(space, &id, on, cx))
                        },
                    ));
                    if row.alerts {
                        card = card.child(note(
                            t,
                            format!(
                                concat!(
                                    "{} waiting for delivery · ",
                                    env!("COMMAND_NAME"),
                                    " host alerts {}"
                                ),
                                row.pending, row.name
                            ),
                        ));
                    }
                }
            }
            let pause = row.id.clone();
            let revoke = row.id.clone();
            let reconnect = row.id.clone();
            card = card
                .child(note(
                    t,
                    if row.worker{"Review runs in Routines. Pause disconnects and stops the current run. Revoke ends this pairing. Finished results stay in your task history."}else{"Pause to disconnect while approved tasks finish. Revoke stops them and removes their temporary conversations."},
                ))
                .child(
                    line()
                        .justify_end()
                        .child(button("peer-revoke", t, "Revoke", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.status = me
                                    .current(cx)
                                    .and_then(|(a, space)| {
                                        a.update(cx, |v, cx| v.revoke_local(space, &revoke, cx))
                                            .then_some(())
                                            .ok_or(LOST)
                                    })
                                    .err();
                                me.opened = None;
                                cx.notify();
                            }),
                        ))
                        .when(row.state == ConnectionState::Online,|el|el.child(
                            button("peer-pause",t,"Pause",Weight::Plain).on_press(cx.listener(move|me,_,_,cx|{
                                me.status=me.current(cx).and_then(|(a,space)|a.update(cx,|v,cx|v.pause_peer(space,&pause,cx))).err();
                                cx.notify();
                            }))
                        ))
                        .when(row.state == ConnectionState::Offline, |el| {
                            el.child(
                                button("peer-reconnect", t, "Reconnect", Weight::Quiet).on_press(
                                    cx.listener(move |me, _, _, cx| {
                                        me.status = me
                                            .current(cx)
                                            .and_then(|(a, space)| {
                                                a.update(cx, |v, cx| {
                                                    v.connect_peer(space, &reconnect, cx)
                                                })
                                            })
                                            .err();
                                        cx.notify();
                                    }),
                                ),
                            )
                        }),
                );
        }
        card.into_any_element()
    }

    fn alerts(
        &self,
        t: &'static Theme,
        options: RemoteOptions,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choices = [
            (Route::Off, "Off"),
            (Route::Latest, "Latest sender"),
            (Route::All, "All allowed"),
        ];
        panel(t).child(heading("Status alerts"))
            .child(note(t,"Share the status and time of paired tasks in this profile. Allow each recipient in Details. Prompts, answers and task names stay private."))
            .child(line().flex_wrap().children(choices.into_iter().enumerate().map(|(i,(route,name))|{
                button(SharedString::from(format!("peer-route-{i}")),t,name,if options.route==route{Weight::Quiet}else{Weight::Plain})
                    .on_press(cx.listener(move|me,_,_,cx|{
                        me.status=me.settings(true,|options|options.route=route,cx).err();
                        cx.notify();
                    }))
            })))
            .when(options.route!=Route::Off,|p|p.child(note(t,"The latest 48 undelivered alerts wait for reconnection. Turning alerts off clears pending delivery and recipient choices.")))
            .into_any_element()
    }
}

impl Render for Channels {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(w, cx);
        let space = self.services.app.front_space(cx);
        let a = agents::global(cx);
        let owner = a
            .as_ref()
            .and_then(|a| a.read(cx).library_profile(space).ok());
        if self.owner != owner {
            self.clear(cx);
            self.owner = owner.clone();
        }
        let (Some(a), Some(folder)) = (a, owner) else {
            return panel(t).child(note(t, OFF)).into_any_element();
        };
        let agents = a.read(cx);
        let options = agents.remote_options(space);
        let rows = agents.peer_rows(space);
        let profile_name = agents.local_profile_name(&folder);
        let approvals = rows
            .iter()
            .flat_map(|r| agents.tool_reviews_in(space, Some(&r.id)))
            .collect::<Vec<_>>();
        if options.is_none() && self.adding {
            self.clear(cx);
        }
        if self
            .review
            .as_ref()
            .is_some_and(|r| r.until() <= peer::now())
        {
            self.clear(cx);
            self.status = Some("The request expired. Start a new pairing.");
        }
        let mut root=div().flex().flex_none().flex_col().min_w_0().gap(px(12.))
            .children(approvals.into_iter().map(|r|super::rules::approval(t,space,r)))
            .child(panel(t)
                .child(toggle(t,"peer-enable","Private pairing",options.is_some(),cx,|me,on,cx|me.settings(on,|_|{},cx)))
                .child(note(t,format!("Connect a personal assistant or a worker you run yourself to the {} profile. You choose the device and review each request.",profile_name)))
                .child(note(t,if cfg!(target_os="macos"){"Access ends on lock or quit. Turning this off disconnects senders and workers and stops their tasks."}else{"Access ends on quit. Turning this off disconnects senders and workers and stops their tasks."})));
        if let Some(message) = self.status {
            root = root.child(panel(t).child(note(t, message)));
        }
        if let Some(options) = options {
            if self.adding {
                root = root.child(self.pairing(t, options, cx));
            } else {
                let has_owner = rows.iter().any(|r| !r.worker && r.host.role == Role::Owner);
                let full = has_owner && !options.members;
                root=root.child(panel(t)
                    .child(line().child(heading("Personal assistants"))
                        .child(button("peer-add",t,"Pair a sender…",Weight::Quiet).disabled(full).on_press(cx.listener(move|me,_,_,cx|{
                            me.clear(cx);
                            me.role=if has_owner{Role::Member}else{Role::Owner};
                            me.adding=true;
                            cx.notify();
                        }))))
                    .child(toggle(t,"peer-members","Allow additional senders",options.members,cx,|me,on,cx|me.settings(true,|o|o.members=on,cx)))
                    .child(note(t,"One owner per profile. Turning this off revokes members and status-only senders. Only you can change access on this computer.")));
                root = root.children(
                    rows.iter()
                        .enumerate()
                        .filter(|(_, r)| !r.worker)
                        .map(|(i, r)| self.sender(t, i, r, options, cx)),
                );
                if rows.iter().any(|r| !r.worker) {
                    root = root.child(self.alerts(t, options, cx));
                }
                root=root.child(panel(t)
                    .child(line().child(heading("Private workers"))
                        .child(button("worker-add",t,"Pair a worker…",Weight::Quiet)
                            .on_press(cx.listener(|me,_,_,cx|{
                                me.clear(cx);me.adding=true;me.worker=true;cx.notify();
                            }))))
                    .child(note(t,"Run a routine once on a model on another computer you control. Nothing runs there automatically.")))
                    .children(rows.iter().enumerate().filter(|(_,r)|r.worker).map(|(i,r)|self.sender(t,i,r,options,cx)));
            }
        }
        root.child(section(
            t,
            Some("Messaging apps"),
            vec![
                setting(
                    t,
                    "channels-messages",
                    "Apple Messages",
                    None,
                    note(t, "Coming later"),
                ),
                setting(
                    t,
                    "channels-bots",
                    "Slack, Telegram and Discord",
                    None,
                    note(t, "Coming later"),
                ),
            ],
        ))
        .into_any_element()
    }
}
