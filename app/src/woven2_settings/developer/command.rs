use super::*;
use crate::{
    agents::{cli, clients::Client::Command},
    build_info,
};
use woven_ui::settings::SettingsRoom;

#[derive(Default)]
pub(super) struct Panel {
    details: bool,
    review: Option<(Action, State)>,
    message: Option<String>,
    checked: Option<String>,
    testing: Option<std::rc::Rc<()>>,
    result: Option<(State, String)>,
}

#[derive(Clone, PartialEq, Eq)]
struct State {
    installed: bool,
    enabled: bool,
    save: bool,
    target: Option<String>,
    owner: String,
    profiles: Vec<(String, String)>,
}

impl State {
    fn read(v: &agents::Agents, owner: &str) -> Self {
        Self {
            installed: v.is_connected(Command),
            enabled: v.other_apps(),
            save: v.save_command_tasks(),
            target: v.command_profile().map(str::to_string),
            owner: owner.to_string(),
            profiles: v
                .allowed_profiles(Command.id())
                .into_iter()
                .map(|p| (p.folder, p.name))
                .collect(),
        }
    }

    fn name(&self, folder: &str) -> &str {
        self.profiles
            .iter()
            .find(|p| p.0 == folder)
            .map(|p| p.1.as_str())
            .unwrap_or("Unavailable")
    }

    fn target_label(&self) -> &str {
        self.target
            .as_ref()
            .map_or("Ask by site", |folder| self.name(folder))
    }
}

#[derive(Clone)]
enum Action {
    Install,
    Repair,
    Remove,
    Access(bool),
    SaveTasks(bool),
    Stop,
    Target(Option<String>),
}
impl Action {
    fn label(&self) -> &'static str {
        match self {
            Self::Install => "Install CLI",
            Self::Repair => "Repair CLI",
            Self::Remove => "Remove CLI",
            Self::Access(true) => "Enable browser access",
            Self::Access(false) => "Turn off browser access",
            Self::Target(_) => "Change profile",
            Self::Stop => "Stop browser sessions",
            Self::SaveTasks(true) => "Save browser tasks",
            Self::SaveTasks(false) => "Use temporary tasks",
        }
    }
    fn detail(&self, s: &State) -> String {
        let location = if cfg!(windows) {
            "your local programs folder"
        } else {
            cli::FOLDER_SHOWN
        };
        match self{
            Self::Install=>format!("Make {} available in {location} for {}. Programs running as you can use the command and its MCP connection when browser access is on. This leaves the access switch as it is.",cli::LINK,s.name(&s.owner)),
            Self::Repair=>"Restore this app’s command and renew its connection. Active command clients will disconnect. The selected profile stays the same.".into(),
            Self::Remove=>concat!("Disconnect command clients and remove ", env!("PRODUCT_TITLE"), "’s command configuration. The browser, other clients and saved tasks stay on this computer.").into(),
            Self::Access(true)=>"Allow all configured browser clients, including the command, to connect. Each client still uses its tool rules, site permissions and access level. This does not grant local memory or desktop access.".into(),
            Self::Access(false)=>"Disconnect all external browser clients. Installed commands and read-only local clients stay in place.".into(),
            Self::Stop => "Stop all active browser CLI and MCP sessions on this device, including those in other profiles. Temporary records expire after 15 idle minutes. Local client grants stay active. Turn off browser access to block new sessions.".into(),
            Self::SaveTasks(true) => concat!("Keep a record of new browser CLI and MCP sessions in ", env!("PRODUCT_TITLE"), " after they end. Records may include page titles, addresses and actions. Current sessions keep their original setting.").into(),
            Self::SaveTasks(false) => "New browser CLI and MCP sessions disappear after 15 idle minutes. Current sessions and saved records stay as they are.".into(),
            Self::Target(folder)=>{
                let to=folder.as_ref().map(|f|format!("the {} profile",s.name(f))).unwrap_or_else(||"automatic selection among all allowed profiles".to_owned());
                format!("Use {to} for the command and its MCP connection. This stops active sessions, cancels requests and resets allowed sites. Tabs outside the new profile return to you.")
            }
        }
    }
}

fn config(program: &Path) -> Option<String> {
    let program = program
        .to_str()
        .filter(|s| !s.chars().any(|c| c.is_control()))?;
    serde_json::to_string_pretty(
        &serde_json::json!({"mcpServers":{(concat!(env!("COMMAND_NAME"), "-browser")):{"command":program,"args":["--mcp"]}}}),
    )
    .ok()
}

impl Developers {
    fn command_change(&mut self, cx: &mut Context<Self>) -> Result<(), &'static str> {
        let (action, expected) = self.command.review.take().ok_or(OFF)?;
        let (a, space) = self.current(cx)?;
        let v = a.read(cx);
        if State::read(v, &v.library_profile(space)?) != expected || v.is_pending(Command) {
            return Err("The setup changed. Check the current profile and try again.");
        }
        let program = v.local_program().is_some() || v.command_flatpak_line().is_some();
        let change = matches!(action, Action::Install | Action::Repair | Action::Remove);
        a.update(cx, |v, cx| -> Result<(), &'static str> {
            match action {
                Action::Access(on) => v.set_other_apps(on, cx),
                Action::Stop => v.stop_agent(Command.id(), cx),
                Action::SaveTasks(on) => v.set_save_command_tasks(on, cx),
                Action::Remove => v.disconnect(Command, cx),
                Action::Install | Action::Repair => {
                    if !program {
                        return Err(MISSING);
                    }
                    if !expected.installed && !v.set_command_profile(Some(&expected.owner), cx) {
                        return Err("Allow this profile for the command first.");
                    }
                    v.connect(Command, cx);
                }
                Action::Target(folder) => {
                    if !v.set_command_profile(folder.as_deref(), cx) {
                        return Err("Choose an available profile.");
                    }
                }
            }
            Ok(())
        })?;
        self.command.testing = None;
        self.command.result = None;
        if change {
            self.command.checked = None;
        }
        Ok(())
    }

    fn command_button(
        &self,
        id: impl Into<SharedString>,
        action: Action,
        label: impl Into<SharedString>,
        s: &State,
        t: &'static Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = s.clone();
        button(id.into(), t, label.into(), Weight::Quiet)
            .on_press(cx.listener(move |me, _, _, cx| {
                me.command.review = Some((action.clone(), s.clone()));
                me.command.message = None;
                cx.notify();
            }))
            .into_any_element()
    }

    fn control(&self, s: &State, t: &'static Theme, cx: &mut Context<Self>) -> AnyElement {
        let mut actions = line().flex_wrap();
        if s.installed {
            actions = actions
                .child(self.command_button("command-repair", Action::Repair, "Repair…", s, t, cx))
                .child(self.command_button("command-remove", Action::Remove, "Remove…", s, t, cx));
        } else {
            actions = actions.child(self.command_button(
                "command-install",
                Action::Install,
                "Install CLI…",
                s,
                t,
                cx,
            ));
        }
        actions = actions
            .child(self.command_button(
                "command-access",
                Action::Access(!s.enabled),
                if s.enabled {
                    "Turn off browser access…"
                } else {
                    "Enable browser access…"
                },
                s,
                t,
                cx,
            ))
            .child(
                button(
                    "command-inspect",
                    t,
                    if self.command.details {
                        "Hide details"
                    } else {
                        "Inspect setup"
                    },
                    Weight::Quiet,
                )
                .on_press(cx.listener(|me, _, _, cx| {
                    me.command.details = !me.command.details;
                    me.command.testing = None;
                    me.command.result = None;
                    me.command.message = None;
                    me.command.checked = me.command.details.then(|| me.check_installation(cx));
                    cx.notify();
                })),
            );
        actions.into_any_element()
    }

    fn test_tabs(&mut self, cx: &mut Context<Self>) {
        if self.command.testing.is_some() {
            return;
        }
        let Ok((a, _)) = self.current(cx) else {
            return;
        };
        let Some(owner) = self.owner.clone() else {
            return;
        };
        let state = State::read(a.read(cx), &owner);
        let work = match a.read(cx).list_command_tabs(&owner) {
            Ok(work) => work,
            Err(why) => {
                self.command.result = Some((state, why.to_owned()));
                cx.notify();
                return;
            }
        };
        let attempt = std::rc::Rc::new(());
        self.command.testing = Some(attempt.clone());
        self.command.result = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let listing = cx.background_spawn(work).await;
            _ = this.update(cx, |me, cx| {
                if me
                    .command
                    .testing
                    .take_if(|a| std::rc::Rc::ptr_eq(a, &attempt))
                    .is_none()
                {
                    return;
                }
                cx.notify();
                if !me.command.details || me.owner.as_ref() != Some(&owner) {
                    return;
                }
                let Ok((a, _)) = me.current(cx) else {
                    return;
                };
                if State::read(a.read(cx), &owner) != state {
                    return;
                }
                let ids = listing.and_then(|out| a.read(cx).command_tab_ids(&owner, &out, cx));
                let text = match ids {
                    Some(ids) if ids.is_empty() => {
                        "No agent tabs are available to this command.".into()
                    }
                    Some(ids) => {
                        let names = ids
                            .iter()
                            .take(20)
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!(
                            "Agent tab IDs · {names}{}",
                            if ids.len() > 20 { " …" } else { "" }
                        )
                    }
                    None => "Couldn’t list agent tabs. Check access and the Activity log.".into(),
                };
                me.command.result = Some((state, text));
            });
        })
        .detach();
    }

    fn check_installation(&self, cx: &App) -> String {
        let Ok((a, _)) = self.current(cx) else {
            return OFF.into();
        };
        let v = a.read(cx);
        match v.command_installation() {
            Ok(true) => "Connection matches this app".into(),
            Ok(false) if v.is_connected(Command) => {
                "Command or connection missing. Review Repair.".into()
            }
            Ok(false) => "No command installed".into(),
            Err(why) => why,
        }
    }

    pub(super) fn commands(
        &self,
        a: &Entity<agents::Agents>,
        owner: &str,
        t: &'static Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let v = a.read(cx);
        let s = State::read(v, owner);
        let pending = v.is_pending(Command);
        let program = v.local_program();
        let state = if pending {
            "Updating…"
        } else if v.is_stale(Command) {
            "Needs repair"
        } else if !s.installed {
            "Not installed"
        } else if v.is_live(Command) && s.enabled {
            "Connected"
        } else {
            "Installed"
        };
        let access = if s.enabled {
            "Browser access on"
        } else {
            "Browser access off"
        };
        let version = build_info::version();
        let status = format!("{state} · {access} · {}", s.target_label());
        let mut root = panel(t)
            .child(
                line()
                    .child(title("Browser CLI and MCP"))
                    .child(note(t, format!("{} {version}", env!("PRODUCT_TITLE")))),
            )
            .child(
                div()
                    .relative()
                    .children(woven_ui::probe::track("command-status", status.clone()))
                    .child(note(t, status)),
            );
        if let Some((action, expected)) = &self.command.review {
            return root
                .child(title(format!("{}?", action.label())))
                .child(note(t, action.detail(expected)))
                .child(
                    line()
                        .justify_end()
                        .child(
                            button("command-cancel", t, "Cancel", Weight::Plain).on_press(
                                cx.listener(|me, _, _, cx| {
                                    me.command.review = None;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            button("command-confirm", t, action.label(), Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| {
                                    me.command.message =
                                        me.command_change(cx).err().map(str::to_owned);
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .into_any_element();
        }
        if let Some(why) = v.failure(Command) {
            root = root.child(note(t, why));
        }
        if let Some(message) = &self.command.message {
            root = root.child(note(t, message.clone()));
        }
        let detail = cli::detail(
            v.command_state(),
            v.command_flatpak_line().as_deref(),
            v.command_windows_folder().as_deref(),
        );
        let (active, temporary) = v.browser_command_sessions(self.services.app.front_space(cx));
        if !pending {
            root = root.child(self.control(&s, t, cx));
        }
        if active + temporary > 0 {
            let label = format!("{active} active · {temporary} temporary in this profile");
            root = root.child(
                line()
                    .child(
                        div()
                            .relative()
                            .children(woven_ui::probe::track("command-sessions", label.clone()))
                            .child(note(t, label)),
                    )
                    .when(active > 0 && !pending, |row| {
                        row.child(self.command_button(
                            "command-stop",
                            Action::Stop,
                            "Stop browser sessions…",
                            &s,
                            t,
                            cx,
                        ))
                    }),
            );
            if active == 0 && temporary > 0 {
                root=root.child(note(t,"Temporary records keep stopped pages protected until cleanup after 15 idle minutes."));
            }
        }
        if !self.command.details {
            return root.into_any_element();
        }
        if let Some(text) = &self.command.checked {
            root = root.child(
                div()
                    .relative()
                    .children(woven_ui::probe::track("command-health", text.clone()))
                    .child(note(t, text.clone())),
            );
        }
        let before = s.clone();
        let save =
            woven_ui::skin::switch("command-save-tasks", s.save, t.ink, move |on, progress| {
                woven_ui::settings::toggle(t, on, progress)
            })
            .on_change(cx.listener(move |me, on: &bool, _, cx| {
                cx.stop_propagation();
                me.command.review = Some((Action::SaveTasks(*on), before.clone()));
                me.command.message = None;
                cx.notify();
            }));
        root = root.child(line().child(title("Save tasks"))
            .child(div().relative().children(woven_ui::probe::track("command-save-tasks", if s.save { "On" } else { "Off" })).child(save)))
            .child(note(t, if s.save {
                concat!(env!("PRODUCT_TITLE"), " saves new browser CLI and MCP sessions in task history. Active requests can finish before a session ends.")
            } else {
                "Temporary browser sessions stay out of Tasks unless they need your attention. Sessions and their agent tabs expire after 15 idle minutes. Active requests can finish. Activity is still logged."
            }));
        root = root.child(note(t, "Automatic CLI screenshots are cleaned up after seven days without use. Copies saved with -o or in Downloads stay where you saved them."));
        root = root.child(
            line()
                .flex_wrap()
                .child(title("Default profile"))
                .children(s.profiles.iter().enumerate().map(|(i, (folder, name))| {
                    if s.target.as_ref() == Some(folder) {
                        return note(t, format!("✓ {name}")).into_any_element();
                    }
                    self.command_button(
                        format!("command-profile-{i}"),
                        Action::Target(Some(folder.clone())),
                        name.clone(),
                        &s,
                        t,
                        cx,
                    )
                }))
                .children(s.target.as_ref().map(|_| {
                    self.command_button(
                        "command-auto",
                        Action::Target(None),
                        "Automatic…",
                        &s,
                        t,
                        cx,
                    )
                })),
        );
        root=root.child(note(t,detail.line)).children(detail.export.map(|line|note(t,line)))
            .child(note(t,format!("Run {} help to list the available tools. The browser and the bundled command update together.",cli::LINK)))
            .child(line().flex_wrap()
                .child(button("command-check",t,"Check installation",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{
                    me.command.checked=Some(me.check_installation(cx));cx.notify();
                })))
                .child(button("command-about",t,"Updates…",Weight::Plain).on_press(|_,_,cx|super::super::show_room(SettingsRoom::About,cx)))
                .child(button("command-log",t,"Activity log",Weight::Plain).on_press(|_,_,cx|super::super::show_room(SettingsRoom::ActivityLog,cx))));
        if s.installed && s.enabled && !pending && s.target.as_deref() == Some(owner) {
            root=root.child(note(t,format!("Test the same list_tabs request as {} tabs and MCP for this profile. Only tab IDs are shown.",cli::LINK)))
                .child(line().child(button("command-test-tabs",t,if self.command.testing.is_some(){"Listing…"}else{"List agent tabs"},Weight::Plain)
                    .disabled(self.command.testing.is_some()).on_press(cx.listener(|me,_,_,cx|me.test_tabs(cx)))));
            if let Some((before, result)) = &self.command.result
                && before == &s
            {
                root = root.child(
                    div()
                        .relative()
                        .children(woven_ui::probe::track("command-tab-ids", result.clone()))
                        .child(note(t, result.clone())),
                );
            }
        }
        if let Some(text) = program.as_deref().and_then(config) {
            root = root
                .child(title("Browser MCP configuration"))
                .child(note(t, text));
            if s.installed {
                root = root.child(line().child(
                    button("command-copy", t, "Copy MCP configuration", Weight::Quiet).on_press(
                        cx.listener(|me, _, _, cx| {
                            let data = me.current(cx).ok().and_then(|(a, _)| {
                                let v = a.read(cx);
                                if !v.command_installation().ok()? {
                                    return None;
                                }
                                config(&v.local_program()?)
                            });
                            me.command.message = Some(
                                match data {
                                    None => "Check the installation before copying.",
                                    Some(_) if agents::personal::private_test() => {
                                        "Configuration checked. Clipboard unchanged in test mode."
                                    }
                                    Some(text) => {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        "Copied MCP configuration"
                                    }
                                }
                                .into(),
                            );
                            cx.notify();
                        }),
                    ),
                ));
            }
        } else {
            root = root.child(note(t, MISSING));
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_opens_the_installed_command_without_embedding_a_secret() {
        let path = Path::new("/My App/ilo-command");
        let text = config(path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            parsed,
            serde_json::json!({"mcpServers":{(concat!(env!("COMMAND_NAME"), "-browser")):{"command":path,"args":["--mcp"]}}})
        );
        assert!(config(Path::new("/unusable\ncommand")).is_none());
    }
}
