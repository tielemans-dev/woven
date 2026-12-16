mod command;
use super::Services;
use super::panels::{callout, field, heading, input, line, note, panel, theme, title};
use crate::agents::{
    self,
    local_access::{Client, Scope, TaskAccess, client_name},
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, Render, SharedString, Window, div, prelude::*,
    px,
};
use std::path::Path;
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

const OFF: &str = "Open a regular profile to manage its local clients.";
const GONE: &str = "The client is no longer available in this profile.";
const MISSING: &str = "The local command is unavailable in this build.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Terminal,
    Claude,
    Codex,
    Other,
}

fn quoted(word: &str) -> String {
    if cfg!(windows) {
        format!("'{}'", word.replace('\'', "''"))
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

fn setup(client: &Client, path: &Path, kind: Setup) -> Option<(String, String)> {
    let program = path
        .to_str()
        .filter(|s| !s.chars().any(|c| c.is_control()))?;
    let name = format!(
        concat!(env!("PRODUCT_NAME"), "-{}"),
        &client.id.rsplit('-').next()?.get(..12)?
    );
    let command = quoted(program);
    let args = client.args();
    let launch = format!("{command} {}", args.join(" "));
    let id = &client.id;
    Some(match kind {
        Setup::Terminal => {
            let run = if cfg!(windows) { "& " } else { "" };
            let first = match client.scope {
                Scope::Memory | Scope::Library => "memory list",
                Scope::Skills => "skills list",
                Scope::History => "history search 'example'",
                Scope::Tasks => "task list or task submit example-1 - to read a prompt from stdin",
                Scope::Trigger => {
                    "fire <key> to run the approved routine. Use a unique delivery key for each event"
                }
            };
            (
                format!("{run}{command} --client {id} guide"),
                format!(
                    "Run the guide, then replace guide with {first}. Results and errors are JSON."
                ),
            )
        }
        Setup::Claude => (
            format!("claude mcp add --scope user --transport stdio {name} -- {launch}"),
            format!(
                "Run in a terminal and restart Claude Code. To remove this entry, run claude mcp remove --scope user {name}."
            ),
        ),
        Setup::Codex => (
            format!("codex mcp add {name} -- {launch}"),
            format!(
                "Run in a terminal and restart Codex. To remove this entry, run codex mcp remove {name}."
            ),
        ),
        Setup::Other => (
            serde_json::to_string_pretty(
                &serde_json::json!({"mcpServers":{(name.clone()):{"command":program,"args":args}}}),
            )
            .ok()?,
            format!(
                "Add {name} to the client’s mcpServers and restart it. Remove only that entry when finished."
            ),
        ),
    })
}

pub(super) struct Developers {
    command: command::Panel,
    services: Services,
    owner: Option<String>,
    name: Entity<TextInput>,
    scope: Scope,
    review: Option<(String, Scope, Option<TaskAccess>)>,
    save_tasks: bool,
    adding: bool,
    open: Option<String>,
    setup: Setup,
    status: Option<&'static str>,
}

impl Developers {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        Self {
            command: command::Panel::default(),
            services,
            owner: None,
            name: input(cx, "Local client name", "For example, Notes assistant"),
            scope: Scope::Memory,
            review: None,
            save_tasks: false,
            adding: false,
            open: None,
            setup: Setup::Terminal,
            status: None,
        }
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.owner = None;
        cx.notify();
    }

    fn clear(&mut self, cx: &mut App) {
        self.command = command::Panel::default();
        self.name = input(cx, "Local client name", "For example, Notes assistant");
        self.scope = Scope::Memory;
        self.review = None;
        self.save_tasks = false;
        self.adding = false;
        self.open = None;
        self.setup = Setup::Terminal;
        self.status = None;
    }

    fn current(&self, cx: &App) -> Result<(Entity<agents::Agents>, u64), &'static str> {
        let a = agents::global(cx).ok_or(OFF)?;
        let space = self.services.app.front_space(cx);
        let owner = a.read(cx).library_profile(space)?;
        if Some(&owner) != self.owner.as_ref() {
            return Err(OFF);
        }
        Ok((a, space))
    }

    fn review(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let (a, space) = self.current(cx)?;
        let name = client_name(&self.name.read(cx).text())?;
        a.read(cx).check_local_scope(space, self.scope)?;
        a.read(cx).local_program().ok_or(MISSING)?;
        let tasks = (self.scope == Scope::Tasks)
            .then(|| a.read(cx).task_access_choice(self.save_tasks))
            .transpose()?;
        self.review = Some((name, self.scope, tasks));
        Ok(())
    }

    fn grant(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let (a, space) = self.current(cx)?;
        let (name, scope, tasks) = self.review.as_ref().ok_or(OFF)?;
        let owner = self.owner.as_deref().ok_or(OFF)?;
        a.read(cx).local_program().ok_or(MISSING)?;
        let client = a.update(cx, |v, cx| {
            v.grant_client(space, owner, name, *scope, tasks.clone(), cx)
        })?;
        self.clear(cx);
        self.open = Some(client.id);
        Ok(())
    }

    fn copy(
        &mut self,
        id: &str,
        kind: Setup,
        cx: &mut Context<Self>,
    ) -> Result<&'static str, &'static str> {
        let (a, space) = self.current(cx)?;
        let v = a.read(cx);
        let client = v
            .local_clients(space)
            .into_iter()
            .find(|c| c.id == id)
            .ok_or(GONE)?;
        v.check_local_scope(space, client.scope)?;
        let path = v.local_program().ok_or(MISSING)?;
        let (text, _) = setup(&client, &path, kind).ok_or(MISSING)?;
        if agents::personal::private_test() {
            return Ok("Setup checked. Clipboard unchanged in test mode.");
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        Ok("Copied setup")
    }

    fn add(&self, t: &'static Theme, profile: &str, cx: &mut Context<Self>) -> AnyElement {
        let cancel = button("local-cancel", t, "Cancel", Weight::Plain).on_press(cx.listener(
            |me, _, _, cx| {
                me.clear(cx);
                cx.notify();
            },
        ));
        if let Some((name, scope, tasks)) = &self.review {
            if let Some(tasks) = tasks {
                let retention = if tasks.save {
                    concat!(
                        "Save tasks is on. Conversations stay in ",
                        env!("PRODUCT_TITLE"),
                        " after this grant ends."
                    )
                } else {
                    concat!(
                        "Temporary tasks disappear from ",
                        env!("PRODUCT_TITLE"),
                        " when this grant ends."
                    )
                };
                return callout(t).child(heading(format!("Allow {name} to request text-only tasks?")))
                    .child(note(t,format!("{profile} profile · {}",tasks.label())))
                    .child(note(t,"Review each prompt and each answer before sharing. The model may charge for requests. The client can see status and stop its tasks. It can’t access tabs, tools, files or other tasks."))
                    .child(note(t,retention))
                    .child(note(t,if cfg!(target_os="macos") {
                        "Apps running as you can use the local connection file. Access ends on lock, quit, revoke or 15 minutes idle. Active tasks prevent idle expiry. Revoking stops them."
                    } else {
                        "Apps running as you can use the local connection file. Access ends on quit, revoke or 15 minutes idle. Active tasks prevent idle expiry. Revoking stops them."
                    }))
                    .child(line().justify_end().child(cancel).child(button("local-confirm",t,"Allow task requests",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                        me.status=me.grant(cx).err();
                        cx.notify();
                    })))).into_any_element();
            }
            let offered = match scope {
                Scope::Tasks | Scope::Trigger => {
                    return panel(t)
                        .child(note(t, "Review the selected model again."))
                        .child(cancel)
                        .into_any_element();
                }
                Scope::Memory => {
                    "Search active memories and list their names. Briefing notes and linked files stay private."
                }
                Scope::Skills => "List enabled skills by name.",
                Scope::Library => {
                    "Search and list active memories and enabled skills. Briefing notes and linked files stay private."
                }
                Scope::History => {
                    "Search unlocked Timeline text and list matching sites and times. Pausing or locking history ends access."
                }
            };
            return callout(t).child(heading(format!("Allow {name} to search {}?",scope.label().to_lowercase())))
                .child(note(t,format!("{profile} profile · Read only. {offered}")))
                .child(note(t,"Each full read needs your approval here. The client can keep what it receives. This grants no browser control, desktop control or edits."))
                .child(note(t,if cfg!(target_os="macos"){"Apps running as you can use the local connection file. Access ends on lock, quit or 15 minutes without a successful request."}else{"Apps running as you can use the local connection file. Access ends on quit or 15 minutes without a successful request."}))
                .child(line().justify_end().child(cancel).child(button("local-confirm",t,"Allow read access",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                    me.status=me.grant(cx).err();
                    cx.notify();
                })))).into_any_element();
        }
        let choices = Scope::ALL
            .into_iter()
            .filter(|s| *s != Scope::Trigger)
            .enumerate()
            .map(|(i, scope)| {
                let weight = if scope == self.scope {
                    Weight::Quiet
                } else {
                    Weight::Plain
                };
                button(
                    SharedString::from(format!("local-scope-{i}")),
                    t,
                    scope.label(),
                    weight,
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.scope = scope;
                    me.status = None;
                    cx.notify();
                }))
            });
        panel(t)
            .child(heading("Add a local client"))
            .child(field(t, "local-name", "Local client name", &self.name))
            .child(line().flex_wrap().children(choices))
            .when(self.scope==Scope::Tasks,|panel|{
                let toggle=woven_ui::skin::switch("local-save-tasks",self.save_tasks,t.ink,move|on,progress|woven_ui::settings::toggle(t,on,progress))
                    .on_change(cx.listener(|me,on:&bool,_,cx|{cx.stop_propagation();me.save_tasks=*on;cx.notify();}));
                panel.child(line().child(title("Save tasks")).child(div().relative().children(woven_ui::probe::track("local-save-tasks","Save tasks")).child(toggle)))
                    .child(note(t,"Use the selected chat model. Leave Save tasks off to remove conversations when this client’s access ends."))
            })
            .when(self.scope!=Scope::Tasks,|el|el.child(note(t,"History and task access each require their own grant.")))
            .child(line().justify_end().child(cancel).child(
                button("local-review", t, "Review access…", Weight::Quiet).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.status = me.review(cx).err();
                        cx.notify();
                    },
                )),
            ))
            .into_any_element()
    }

    fn client(
        &self,
        t: &'static Theme,
        client: &Client,
        program: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let expanded = self.open.as_ref() == Some(&client.id);
        let id = client.id.clone();
        let revoke = id.clone();
        let mut row = panel(t)
            .child(
                line()
                    .flex_wrap()
                    .child(title(client.label()))
                    .child(
                        button(
                            SharedString::from(format!("local-setup-{}", client.number)),
                            t,
                            if expanded { "Hide setup" } else { "Show setup" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.open = (!expanded).then(|| id.clone());
                            me.setup = Setup::Terminal;
                            me.status = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            SharedString::from(format!("local-revoke-{}", client.number)),
                            t,
                            "Revoke",
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            let ok = me.current(cx).is_ok_and(|(a, space)| {
                                a.update(cx, |v, cx| v.revoke_local(space, &revoke, cx))
                            });
                            if me.open.as_ref() == Some(&revoke) {
                                me.open = None;
                            }
                            me.status = Some(if ok {
                                "Access ended. Remove the old entry in the client too."
                            } else {
                                GONE
                            });
                            cx.notify();
                        })),
                    ),
            )
            .child(note(
                t,
                match &client.tasks {
                    Some(access) => format!(
                        "Text-only tasks · {} · {} · Revoke stops active tasks",
                        access.label(),
                        if access.save { "Saved" } else { "Temporary" }
                    ),
                    None if client.scope==Scope::Trigger=>"Routine trigger · Manage limits and suspension in Routines. Revoke stops its active run.".to_owned(),
                    None => format!(
                        "{} · Read only · Ends after 15 min idle",
                        client.scope.label()
                    ),
                },
            ));
        if expanded {
            let modes = [
                ("terminal", "Terminal", Setup::Terminal),
                ("claude", "Claude Code", Setup::Claude),
                ("codex", "Codex", Setup::Codex),
                ("other", "Other MCP", Setup::Other),
            ];
            row = row.child(line().flex_wrap().children(modes.into_iter().map(
                |(key, label, kind)| {
                    let weight = if self.setup == kind {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    };
                    button(
                        SharedString::from(format!("local-config-{key}")),
                        t,
                        label,
                        weight,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.setup = kind;
                        me.status = None;
                        cx.notify();
                    }))
                },
            )));
            if let Some((text, help)) = program.and_then(|path| setup(client, path, self.setup)) {
                let copy = client.id.clone();
                let kind = self.setup;
                row = row
                    .child(note(t, help))
                    .child(
                        div()
                            .relative()
                            .min_w_0()
                            .children(woven_ui::probe::track(
                                "local-config",
                                text.replace('\n', " "),
                            ))
                            .child(note(t, text)),
                    )
                    .child(
                        line()
                            .child(
                                button("local-copy", t, "Copy setup", Weight::Quiet).on_press(
                                    cx.listener(move |me, _, _, cx| {
                                        me.status =
                                            Some(me.copy(&copy, kind, cx).unwrap_or_else(|m| m));
                                        cx.notify();
                                    }),
                                ),
                            )
                            .children(self.status.map(|message| {
                                div()
                                    .relative()
                                    .children(woven_ui::probe::track("local-status", message))
                                    .child(note(t, message))
                            })),
                    );
            } else {
                row = row.child(note(t, MISSING));
            }
        }
        row.into_any_element()
    }
}

impl Render for Developers {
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
        let v = a.read(cx);
        let profile = v.local_profile_name(&folder);
        let program = v.local_program();
        let clients = v.local_clients(space);
        let approvals = clients
            .iter()
            .flat_map(|c| v.tool_reviews_in(space, Some(&c.id)))
            .collect::<Vec<_>>();
        let mut root=div().flex().flex_none().flex_col().gap(px(12.)).min_w_0()
            .children(approvals.into_iter().map(|r|super::rules::approval(t,space,r)))
            .child(self.commands(&a,&folder,t,cx))
            .child(panel(t)
                .child(line().child(heading("Local clients")).child(note(t,format!("{profile} profile"))))
                .child(note(t,"Grant a command or MCP client access to memories, skills, history or text-only tasks. Separate from browser control. Revoke any time.")));
        if self.open.is_none()
            && let Some(message) = self.status
        {
            root = root.child(
                div()
                    .relative()
                    .children(woven_ui::probe::track("local-status", message))
                    .child(note(t, message)),
            );
        }
        if program.is_none() {
            root = root.child(note(t, MISSING));
        } else if self.adding {
            root = root.child(self.add(t, &profile, cx));
        } else {
            root = root.child(line().child(
                button("local-add", t, "Add local client…", Weight::Quiet).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.clear(cx);
                        me.adding = true;
                        cx.notify();
                    },
                )),
            ));
        }
        root.children(
            clients
                .iter()
                .map(|client| self.client(t, client, program.as_deref(), cx)),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_uses_only_the_handle_and_a_distinct_server_name() {
        let client = Client {
            id: Scope::Memory.id("a unique ticket phrase"),
            name: "Private local label".into(),
            number: 4,
            paired: false,
            tasks: None,
            scope: Scope::Memory,
        };
        let program = Path::new("/My App/Martin's Browser/ilo-command");
        for kind in [Setup::Terminal, Setup::Codex, Setup::Claude, Setup::Other] {
            let (text, help) = setup(&client, program, kind).unwrap();
            assert!(text.contains(&client.id));
            assert!(!text.contains("ticket phrase") && !text.contains(&client.name));
            match kind {
                Setup::Other => {
                    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                    let servers = value["mcpServers"].as_object().unwrap();
                    assert_eq!(servers.len(), 1);
                    let (name, entry) = servers.iter().next().unwrap();
                    assert!(
                        name.starts_with(concat!(env!("PRODUCT_NAME"), "-")) && help.contains(name)
                    );
                    assert_eq!(entry["args"], serde_json::json!(client.args()));
                    assert_eq!(entry["command"], program.to_str().unwrap());
                    assert!(entry.get("env").is_none());
                }
                _ => {
                    assert!(text.contains(if cfg!(windows) {
                        "Martin''s"
                    } else {
                        "Martin'\\''s"
                    }));
                    assert_eq!(text.ends_with(" guide"), kind == Setup::Terminal);
                }
            }
        }
        assert!(
            setup(
                &client,
                Path::new("/line\nbreak/ilo-command"),
                Setup::Terminal
            )
            .is_none()
        );
    }
}
