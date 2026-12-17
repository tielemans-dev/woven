mod view;
use super::*;
use agents::library::projects::{Change, ProjectFile, check_copy, routines};
use std::collections::BTreeMap;

pub(super) struct Details {
    project: Pick,
    filter: Entity<TextInput>,
    show: Show,
    pending: Option<Change>,
    available: BTreeMap<String, bool>,
    checking: u64,
}

#[derive(Default)]
enum Show {
    #[default]
    Work,
    Routines,
    Folders(Option<String>),
    Copy(String),
}

fn preview(t: &Theme, text: String) -> impl IntoElement {
    div()
        .id("project-preview")
        .flex_none()
        .max_h(px(280.))
        .overflow_y_scroll()
        .p(px(12.))
        .rounded(px(radius::CONTROL))
        .bg(rgba(t.page))
        .child(text)
}

fn copy(path: &std::path::Path) -> Result<Change, &'static str> {
    let name = ask::file_name(path)?;
    let (_, body) = ask::import_text(path)?;
    check_copy(&name, &body)?;
    Ok(Change::Copy { name, body })
}

impl LibraryView {
    pub(super) fn open_project(&mut self, cx: &mut Context<Self>) {
        let Page::Inspect(id) = &self.page else {
            return;
        };
        let Some(entity) = agents::global(cx) else {
            return;
        };
        let agents = entity.read(cx);
        let space = self.space(cx);
        if agents.library_profile(space).ok() != self.owner {
            return;
        }
        let Some(entry) = agents
            .library(space)
            .unwrap_or_default()
            .iter()
            .find(|e| e.kind == Kind::Project && &e.id == id)
        else {
            return;
        };
        let project = entry.pick();
        let filter = input(cx, "Search project", "Filter tasks and routines");
        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        self.details = Some(Details {
            project,
            filter,
            show: Show::Work,
            pending: None,
            available: Default::default(),
            checking: 0,
        });
        self.check_folders(cx);
    }

    fn check_folders(&mut self, cx: &mut Context<Self>) {
        let space = self.space(cx);
        let Some(entity) = agents::global(cx) else {
            return;
        };
        let agents = entity.read(cx);
        let Some(details) = self.details.as_mut() else {
            return;
        };
        if agents.library_profile(space).ok() != self.owner {
            return;
        }
        let Ok(files) = agents.project_files(space, &details.project) else {
            return;
        };
        let checks = files
            .iter()
            .filter_map(|file| {
                let ProjectFile::Folder { id, root, identity } = file else {
                    return None;
                };
                let grant = agents
                    .approved_folders()
                    .find(|g| g.root() == root && g.file_id() == *identity)?;
                Some((id.clone(), grant.clone()))
            })
            .collect::<Vec<_>>();
        details.available.clear();
        details.checking += 1;
        let checking = details.checking;
        cx.notify();
        if checks.is_empty() {
            return;
        }
        let filter = details.filter.entity_id();
        cx.spawn(async move |view, cx| {
            let available = cx
                .background_executor()
                .spawn(async move {
                    checks
                        .into_iter()
                        .map(|(id, grant)| (id, grant.still_picked()))
                        .collect()
                })
                .await;
            _ = view.update(cx, |v, cx| {
                if let Some(details) = &mut v.details
                    && details.filter.entity_id() == filter
                    && details.checking == checking
                {
                    details.available = available;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn copy_file(&mut self, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let Some(details) = &self.details else {
            return;
        };
        let view = details.filter.entity_id();
        let fixture = if agents::personal::private_test() {
            let Some(path) =
                std::env::var_os("BROWSER_PROJECT_COPY").filter(|_| !cfg!(feature = "prod"))
            else {
                self.error = Some("The system file dialog is disabled in this test session.");
                cx.notify();
                return;
            };
            Some(std::path::PathBuf::from(path))
        } else {
            None
        };
        let picker = fixture.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        self.error = None;
        self.importing = true;
        cx.spawn(async move |owner, cx| {
            let path = if let Some(picker) = picker {
                picker
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|mut p| p.pop())
            } else {
                fixture
            };
            let result = if let Some(path) = path {
                Some(
                    cx.background_executor()
                        .spawn(async move { copy(&path) })
                        .await,
                )
            } else {
                None
            };
            _ = owner.update(cx, |me, cx| {
                me.importing = false;
                let space = me.space(cx);
                if let Some(details) = me.details.as_mut()
                    && details.filter.entity_id() == view
                    && me.question.is_none()
                    && details.pending.is_none()
                    && agents::global(cx)
                        .is_some_and(|a| a.read(cx).library_profile(space).ok() == me.owner)
                {
                    match result {
                        Some(Ok(change)) => details.pending = Some(change),
                        Some(Err(message)) => me.error = Some(message),
                        None => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_file(&mut self, cx: &mut Context<Self>) {
        let space = self.space(cx);
        let (Some(details), Some(entity), Some(owner)) = (
            self.details.as_mut(),
            agents::global(cx),
            self.owner.as_deref(),
        ) else {
            return;
        };
        let Some(change) = details.pending.take() else {
            return;
        };
        match entity.update(cx, |a, cx| {
            a.edit_project_files(space, owner, &details.project, change, cx)
        }) {
            Ok(()) => {
                details.show = Show::Work;
                self.error = None;
                self.check_folders(cx);
            }
            Err(message) => self.error = Some(message),
        }
        cx.notify();
    }

    fn show_project(&mut self, show: Show, cx: &mut Context<Self>) {
        if let Some(details) = self.details.as_mut() {
            details.show = show;
        }
        self.error = None;
        cx.notify();
    }

    pub(super) fn project_review(
        &self,
        t: &'static Theme,
        entries: &[Entry],
        agents: &Agents,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if self.kind != Kind::Project {
            return None;
        }
        if let Some(details) = &self.details
            && let Some(change) = &details.pending
        {
            let mut card = panel(t);
            let confirm = match change {
                Change::Copy { name, body } => {
                    card=card.child(title(format!("Copy {name} into {}?",details.project.name)))
                        .child(note(t,"This profile keeps the text below. Later edits to the original stay separate. You choose when to share a copy with a model."))
                        .child(preview(t,body.clone()));
                    "Save copy"
                }
                Change::Folder {
                    index,
                    version,
                    replace,
                } => {
                    let folder = agents
                        .approved_folders()
                        .nth(*index)
                        .filter(|_| *version == agents.folders_version());
                    let label = folder.map_or_else(
                        || "This folder changed. Cancel and choose it again.".to_string(),
                        |g| g.root().display().to_string(),
                    );
                    card=card.child(title(if replace.is_some(){"Replace the folder link?"}else{"Link this approved folder?"}))
                        .child(note(t,label))
                        .child(note(t,"Files stay on this device. A link gives no task access. You still choose a folder in Task access and review individual files."));
                    if replace.is_some() {
                        "Replace link"
                    } else {
                        "Link folder"
                    }
                }
                Change::Remove(id) => {
                    let file = agents
                        .project_files(self.space(cx), &details.project)
                        .ok()
                        .and_then(|fs| fs.iter().find(|f| f.id() == id));
                    let name = file.map_or("this reference", ProjectFile::label);
                    card=card.child(title(format!("Remove {name}?")))
                        .child(note(t,"The original stays on disk. Existing conversations keep any text you shared. Folder permissions are managed separately in Settings."));
                    "Remove"
                }
            };
            return Some(
                card.child(
                    line()
                        .child(
                            button("project-file-cancel", t, "Cancel", Weight::Plain).on_press(
                                cx.listener(|me, _, _, cx| {
                                    if let Some(state) = me.details.as_mut() {
                                        state.pending = None;
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            button("project-file-yes", t, confirm, Weight::Quiet)
                                .on_press(cx.listener(|me, _, _, cx| me.finish_file(cx))),
                        ),
                )
                .into_any_element(),
            );
        }
        let edit = self.question.as_ref()?;
        let (project, heading, explain, confirm) = match edit {
            Edit::Save {
                original: Some(p), ..
            } => (
                p,
                "Review changes to AGENTS.md",
                "These instructions apply when selected for a task. They cannot change permissions.",
                "Save changes",
            ),
            Edit::Archive(p, true) => (
                p,
                "Archive this project?",
                "Task history and copies stay readable. Event triggers are revoked and their active runs stop. Restoring this project won’t restart schedules.",
                "Archive",
            ),
            Edit::Remove(p) => (
                p,
                "Delete this project?",
                "This removes instructions, edit history, copies and links. Original files and task conversations stay intact.",
                "Delete permanently",
            ),
            Edit::Restore(p, _) => (
                p,
                "Restore this version?",
                "The current instructions will stay in history. Folder links and copies won’t change.",
                "Restore version",
            ),
            Edit::Attach(p, _) => (
                p,
                "Attach this routine?",
                "The routine will use this project’s instructions. Automatic runs pause until you review the schedule.",
                "Attach routine",
            ),
            Edit::Detach(p, _) => (
                p,
                "Remove this routine from the project?",
                "The routine and its history stay in Routines. Automatic runs pause until you review the schedule.",
                "Detach routine",
            ),
            _ => return None,
        };
        let current = entries.iter().find(|e| e.pick() == *project);
        let mut card = panel(t)
            .child(woven_ui::settings::heading(heading))
            .child(note(t, explain));
        if let Some(change) = current {
            card = card.child(title(change.current.name.clone()));
            match edit {
                Edit::Save { name, body, .. } => {
                    if name != &change.current.name {
                        card = card.child(note(t, format!("New name · {name}")));
                    }
                    card = card.child(preview(t, patch(&change.current.body, body)));
                }
                Edit::Restore(_, number) => {
                    if let Some(old) = change.history.iter().find(|r| r.number == *number) {
                        card = card
                            .child(note(t, format!("Version {number} · {}", old.name)))
                            .child(preview(t, patch(&change.current.body, &old.body)));
                    }
                }
                Edit::Attach(_, r) | Edit::Detach(_, r) => {
                    card = card.child(note(t, format!("Routine · {}", r.name)));
                    if matches!(edit, Edit::Attach(..)) {
                        card = card.child(preview(t, change.current.body.clone()));
                    }
                }
                _ => {}
            }
        }
        let affected = routines(entries, &project.id)
            .map(Entry::pick)
            .collect::<Vec<_>>();
        if !matches!(edit, Edit::Attach(..) | Edit::Detach(..) | Edit::Remove(_))
            && !affected.is_empty()
        {
            card = card
                .child(title("Automatic runs will pause"))
                .children(affected.iter().map(|r| note(t, r.name.clone())));
        }
        let attached = matches!(edit, Edit::Remove(_))
            && entries
                .iter()
                .any(|e| e.current.project.as_ref() == Some(&project.id));
        if attached {
            card = card.child(note(
                t,
                "Detach all routines, including archived ones, before deleting this project.",
            ));
        }
        let id = project.id.clone();
        let check = !matches!(edit, Edit::Attach(..) | Edit::Detach(..));
        Some(
            card.child(
                line()
                    .child(
                        button("library-no", t, "Cancel", Weight::Plain).on_press(cx.listener(
                            |me, _, _, cx| {
                                me.question = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("library-yes", t, confirm, Weight::Quiet)
                            .disabled(attached || current.is_none())
                            .on_press(cx.listener(move |me, _, _, cx| {
                                if check
                                    && !agents::global(cx).is_some_and(|a| {
                                        a.read(cx).library(me.space(cx)).is_ok_and(|items| {
                                            routines(items, &id)
                                                .map(Entry::pick)
                                                .eq(affected.iter().cloned())
                                        })
                                    })
                                {
                                    me.error =
                                        Some("The routines changed. Review the project again.");
                                    me.question = None;
                                    cx.notify();
                                    return;
                                }
                                if let Some(edit) = me.question.take() {
                                    me.save(edit, cx);
                                }
                            })),
                    ),
            )
            .into_any_element(),
        )
    }
}
