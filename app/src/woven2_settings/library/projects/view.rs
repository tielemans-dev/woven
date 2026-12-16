use super::*;

impl LibraryView {
    pub(in super::super) fn project_page(
        &self,
        t: &'static Theme,
        mut header: gpui::Div,
        entry: &Entry,
        entries: &[Entry],
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let here = entry.pick();
        let Some(details) = self.details.as_ref().filter(|d| d.project == here) else {
            return panel(t)
                .child(note(t, "This project changed."))
                .child(
                    button("project-reload", t, "Reload project", Weight::Quiet)
                        .on_press(cx.listener(|me, _, _, cx| me.open_project(cx))),
                )
                .into_any_element();
        };
        let space = self.space(cx);
        let archived = entry.current.archived;
        let query = details.filter.read(cx).text().trim().to_lowercase();
        let tasks = agents
            .tasks()
            .filter(|task| {
                !task.deleted
                    && !task.private()
                    && !task.temporary
                    && task.session.is_none()
                    && !task.labels.restricted
                    && task.labels.project.as_ref() == Some(&entry.id)
                    && agents.task_in_profile(&task.agent, space)
                    && (query.is_empty() || task.shown_title().to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        let mut work = panel(t)
            .child(field(
                t,
                "project-filter",
                "Search project",
                &details.filter,
            ))
            .child(title(format!("Tasks · {}", tasks.len())));
        for (i, task) in tasks.into_iter().enumerate() {
            let id = task.agent.clone();
            work = work.child(
                ruled(t).child(title(task.shown_title())).child(
                    button(
                        ("library-thread", i),
                        t,
                        if task.dismissed { "Archived" } else { "Open" },
                        Weight::Plain,
                    )
                    .disabled(task.dismissed)
                    .on_press(cx.listener(move |me, _, _, cx| {
                        me.open(
                            Launch {
                                task: Some(id.clone()),
                                ..Default::default()
                            },
                            cx,
                        )
                    })),
                ),
            );
        }
        let linked = entries
            .iter()
            .filter(|e| {
                e.kind == Kind::Routine
                    && e.current.project.as_ref() == Some(&entry.id)
                    && e.matches(&query)
            })
            .collect::<Vec<_>>();
        let adding = matches!(details.show, Show::Routines);
        work = work.child(
            line()
                .child(title(format!("Routines · {}", linked.len())))
                .when(!archived, |row| {
                    row.child(
                        button(
                            "project-add-routine",
                            t,
                            if adding { "Done" } else { "Attach routine…" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.show_project(if adding { Show::Work } else { Show::Routines }, cx)
                        })),
                    )
                }),
        );
        for (i, routine) in linked.into_iter().enumerate() {
            let prompt = routine.current.body.clone();
            let document = routine.routine_memory();
            let project = entry.pick();
            let p = project.clone();
            let r = routine.pick();
            work = work.child(
                line()
                    .child(title(routine.current.name.clone()))
                    .when(routine.current.archived, |row| {
                        row.child(note(t, "Archived"))
                    })
                    .when(!archived && !routine.current.archived, |row| {
                        row.child(
                            button(("library-run", i), t, "Review & run", Weight::Plain).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    me.open(
                                        Launch {
                                            prompt: prompt.clone(),
                                            items: vec![project.clone()],
                                            document: document.clone(),
                                            ..Default::default()
                                        },
                                        cx,
                                    )
                                }),
                            ),
                        )
                    })
                    .child(
                        button(("project-detach", i), t, "Detach…", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.confirm(Edit::Detach(p.clone(), r.clone()), cx)
                            }),
                        ),
                    ),
            );
        }
        if adding && !archived {
            let choices = entries
                .iter()
                .filter(|e| {
                    e.kind == Kind::Routine
                        && !e.current.archived
                        && e.current.project.is_none()
                        && e.matches(&query)
                })
                .collect::<Vec<_>>();
            work = work.child(note(
                t,
                if choices.is_empty() {
                    "No standalone routines match. Create one in Routines or clear the filter."
                } else {
                    "Standalone routines"
                },
            ));
            for (i, r) in choices.into_iter().enumerate() {
                let project = entry.pick();
                let pick = r.pick();
                work = work.child(ruled(t).child(title(pick.name.clone())).child(
                    button(("project-attach", i), t, "Attach…", Weight::Quiet).on_press(
                        cx.listener(move |me, _, _, cx| {
                            me.confirm(Edit::Attach(project.clone(), pick.clone()), cx)
                        }),
                    ),
                ));
            }
        }
        if !archived {
            header=header.child(note(t,"In a project task, choose + → From this project to share a file copy or a reviewed excerpt from another task."));
        }
        let refs = self.project_files_panel(t, details, agents, archived, space, cx);
        div()
            .flex()
            .flex_none()
            .flex_col()
            .min_w_0()
            .gap(px(14.))
            .child(header)
            .child(work)
            .child(refs)
            .into_any_element()
    }

    fn project_files_panel(
        &self,
        t: &'static Theme,
        details: &Details,
        agents: &Agents,
        archived: bool,
        space: u64,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let files = agents
            .project_files(space, &details.project)
            .unwrap_or_default();
        let device = if cfg!(target_os = "macos") {
            "This Mac"
        } else {
            "This device"
        };
        let profile = self.owner.as_deref().unwrap_or("Current profile");
        let showing = matches!(details.show, Show::Folders(_));
        let mut card=panel(t).child(line().flex_wrap().child(heading("References"))
            .when(!archived,|row|row
                .child(button("project-copy",t,if self.importing{"Opening…"}else{"Copy file…"},Weight::Plain).disabled(self.importing)
                    .on_press(cx.listener(|me,_,_,cx|me.copy_file(cx))))
                .child(button("project-folders",t,if showing{"Cancel"}else{"Link folder…"},Weight::Plain)
                    .on_press(cx.listener(move|me,_,_,cx|me.show_project(if showing{Show::Work}else{Show::Folders(None)},cx))))))
            .child(note(t,"File copies stay in this profile. Folder links point to originals on this device. Neither grants a task access to your files."));
        if let Show::Folders(replace) = &details.show
            && !archived
        {
            let folders = agents.listed_folders();
            let version = agents.folders_version();
            card = card.child(note(
                t,
                if folders.is_empty() {
                    "Approve a folder in Settings → Permissions, then return here to link it."
                } else if replace.is_some() {
                    "Choose an approved folder for this link."
                } else {
                    "Approved folders on this device"
                },
            ));
            for (index, folder) in folders.into_iter().enumerate() {
                let replace = replace.clone();
                card = card.child(
                    line()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(note(t, folder.root().display().to_string())),
                        )
                        .child(
                            button(("project-choose", index), t, "Choose", Weight::Quiet).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    if let Some(details) = &mut me.details {
                                        details.pending = Some(Change::Folder {
                                            index,
                                            version,
                                            replace: replace.clone(),
                                        });
                                    }
                                    cx.notify();
                                }),
                            ),
                        ),
                );
            }
        }
        for (i, file) in files.iter().enumerate() {
            let id = file.id().to_owned();
            let mut row = ruled(t).child(title(file.label().to_owned()));
            match file {
                ProjectFile::Copy { name: _, id, body } => {
                    let label = format!("Copy · {profile} · {} KB", body.len().div_ceil(1024));
                    let expanded = matches!(&details.show,Show::Copy(open) if open==id);
                    let selected = id.clone();
                    row = row.child(note(t, label)).child(
                        button(
                            ("project-show", i),
                            t,
                            if expanded { "Hide" } else { "Read" },
                            Weight::Plain,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.show_project(
                                if expanded {
                                    Show::Work
                                } else {
                                    Show::Copy(selected.clone())
                                },
                                cx,
                            )
                        })),
                    );
                }
                ProjectFile::Folder { root, identity, .. } => {
                    let approved = agents
                        .approved_folders()
                        .any(|f| f.root() == root && f.file_id() == *identity);
                    let status = match (approved, details.available.get(&id)) {
                        (false, _) => "Not approved",
                        (true, Some(false)) => "Missing or moved",
                        (true, Some(true)) => "Available",
                        (true, None) => "Check required",
                    };
                    let selected = id.clone();
                    row = row
                        .child(note(t, format!("Linked · {device} · {status}")))
                        .child(
                            button(("project-check", i), t, "Check", Weight::Plain)
                                .on_press(cx.listener(|me, _, _, cx| me.check_folders(cx))),
                        )
                        .when(!archived, |row| {
                            row.child(
                                button(("project-locate", i), t, "Locate…", Weight::Plain)
                                    .on_press(cx.listener(move |me, _, _, cx| {
                                        me.show_project(Show::Folders(Some(selected.clone())), cx)
                                    })),
                            )
                        });
                }
            }
            if !archived {
                row = row.child(
                    button(("project-remove", i), t, "Remove…", Weight::Plain).on_press(
                        cx.listener(move |me, _, _, cx| {
                            if let Some(details) = &mut me.details {
                                details.pending = Some(Change::Remove(id.clone()));
                            }
                            cx.notify();
                        }),
                    ),
                );
            }
            card = card.child(row);
            match file {
                ProjectFile::Folder { root, .. } => {
                    card = card.child(note(t, root.display().to_string()))
                }
                ProjectFile::Copy { id, body, .. } if matches!(&details.show,Show::Copy(open) if open==id) => {
                    card = card.child(preview(t, body.clone()))
                }
                _ => {}
            }
        }
        card
    }
}
