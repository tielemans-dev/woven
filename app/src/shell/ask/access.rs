use super::*;
use crate::{
    agents::files::Row,
    woven2_settings::panels::{line, note, title},
};
use woven_ui::{
    button::{Weight, button},
    field::tier_label,
    tokens::Theme,
};

const STALE: &str = "The task or folder changed. Review access again.";

impl Composer {
    pub(super) fn access_menu(
        &self,
        t: &'static Theme,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = div().flex().flex_none().flex_col().gap(px(7.)).p(px(5.));
        let Some(space) = self.space(cx) else {
            return body.child(note(t, STALE)).into_any_element();
        };
        let Some(agents) = agents::global(cx) else {
            return body.child(note(t, STALE)).into_any_element();
        };
        let a = agents.read(cx);
        let task = self.agent.clone();
        let profile = self
            .owner
            .upgrade()
            .and_then(|owner| {
                owner
                    .read(cx)
                    .profiles
                    .iter()
                    .find(|(id, _)| *id == self.scope.profile)
                    .map(|p| p.1.clone())
            })
            .unwrap_or_else(|| "Current profile".into());
        let device = if cfg!(target_os = "macos") {
            "This Mac"
        } else {
            "This device"
        };
        let body = body.child(
            line()
                .child(title("Task access"))
                .child(note(t, format!("{device} · {profile}"))),
        );
        let Some(level) = task.as_ref().map_or(Some(self.tier), |id| {
            a.task(id)
                .filter(|_| a.task_access(id, space))
                .map(|t| t.tier)
        }) else {
            return body
                .child(note(t, "This task can’t change its permissions here."))
                .into_any_element();
        };
        let body = if let Some(cli) = task
            .as_ref()
            .and_then(|id| a.task(id))
            .and_then(|task| task.cli())
        {
            body.child(note(t, a.runner_access(cli).detail()))
        } else {
            body
        };
        let version = task
            .as_ref()
            .map(|id| a.folder_version(id))
            .unwrap_or_default();
        let show_folder = task.as_ref().and_then(|id| a.folder_session(id, space));
        let cancel = || {
            button("access-cancel", t, "Cancel", Weight::Plain)
                .on_press(cx.listener(|me, _, _, cx| me.toggle(Menu::Access, cx)))
        };
        match menu {
            Menu::Raise(from, to) if from == level && to > from => body
                .child(title(format!("Allow {} for this task?", tier_label(to))))
                .child(note(t, to.promise()))
                .child(note(t, "Other tasks keep their own access levels."))
                .child(line().justify_end().child(cancel()).child(
                    button("access-allow", t, "Allow", Weight::Quiet).on_press(cx.listener(
                        move |me, _, _, cx| {
                            if me.agent == task {
                                me.apply_access(from, to, cx);
                            }
                        },
                    )),
                ))
                .into_any_element(),
            Menu::Folders => {
                let mut body=body.child(note(t,"Choose one folder. Each file opens for your review first. Only existing .md and .txt files up to 64 KB are supported."));
                let folders = a.listed_folders();
                if folders.is_empty() {
                    body = body.child(note(t, "Add a folder in Settings → Permissions."));
                }
                let project = self.selected_project(cx);
                let links = project
                    .as_ref()
                    .and_then(|p| a.project_files(space, p).ok())
                    .unwrap_or_default();
                let grants = a.approved_folders();
                for (i, (f, grant)) in folders.iter().zip(grants).enumerate() {
                    let linked=links.iter().any(|file|matches!(file,agents::library::projects::ProjectFile::Folder{root,identity,..} if root==f.root() && *identity==grant.file_id()));
                    let label = if f.row == Row::Change && level != Tier::Look {
                        "Read and edit"
                    } else {
                        "Read only"
                    };
                    let path = f.root().display().to_string();
                    let name = if linked {
                        format!("Linked to project · {path}")
                    } else {
                        path
                    };
                    body = body.child(line().child(note(t, name).flex_1()).child(
                        button(("access-root", i), t, label, Weight::Quiet).on_press(cx.listener(
                            move |me, _, _, cx| me.toggle(Menu::Grant(i, version, level), cx),
                        )),
                    ));
                }
                body.child(line().justify_end().child(cancel()))
                    .into_any_element()
            }
            Menu::Grant(i, v, at) if v == version && at == level => {
                let Some(folder) = a.listed_folders().get(i).cloned() else {
                    return body.child(note(t, STALE)).into_any_element();
                };
                let allowed = if folder.row == Row::Change && level != Tier::Look {
                    "read and edit"
                } else {
                    "read"
                };
                body.child(note(t,format!("Let this task ask to {allowed} text files in this folder and its subfolders?")))
                    .child(note(t,folder.root().display().to_string()))
                    .child(note(t,"Review each file before sharing or saving. This replaces any previous folder and ends on Stop, model change, archive or restart."))
                    .when(task.as_ref().and_then(|id|a.task(id)).is_some_and(|t|t.cli().is_some()),|row|row.child(note(t,"Your CLI may keep approved content in its history.")))
                    .child(line().justify_end().child(cancel()).child(button("access-use",t,"Use folder",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|{
                        let result=if let (Some(agent),Some(a))=(&task,agents::global(cx)) && me.agent==task && me.space(cx)==Some(space) &&
                            a.read(cx).task(agent).is_some_and(|t|t.tier==at) {
                                a.update(cx,|a,cx|a.choose_task_folder(agent,space,i,v,cx))
                        }else{Err(STALE)};
                        me.menu=None;
                        me.notice=Some(result.err().unwrap_or("Folder connected. Use a relative filename in your message.").into());
                        me.focus=true;
                        cx.notify();
                    })))).into_any_element()
            }
            Menu::Access => {
                let mut body = body;
                if cfg!(unix) && task.is_some() {
                    let label = if show_folder.is_some() {
                        "Change folder…"
                    } else {
                        "Choose folder…"
                    };
                    let mut controls =
                        line()
                            .child(button("task-folders", t, label, Weight::Quiet).on_press(
                                cx.listener(|me, _, _, cx| me.toggle(Menu::Folders, cx)),
                            ));
                    if let Some(session) = show_folder {
                        let shown = session.clone();
                        let selected = task.clone();
                        body = body.child(note(
                            t,
                            format!(
                                "{} · {}",
                                if !session.writable || level == Tier::Look {
                                    "Read only"
                                } else {
                                    "Reviewed edits"
                                },
                                session.path().display()
                            ),
                        ));
                        controls = controls.child(
                            button("task-folder-remove", t, "Revoke", Weight::Plain).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    if let Some(a) = agents::global(cx)
                                        && let Some(id) = &selected
                                        && me.agent == selected
                                        && me.space(cx) == Some(space)
                                        && a.read(cx).folder_version(id).1 == version.1
                                        && a.read(cx).folder_session(id, space) == Some(&shown)
                                    {
                                        a.update(cx, |a, cx| a.close_folder_session(id, cx));
                                        me.notice = Some(
                                            "Folder access ended. Files stayed in place.".into(),
                                        );
                                    } else {
                                        me.notice = Some(STALE.into());
                                    }
                                    me.menu = None;
                                    me.focus = true;
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    body = body.child(controls);
                }
                for (i, tier) in [Tier::Look, Tier::Work, Tier::Full].into_iter().enumerate() {
                    let selected = task.clone();
                    body = body.child(
                        button(
                            ("ask-access", i),
                            t,
                            tier_label(tier),
                            if tier == level {
                                Weight::Quiet
                            } else {
                                Weight::Plain
                            },
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            if me.agent != selected {
                                return;
                            }
                            if tier > level {
                                me.toggle(Menu::Raise(level, tier), cx);
                            } else {
                                me.apply_access(level, tier, cx);
                            }
                        })),
                    );
                }
                body.child(note(t, level.promise())).into_any_element()
            }
            _ => body
                .child(note(t, STALE))
                .child(cancel())
                .into_any_element(),
        }
    }

    fn apply_access(&mut self, from: Tier, to: Tier, cx: &mut Context<Self>) {
        let changed = if let Some(id) = &self.agent {
            if let (Some(a), Some(space)) = (agents::global(cx), self.space(cx))
                && a.read(cx).task_access(id, space)
                && a.read(cx).task(id).is_some_and(|t| t.tier == from)
            {
                a.update(cx, |agents, cx| agents.set_tier(id, to, cx));
                a.read(cx).task(id).is_some_and(|t| t.tier == to)
            } else {
                false
            }
        } else {
            self.tier == from
        };
        if changed {
            self.tier = to;
        }
        self.menu = None;
        self.notice = (!changed).then(|| STALE.into());
        self.focus = true;
        cx.notify();
    }
}
