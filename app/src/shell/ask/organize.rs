use super::*;
use crate::woven2_settings::panels::{field, fill, line, note, title};
use gpui::{Window, rgba};
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

impl Composer {
    pub(super) fn space(&self, cx: &App) -> Option<u64> {
        let shell = self.owner.upgrade()?;
        let owner = shell.read(cx);
        (owner.ask_profile() == Some(self.scope.profile)).then_some(owner.space)
    }
    pub(super) fn title(&self, cx: &App) -> Option<SharedString> {
        let a = agents::global(cx)?.read(cx);
        let id = self.agent.as_ref()?;
        if !a.task_in_profile(id, self.space(cx)?) {
            return None;
        }
        let task = a.task(id)?;
        let name = task.shown_title();
        Some(if name.is_empty() {
            if task.asked.is_empty() {
                task.name.clone()
            } else {
                task.asked.clone()
            }
        } else {
            name
        })
    }
    pub(super) fn organize(&mut self, edit: Organization, cx: &mut Context<Self>) {
        let (Some(a), Some(id), Some(space)) =
            (agents::global(cx), self.agent.as_ref(), self.space(cx))
        else {
            return;
        };
        let unread = matches!(edit, Organization::Unread(true));
        match a.update(cx, |a, cx| a.organize(space, id, edit, cx)) {
            Err(e) => self.notice = Some(e.into()),
            Ok(()) => {
                self.notice = None;
                self.menu = None;
                self.focus = true;
                if unread {
                    self.close(cx);
                }
            }
        }
        cx.notify();
    }
    pub(super) fn open_manager(&mut self, page: Menu, window: &mut Window, cx: &mut Context<Self>) {
        self.mention = None;
        self.notice = None;
        self.menu = if self.menu == Some(page) {
            None
        } else {
            Some(page)
        };
        if matches!(self.menu, Some(Menu::Rename | Menu::History)) {
            let shown = if page == Menu::Rename {
                self.title(cx).unwrap_or_default()
            } else {
                SharedString::default()
            };
            fill(&self.organize, &shown, window, cx);
            self.focus = false;
            window.focus(&self.organize.focus_handle(cx), cx);
        } else {
            self.focus = true;
        }
        cx.notify();
    }
    fn switch_task(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(space) = self.space(cx) else { return };
        let Some(a) = agents::global(cx) else { return };
        if !a.read(cx).task_in_profile(&id, space) {
            return;
        }
        if a.read(cx).task(&id).is_some_and(|task| task.dismissed) {
            a.update(cx, |a, cx| _ = a.restore_task(Some(&id), cx));
        }
        let owner = self.owner.clone();
        self.menu = None;
        if self.small() {
            cx.defer(move |cx| mini::select(Some(id), cx));
            return;
        }
        cx.defer(move |cx| {
            _ = owner.update(cx, |shell, cx| {
                if !shell.resume_thread(&id, cx) {
                    shell.browser.task_details(id, cx);
                }
            })
        });
    }
    fn history(
        &self,
        t: &'static Theme,
        agents: &Agents,
        space: u64,
        cx: &Context<Self>,
    ) -> AnyElement {
        let archived = self.archived;
        let query = self.organize.read(cx).text().trim().to_lowercase();
        let mut tasks = agents
            .tasks()
            .rev()
            .filter(|task| {
                task.dismissed == archived
                    && !task.deleted
                    && task.session.is_none()
                    && agents.task_in_profile(&task.agent, space)
            })
            .filter_map(|task| {
                let title = task.shown_title();
                let title = if title.is_empty() {
                    if task.asked.is_empty() {
                        task.name.clone()
                    } else {
                        task.asked.clone()
                    }
                } else {
                    title
                };
                let name = task
                    .labels
                    .project
                    .as_ref()
                    .and_then(|id| agents.library(space).ok()?.iter().find(|e| e.id == *id))
                    .map(|e| e.current.name.clone());
                let haystack = format!(
                    "{} {} {} {}",
                    title,
                    task.asked,
                    task.name,
                    name.as_deref().unwrap_or("")
                )
                .to_lowercase();
                if !query.split_whitespace().all(|word| haystack.contains(word)) {
                    return None;
                }
                Some((task, title, name))
            })
            .collect::<Vec<_>>();
        tasks.sort_by_key(|(task, _, _)| !task.labels.pinned);
        let count = tasks.len();
        let mut list = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(5.))
            .child(
                line()
                    .child(title(if archived { "Archived tasks" } else { "Tasks" }))
                    .child(
                        button(
                            "ask-archive-list",
                            t,
                            if archived { "Active" } else { "Archived" },
                            Weight::Quiet,
                        )
                        .on_press(cx.listener(|me, _, _, cx| {
                            me.archived = !me.archived;
                            cx.notify();
                        })),
                    ),
            )
            .child(field(
                t,
                "ask-history-search",
                "Find tasks by name, prompt or project",
                &self.organize,
            ))
            .when(count == 0, |el| el.child(note(t, "No matching tasks.")));
        for (i, (task, text, project)) in tasks.into_iter().enumerate() {
            let id = task.agent.clone();
            let erase = (id.clone(), task.started);
            let name = project.unwrap_or_else(|| task.name.to_string());
            let caption = if task.labels.pinned {
                format!("Pinned · {name}")
            } else {
                name
            };
            list = list.child(
                line()
                    .py(px(2.))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(div().truncate().child(text))
                            .child(note(t, caption).truncate()),
                    )
                    .when(archived, |row| {
                        row.child(
                            button(("ask-erase", i), t, "Delete…", Weight::Plain).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    me.review.erase = Some(erase.clone());
                                    me.menu = Some(Menu::Delete);
                                    me.focus = true;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        button(
                            ("ask-resume", i),
                            t,
                            if archived { "Restore" } else { "Open" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| me.switch_task(id.clone(), cx))),
                    ),
            );
        }
        list.into_any_element()
    }
    pub(super) fn management(
        &self,
        t: &'static Theme,
        menu: Menu,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(space) = self.space(cx) else {
            return note(t, "Reopen this profile.").into_any_element();
        };
        let Some(a) = agents::global(cx) else {
            return note(t, "Tasks are unavailable.").into_any_element();
        };
        let agents = a.read(cx);
        if menu == Menu::History {
            return self.history(t, agents, space, cx);
        }
        if menu == Menu::Delete {
            let Some((id, started)) = &self.review.erase else {
                return note(t, "Choose a task in the archive.").into_any_element();
            };
            let Some(task) = agents.task(id).filter(|v| {
                v.dismissed && v.started == *started && agents.task_in_profile(id, space)
            }) else {
                return note(t, "This task changed.").into_any_element();
            };
            return div().flex().flex_none().flex_col().gap(px(8.))
                .child(title(format!("Delete “{}”?",task.shown_title())))
                .child(note(t,"This permanently removes the task, closes its agent tabs and requests deletion of its stored conversation, session and attachment copies."))
                .child(note(t,"This task disappears from search. Other tasks, original files, projects, memories, routine records and any data held by your provider stay in place."))
                .child(note(t,"Archiving withdraws pending transcript reviews. Exported files and copies already saved on other computers stay there. Reconnecting won’t restore the task."))
                .when(agents.task_has_snapshots(space,id),|el|el.child(note(t,"This task has shared links. They may stay public after deletion. Use + → Shared task links to revoke them.")))
                .child(line().justify_end()
                    .child(button("ask-erase-back",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|{me.review.erase=None;me.menu=Some(Menu::History);cx.notify();})))
                    .child(button("ask-erase-confirm",t,"Delete task",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                        let (Some(a),Some(space),Some((id,started)))=(agents::global(cx),me.space(cx),me.review.erase.take())else{return;};
                        match a.update(cx,|a,cx|a.erase_archive(space,&id,started,cx)){
                            Ok(())=>{
                                let owner=me.owner.clone();
                                let profile=me.scope.profile;
                                cx.defer(move|cx|_=owner.update(cx,|shell,cx|{
                                    shell.desktop.ask.threads.remove(&(profile,id.clone()));
                                    shell.desktop.ask.drafts.retain(|_,v|v.read(cx).agent.as_ref()!=Some(&id));
                                    if let Some(stack)=shell.desktop.ask.small.get_mut(&profile){stack.forget(&id,cx);}
                                    cx.notify();
                                }));
                                me.notice=Some("Removed from task history.".into());
                            }
                            Err(e)=>me.notice=Some(e.into()),
                        }
                        me.menu=Some(Menu::History);
                        cx.notify();
                    })))).into_any_element();
        }
        let Some(task) = self
            .agent
            .as_deref()
            .filter(|id| agents.task_in_profile(id, space))
            .and_then(|id| agents.task(id))
        else {
            return note(t, "This task is unavailable.").into_any_element();
        };
        let mut card = div().flex().flex_col().flex_none().gap(px(7.)).p(px(4.));
        match menu {
            Menu::Manage => {
                let pinned = task.labels.pinned;
                let unread = task.labels.unread;
                let project = task
                    .labels
                    .project
                    .as_ref()
                    .and_then(|id| agents.library(space).ok()?.iter().find(|e| e.id == *id))
                    .map(|e| e.current.name.as_str());
                card = card
                    .child(note(
                        t,
                        project.map_or_else(
                            || "Task options".to_string(),
                            |name| format!("Project · {name}"),
                        ),
                    ))
                    .child(
                        line()
                            .flex_wrap()
                            .child(
                                button(
                                    "ask-pin",
                                    t,
                                    if pinned { "Unpin" } else { "Pin" },
                                    Weight::Quiet,
                                )
                                .on_press(cx.listener(
                                    move |me, _, _, cx| me.organize(Organization::Pin(!pinned), cx),
                                )),
                            )
                            .child(button("ask-rename", t, "Rename", Weight::Plain).on_press(
                                cx.listener(|me, _, w, cx| me.open_manager(Menu::Rename, w, cx)),
                            ))
                            .child(
                                button(
                                    "ask-unread",
                                    t,
                                    if unread { "Mark read" } else { "Mark unread" },
                                    Weight::Plain,
                                )
                                .on_press(cx.listener(
                                    move |me, _, _, cx| {
                                        me.organize(Organization::Unread(!unread), cx)
                                    },
                                )),
                            )
                            .child(
                                button("ask-move", t, "Move to project", Weight::Plain).on_press(
                                    cx.listener(|me, _, w, cx| me.open_manager(Menu::Move, w, cx)),
                                ),
                            )
                            .child(
                                button("ask-activity-log", t, "Activity log…", Weight::Plain)
                                    .on_press(cx.listener(|me, _, _, cx| {
                                        let Some(agent) = me.agent.clone() else {
                                            return;
                                        };
                                        me.menu = None;
                                        cx.notify();
                                        let owner = me.owner.clone();
                                        cx.defer(move |cx| {
                                            _ = owner.update(cx, |shell, cx| {
                                                shell.browser.task_log(agent, cx)
                                            })
                                        });
                                    })),
                            )
                            .when(self.topic(cx).is_some(), |row| {
                                row.child(
                                    button("ask-side", t, "Side chat", Weight::Plain).on_press(
                                        cx.listener(|me, _, win, cx| me.open_side(win, cx)),
                                    ),
                                )
                            })
                            .child(
                                button("ask-export", t, "Export text…", Weight::Plain).on_press(
                                    cx.listener(|me, _, win, cx| me.preview_export(win, cx)),
                                ),
                            )
                            .child(
                                button("ask-archive", t, "Archive…", Weight::Plain).on_press(
                                    cx.listener(|me, _, w, cx| {
                                        me.open_manager(Menu::Archive, w, cx)
                                    }),
                                ),
                            ),
                    );
            }
            Menu::Rename => {
                card = card
                    .child(field(t, "ask-name", "Task name", &self.organize))
                    .child(line().child(note(t, "Up to 80 characters")).child(
                        button("ask-name-save", t, "Rename", Weight::Quiet).on_press(cx.listener(
                            |me, _, _, cx| {
                                me.organize(
                                    Organization::Rename(me.organize.read(cx).text().to_string()),
                                    cx,
                                )
                            },
                        )),
                    ));
            }
            Menu::Move => {
                card = card
                    .child(note(
                        t,
                        "Moving a task changes its location. No project instructions are sent.",
                    ))
                    .child(
                        button("ask-project-none", t, "No project", Weight::Plain).on_press(
                            cx.listener(|me, _, _, cx| me.organize(Organization::Move(None), cx)),
                        ),
                    );
                for (i, project) in agents
                    .material_options(space, Material::Project, "")
                    .into_iter()
                    .enumerate()
                {
                    let active = task.labels.project.as_ref() == Some(&project.id);
                    card = card.child(
                        button(
                            ("ask-project", i),
                            t,
                            project.name,
                            if active { Weight::Quiet } else { Weight::Plain },
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.organize(Organization::Move(Some(project.id.clone())), cx)
                        })),
                    );
                }
            }
            Menu::Archive => {
                card=card.child(note(t,"Archive this task and stop any current work? You can restore it from task history."))
                    .child(line().child(button("ask-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,w,cx|me.open_manager(Menu::Archive,w,cx))))
                        .child(button("ask-archive-confirm",t,"Archive",Weight::Quiet).on_press(cx.listener(|me,_,_,cx|{
                            me.task(TaskAction::Dismiss,cx);
                            me.close(cx);
                        }))));
            }
            _ => {}
        }
        card.bg(rgba(t.page)).into_any_element()
    }
}
