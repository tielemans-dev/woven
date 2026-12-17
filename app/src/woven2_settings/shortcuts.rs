use super::{Services, panels::*};
use crate::shell::{self, Command, Holder, Refused, UserKeys};
use gpui::{Context, Entity, FocusHandle, Render, Subscription, Window, div, prelude::*, px, rgba};
use woven_text_input::TextInput;
use woven_ui::{button::Weight, settings::action as button, tokens::Theme};

const PAGE: usize = 12;
struct Proposal {
    before: UserKeys,
    after: UserKeys,
    message: String,
}

pub(super) struct Editor {
    services: Services,
    filter: Entity<TextInput>,
    query: String,
    focus: FocusHandle,
    capture: Option<Subscription>,
    current: Option<Command>,
    change: Option<Proposal>,
    message: Option<String>,
    page: usize,
    modified: bool,
}

fn name(cmd: Command) -> String {
    match cmd {
        Command::SelectTab(i) => format!("Select Tab {}", i + 1),
        Command::SelectSpace(i) => format!("Switch to Space {}", i + 1),
        Command::FocusPane(i) => format!("Focus Pane {}", i + 1),
        Command::EditUrl => "Edit Address".into(),
        Command::CloseTab => "Close Tab".into(),
        Command::SortIntoFolders => "Tidy Tabs".into(),
        Command::Clear => "Clear Other Tabs".into(),
        _ if !cmd.title().is_empty() => cmd.title().trim_end_matches('…').to_owned(),
        _ => cmd.key_name().replace('-', " "),
    }
}
fn refused(err: Refused) -> String {
    match err {
        Refused::Plain if cfg!(target_os = "macos") => {
            "Use Command, Control or a function key.".into()
        }
        Refused::Plain => "Use Ctrl, Alt or a function key.".into(),
        Refused::Taken(Holder::System(action)) => {
            format!("This shortcut is reserved for {action}.")
        }
        Refused::Taken(Holder::Command(command)) => format!(
            "This shortcut belongs to {}. Change that action first.",
            name(command)
        ),
    }
}
fn labels(keys: &UserKeys, cmd: Command) -> Vec<String> {
    keys.shown_keys(cmd)
        .into_iter()
        .filter_map(|group| group.first().map(|k| shell::keystroke_label(k)))
        .collect()
}
fn shown(keys: &UserKeys, cmd: Command) -> String {
    let labels = labels(keys, cmd);
    if labels.is_empty() {
        "Unassigned".to_owned()
    } else {
        labels.join("  ·  ")
    }
}
fn propose(
    current: &UserKeys,
    cmd: Command,
    index: usize,
    replace: Vec<String>,
    extensions: &[(String, String)],
) -> Result<Proposal, String> {
    if let Some((extension, _)) = extensions.iter().find(|(_, key)| replace.contains(key)) {
        return Err(format!(
            "This shortcut is assigned to {extension}. Change it in Extensions first."
        ));
    }
    let mut after = current.clone();
    let displaced = after.set_key(cmd, index, replace).map_err(refused)?;
    let mut message = format!("{} will use {}.", name(cmd), shown(&after, cmd));
    if after.shown_keys(cmd).is_empty() {
        message = format!("Remove the shortcut for {}?", name(cmd));
    }
    if !displaced.is_empty() {
        message.push_str(&format!(
            " This removes the binding from {}.",
            displaced
                .into_iter()
                .map(name)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(Proposal {
        before: current.clone(),
        after,
        message,
    })
}

impl Editor {
    pub fn new(services: Services, cx: &mut Context<Self>) -> Self {
        let filter = input(cx, "Find a command", "Search commands or shortcuts");
        cx.observe(&filter, |me, input, cx| {
            let query = input.read(cx).text().trim().to_lowercase();
            if me.query == query {
                return;
            }
            me.query = query;
            me.page = 0;
            me.cancel(cx);
        })
        .detach();
        cx.observe_global::<UserKeys>(|_, cx| cx.notify()).detach();
        Self {
            services,
            filter,
            query: String::new(),
            focus: cx.focus_handle(),
            capture: None,
            current: None,
            change: None,
            message: None,
            page: 0,
            modified: false,
        }
    }
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.capture = None;
        self.change = None;
        self.message = None;
        self.current = None;
        cx.notify();
    }
    fn preview(&mut self, proposal: Result<Proposal, String>, cx: &mut Context<Self>) {
        self.change = None;
        self.message = None;
        match proposal {
            Ok(change) if change.before == change.after => {
                self.message = Some("Already assigned.".into())
            }
            Ok(change) => self.change = Some(change),
            Err(error) => self.message = Some(error),
        }
        cx.notify();
    }
    fn commit(&mut self, cx: &mut Context<Self>) {
        let Some(change) = self.change.take() else {
            return;
        };
        let stale = change.before != *shell::user_keys(cx);
        if stale {
            self.message = Some("The shortcuts changed. Review them again.".into());
        } else if self.services.app.apply_shortcuts(&change.after, cx) {
            self.message = Some("Saved".into());
        } else {
            self.message = Some("Couldn’t save. Your shortcuts haven’t changed.".into());
        }
        cx.notify();
    }
    fn record(&mut self, cmd: Command, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.current = Some(cmd);
        self.change = None;
        self.message = None;
        window.focus(&self.focus, cx);
        let focus = self.focus.clone();
        let owner = cx.weak_entity();
        self.capture = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if !focus.is_focused(window) {
                return;
            }
            cx.stop_propagation();
            _ = owner.update(cx, |me, cx| {
                me.capture = None;
                if event.keystroke.key == "escape" {
                    return me.cancel(cx);
                }
                let result = shell::recorded(&event.keystroke)
                    .map_err(refused)
                    .and_then(|keys| {
                        propose(
                            shell::user_keys(cx),
                            cmd,
                            index,
                            keys,
                            &me.services.app.extension_shortcuts(cx),
                        )
                    });
                me.preview(result, cx);
            });
        }));
        cx.notify();
    }
    fn review(&self, t: &'static Theme, cx: &mut Context<Self>) -> gpui::Div {
        let prompt = if self.capture.is_some() {
            "Press your shortcut now. Escape cancels."
        } else if let Some(change) = &self.change {
            change.message.as_str()
        } else {
            self.message
                .as_deref()
                .unwrap_or("Select a shortcut to replace it, or add another.")
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(note(t, prompt.to_owned()))
            .when(self.change.is_some() || self.capture.is_some(), |el| {
                el.child(
                    line()
                        .child(
                            button("binding-cancel", t, "Cancel", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| me.cancel(cx))),
                        )
                        .when(self.change.is_some(), |row| {
                            row.child(
                                button("binding-apply", t, "Apply", Weight::Quiet)
                                    .on_press(cx.listener(|me, _, _, cx| me.commit(cx))),
                            )
                        }),
                )
            })
    }

    fn detail(&self, cmd: Command, t: &'static Theme, cx: &mut Context<Self>) -> gpui::Div {
        let keys = shell::user_keys(cx);
        let mut section = div().flex().flex_col().gap(px(7.)).pb(px(10.));
        let labels = labels(keys, cmd);
        let n = labels.len();
        for (index, label) in labels.into_iter().enumerate() {
            section = section.child(
                line()
                    .child(
                        button(("binding-replace", index), t, label, Weight::Quiet).on_press(
                            cx.listener(move |me, _, w, cx| me.record(cmd, index, w, cx)),
                        ),
                    )
                    .child(
                        button(("binding-remove", index), t, "Remove", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.preview(
                                    propose(shell::user_keys(cx), cmd, index, Vec::new(), &[]),
                                    cx,
                                );
                            }),
                        ),
                    ),
            );
        }
        let add =
            line()
                .flex_wrap()
                .child(
                    button("binding-add", t, "Add shortcut", Weight::Quiet)
                        .disabled(n >= 6)
                        .on_press(cx.listener(move |me, _, w, cx| me.record(cmd, n, w, cx))),
                )
                .when(UserKeys::can_prefer(cmd), |row| {
                    row.child(
                        button(
                            "binding-priority",
                            t,
                            if keys.prefers_ilo(cmd) {
                                concat!(env!("PRODUCT_TITLE"), " first")
                            } else {
                                "Page first"
                            },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            let before = shell::user_keys(cx).clone();
                            let mut after = before.clone();
                            let first = !before.prefers_ilo(cmd);
                            after.set_prefers_ilo(cmd, first);
                            me.preview(
                                Ok(Proposal {
                                    before,
                                    after,
                                    message: if first {
                                        "Give browser shortcuts priority over website shortcuts?"
                                    } else {
                                        "Let websites handle this shortcut first?"
                                    }
                                    .into(),
                                }),
                                cx,
                            );
                        })),
                    )
                })
                .when(keys.changed(cmd), |row| {
                    row.child(button("binding-reset", t, "Reset", Weight::Plain).on_press(
                        cx.listener(move |me, _, _, cx| {
                            let before = shell::user_keys(cx).clone();
                            let mut after = before.clone();
                            let proposal = after.reset(cmd).map_err(refused).map(|other| {
                                let message = if other.is_empty() {
                                    format!("Restore the default for {}?", name(cmd))
                                } else {
                                    format!(
                                        "Resetting {} removes a shortcut from {}.",
                                        name(cmd),
                                        other.into_iter().map(name).collect::<Vec<_>>().join(", ")
                                    )
                                };
                                Proposal {
                                    before,
                                    after,
                                    message,
                                }
                            });
                            me.preview(proposal, cx);
                        }),
                    ))
                });
        section.child(add).child(self.review(t, cx))
    }
}
impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(window, cx);
        let keys = &shell::user_keys(cx).clone();
        let query = self.query.as_str();
        let commands = shell::binding_commands();
        let list: Vec<_> = commands
            .into_iter()
            .filter(|&cmd| cmd != shell::Command::MoveSidebar)
            .filter(|&cmd| {
                if self.modified && !keys.changed(cmd) {
                    return false;
                }
                let key = cmd.key_name().replace('-', " ");
                query.is_empty()
                    || shell::shortcut_found(query, &name(cmd), Some(&shown(keys, cmd)))
                    || key.contains(query)
            })
            .collect();
        let pages = list.len().max(1).div_ceil(PAGE);
        self.page = self.page.min(pages - 1);
        let mut root=panel(theme).track_focus(&self.focus)
            .child(line().child(heading(format!("{} commands",list.len())))
                .child(button("binding-modified",theme,if self.modified{"Show all"}else{"Customized"},Weight::Plain)
                    .on_press(cx.listener(|me,_,_,cx|{me.modified=!me.modified;me.page=0;me.cancel(cx);})))
                .child(button("binding-all",theme,"Reset all…",Weight::Quiet)
                    .on_press(cx.listener(|me,_,_,cx|{
                        me.cancel(cx);
                        let before=shell::user_keys(cx).clone();
                        let mut after=before.clone();
                        after.reset_all();
                        me.preview(Ok(Proposal{before,after,message:"Restore all default shortcuts, number keys and website preferences?".into()}),cx);
                    }))))
            .child(search_field(theme,"binding-filter","Find a command",&self.filter));
        if self.current.is_none() && (self.change.is_some() || self.message.is_some()) {
            root = root.child(self.review(theme, cx));
        }
        for &cmd in list.iter().skip(self.page * PAGE).take(PAGE) {
            let mut row = line().child(title(name(cmd)));
            let label = shown(keys, cmd);
            if shell::rebindable(cmd) {
                let id = gpui::SharedString::from(format!("binding-{}", cmd.key_name()));
                row = row.child(
                    button(id, theme, label, Weight::Quiet).on_press(cx.listener(
                        move |me, _, _, cx| {
                            let open = me.current != Some(cmd);
                            me.cancel(cx);
                            if open {
                                me.current = Some(cmd);
                            }
                        },
                    )),
                );
            } else {
                row = row.child(note(theme, label));
            }
            let el = div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .pt(px(6.))
                .border_t(px(1.))
                .border_color(rgba(theme.hair))
                .child(row);
            root = root.child(if self.current == Some(cmd) {
                el.child(self.detail(cmd, theme, cx))
            } else {
                el
            });
        }
        if list.is_empty() {
            root = root.child(note(theme, "No commands match."));
        }
        if pages > 1 {
            root = root.child(
                line()
                    .child(title(format!("{} of {pages}", self.page + 1)))
                    .child(
                        button("binding-previous", theme, "Previous", Weight::Plain)
                            .disabled(self.page == 0)
                            .on_press(cx.listener(|me, _, _, cx| {
                                me.page = me.page.saturating_sub(1);
                                me.cancel(cx);
                            })),
                    )
                    .child(
                        button("binding-next", theme, "Next", Weight::Quiet)
                            .disabled(self.page + 1 >= pages)
                            .on_press(cx.listener(|me, _, _, cx| {
                                me.page += 1;
                                me.cancel(cx);
                            })),
                    ),
            );
        }
        let mut more = Vec::new();
        for (label, key) in self.services.app.extension_shortcuts(cx) {
            if label.to_lowercase().contains(query) {
                more.push(
                    ruled(theme)
                        .child(title(label))
                        .child(note(theme, shell::keystroke_label(&key))),
                );
            }
        }
        if !more.is_empty() {
            root = root
                .child(heading("Managed by extensions").pt(px(12.)))
                .children(more);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proposals_are_reversible_and_never_steal_a_reserved_binding() {
        let keys = UserKeys::default();
        for key in ["cmd-q", "cmd-t", "cmd-z"] {
            assert!(propose(&keys, Command::AskPage, 0, vec![key.into()], &[]).is_err());
        }
        assert!(
            propose(
                &keys,
                Command::AskPage,
                0,
                vec!["cmd-i".into()],
                &[("Helper".into(), "cmd-i".into())]
            )
            .is_err()
        );
        let next = propose(&keys, Command::AskPage, 0, vec!["cmd-r".into()], &[])
            .ok()
            .unwrap();
        assert_eq!(next.before, keys);
        assert!(next.message.contains(Command::Reload.title()));
        assert_eq!(next.after.label(Command::Reload), None);
        assert_eq!(labels(&keys, Command::AskPage).len(), 1);
        assert_eq!(
            next.after.command_for("cmd-r", true),
            Some(Command::AskPage)
        );
        assert_eq!(UserKeys::parse(&next.after.to_text()), next.after);
    }
    #[test]
    fn listed_actions_roundtrip_saved_bindings() {
        for command in shell::binding_commands()
            .into_iter()
            .filter(|&cmd| shell::rebindable(cmd))
        {
            let mut keys = UserKeys::default();
            keys.set(command, vec!["ctrl-alt-cmd-0".into()]).unwrap();
            assert_eq!(
                UserKeys::parse(&keys.to_text()),
                keys,
                "{}",
                command.key_name()
            );
        }
    }
}
