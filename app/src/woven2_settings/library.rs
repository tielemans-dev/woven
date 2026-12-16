use crate::tokens::radius;
mod combine;
mod linked;
mod projects;
mod skill;
mod timing;
mod transfer;
use super::{Services, SettingsRoom, panels::*};
use crate::{
    agents::{
        self, Agents,
        library::{Edit, Entry, Kind, Pick},
        notes::NOTES,
    },
    shell::ask::{self, Launch},
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, PathPromptOptions, Render, Window,
    div, prelude::*, px, rgba,
};
use woven_text_input::TextInput;
use woven_ui::{
    button::Weight,
    icon::{Icon, icon},
    settings::{action as button, choice_bar, disclosure, primary_action, section, setting_row},
    tokens::Theme,
    woven_primitives::prelude::Key,
};

#[derive(Default, PartialEq, Eq)]
enum Page {
    #[default]
    List,
    Edit(Option<Pick>),
    Inspect(String),
    Versions(String),
    Builtin(usize),
    Linked(Option<Pick>),
    Combine,
    Transfer,
}

pub(super) struct LibraryView {
    kind: Kind,
    services: Services,
    timer: timing::TimerEditor,
    linked: linked::Linked,
    combine: combine::Combine,
    skill: skill::Fields,
    owner: Option<String>,
    page: Page,
    project: Option<String>,
    details: Option<projects::Details>,
    filter: Entity<TextInput>,
    name: Entity<TextInput>,
    body: Entity<TextInput>,
    archived: bool,
    question: Option<Edit>,
    error: Option<&'static str>,
    pending: Option<skill::Draft>,
    importing: bool,
    expanded: bool,
    transfer: Option<transfer::Transfer>,
}

fn time(stamp: i64) -> String {
    chrono::DateTime::from_timestamp(stamp, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%e %b · %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

pub(super) fn patch(before: &str, after: &str) -> String {
    let old: Vec<_> = before.split_inclusive('\n').collect();
    let new: Vec<_> = after.split_inclusive('\n').collect();
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[same..]
        .iter()
        .rev()
        .zip(new[same..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut diff = String::new();
    for (marker, rows) in [
        ("−", &old[same..old.len() - end]),
        ("+", &new[same..new.len() - end]),
    ] {
        for row in rows {
            diff.push_str(marker);
            diff.push_str("  ");
            diff.push_str(row);
            if !row.ends_with('\n') {
                if !before.is_empty()
                    && !after.is_empty()
                    && before.ends_with('\n') != after.ends_with('\n')
                {
                    diff.push_str("  [no final newline]");
                }
                diff.push('\n');
            }
        }
    }
    if diff.is_empty() {
        diff.push_str("No changes.");
    }
    diff
}

fn difference(old: &str, new: &str) -> String {
    let old: Vec<_> = old.lines().collect();
    let new: Vec<_> = new.lines().collect();
    let before = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let after = old[before..]
        .iter()
        .rev()
        .zip(new[before..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    old[before..old.len() - after]
        .iter()
        .map(|line| format!("−  {line}"))
        .chain(
            new[before..new.len() - after]
                .iter()
                .map(|line| format!("+  {line}")),
        )
        .take(16)
        .collect::<Vec<_>>()
        .join("\n")
}

impl LibraryView {
    pub fn new(room: SettingsRoom, services: Services, cx: &mut Context<Self>) -> Self {
        let kind = match room {
            SettingsRoom::Memories => Kind::Memory,
            SettingsRoom::Projects => Kind::Project,
            SettingsRoom::Capabilities => Kind::Skill,
            SettingsRoom::Routines => Kind::Routine,
            _ => unreachable!(),
        };
        let search = match kind {
            Kind::Memory => "Search memories",
            Kind::Project => "Search projects",
            Kind::Skill => "Search skills",
            Kind::Routine => "Search routines",
        };
        let filter = input(cx, search, search);
        cx.observe(&filter, |_, _, cx| cx.notify()).detach();
        if let Some(a) = agents::global(cx) {
            cx.observe(&a, |_, _, cx| cx.notify()).detach();
        }
        let hint = match kind {
            Kind::Project => "Add instructions to share when you start a task here",
            Kind::Memory => "Write a note in Markdown",
            Kind::Skill => "Describe the steps this skill should follow",
            Kind::Routine => "What should each new run do?",
        };
        let body = cx.new(|cx| {
            TextInput::new(hint, cx)
                .spoken("Contents")
                .multi_line(12)
                .with_history()
        });
        let name = input(
            cx,
            "Name",
            if kind == Kind::Memory {
                "Folder / Name or just a name"
            } else {
                "Name"
            },
        );
        Self {
            kind,
            services,
            linked: linked::Linked::new(cx),
            combine: Default::default(),
            skill: skill::Fields::new(cx),
            timer: timing::TimerEditor::new(cx),
            filter,
            name,
            body,
            page: Page::List,
            owner: None,
            project: None,
            details: None,
            archived: false,
            question: None,
            error: None,
            pending: None,
            importing: false,
            expanded: false,
            transfer: None,
        }
    }
    fn space(&self, cx: &App) -> u64 {
        self.services.app.front_space(cx)
    }
    pub(super) fn jump(&mut self, space: u64, project: Option<&str>, cx: &mut Context<Self>) {
        if self.space(cx) != space || matches!(self.page, Page::Edit(_)) || self.question.is_some()
        {
            return;
        }
        let Some(a) = agents::global(cx) else {
            return;
        };
        let Ok(profile) = a.read(cx).library_profile(space) else {
            return;
        };
        if self.owner.as_ref().is_some_and(|p| p != &profile) {
            return;
        }
        self.owner = Some(profile);
        if let Some(id) = project {
            if a.read(cx).library(space).is_ok_and(|rows| {
                rows.iter()
                    .any(|e| e.kind == Kind::Project && e.id == id && !e.current.archived)
            }) {
                self.go(Page::Inspect(id.to_string()), cx);
            }
        } else {
            self.archived = false;
            self.go(Page::List, cx);
        }
    }
    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.question = None;
        self.error = None;
        self.linked.reset();
        self.combine = Default::default();
        self.skill.status = None;
        self.timer.state = None;
        self.timer.worker = None;
        self.timer.compare = false;
        self.transfer = (page == Page::Transfer && self.kind == Kind::Memory)
            .then(|| transfer::Transfer::new(cx));
        if let Page::Inspect(id) = &page
            && self.kind == Kind::Routine
            && let Some(a) = agents::global(cx)
        {
            let space = self.space(cx);
            if a.read(cx).library_profile(space).ok() == self.owner {
                a.update(cx, |agents, cx| agents.show_routine_results(space, id, cx));
            }
        }
        self.page = page;
        self.details = None;
        if self.kind == Kind::Project && matches!(self.page, Page::Inspect(_)) {
            self.open_project(cx);
        }
        cx.notify();
    }
    fn edit(
        &mut self,
        entry: Option<&Entry>,
        name: &str,
        body: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = entry.and_then(|e| e.current.project.clone());
        fill(&self.name, name, window, cx);
        fill(&self.body, body, window, cx);
        self.project = project;
        if self.kind == Kind::Routine {
            fill(
                &self.timer.memory,
                entry.map_or("", |e| e.current.memory.as_str()),
                window,
                cx,
            );
        }
        if self.kind == Kind::Skill {
            self.skill.set(
                &entry.map(|e| e.current.skill.clone()).unwrap_or_default(),
                window,
                cx,
            );
        }
        self.go(Page::Edit(entry.map(Entry::pick)), cx);
        window.focus(&self.name.focus_handle(cx), cx);
    }
    fn save(&mut self, change: Edit, cx: &mut Context<Self>) {
        let (Some(a), Some(profile)) = (agents::global(cx), self.owner.as_deref()) else {
            return;
        };
        let space = self.space(cx);
        let back = matches!(change, Edit::Remove(_) | Edit::Archive(..));
        let project = match &change {
            Edit::Detach(p, _) => Some(p.clone()),
            _ => None,
        };
        match a.update(cx, |a, cx| a.edit_library(space, profile, change, cx)) {
            Ok(pick) => self.go(
                match project.or(pick) {
                    Some(pick) if !back => Page::Inspect(pick.id),
                    _ => Page::List,
                },
                cx,
            ),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn confirm(&mut self, edit: Edit, cx: &mut Context<Self>) {
        self.question = Some(edit);
        self.error = None;
        cx.notify();
    }
    fn import(&mut self, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let Some(owner) = self.owner.clone() else {
            return;
        };
        let skill = self.kind == Kind::Skill;
        let fixture = if agents::personal::private_test() {
            let Some(path) = std::env::var_os("BROWSER_SKILL_PACKAGE")
                .filter(|_| skill && !cfg!(feature = "prod"))
            else {
                self.error = Some("The system file dialog is disabled in this test session.");
                cx.notify();
                return;
            };
            Some(std::path::PathBuf::from(path))
        } else {
            None
        };
        self.error = None;
        self.importing = true;
        let picker = fixture.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: skill,
                multiple: false,
                prompt: None,
            })
        });
        cx.spawn(async move |view, cx| {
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
                        .spawn(async move { skill::import(&path, skill) })
                        .await,
                )
            } else {
                None
            };
            _ = view.update(cx, |me, cx| {
                me.importing = false;
                if me.page == Page::List
                    && me.owner.as_ref() == Some(&owner)
                    && agents::global(cx).is_some_and(|a| {
                        a.read(cx).library_profile(me.space(cx)).as_ref() == Ok(&owner)
                    })
                {
                    match result {
                        Some(Ok(draft)) => me.pending = Some(draft),
                        Some(Err(e)) => me.error = Some(e),
                        _ => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn open(&mut self, launch: Launch, cx: &mut Context<Self>) {
        let space = self.space(cx);
        if self.services.app.library_task(space, launch, cx) {
            super::close_settings_window(cx);
        } else {
            self.error = Some(
                "Finish your current draft, or check that the task and profile are still available.",
            );
            cx.notify();
        }
    }
    fn editor(
        &self,
        t: &'static Theme,
        entries: &[Entry],
        original: Option<Pick>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut card=panel(t)
            .child(line().child(heading(format!("{} {}",if original.is_some(){"Edit"}else{"New"},self.kind.name().to_lowercase())))
                .child(button("library-cancel",t,"Cancel",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.go(Page::List,cx))))
                .child(button("library-save",t,"Save",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|{
                    if me.body.read(cx).composing() || me.name.read(cx).composing(){return;}
                    let name=me.name.read(cx).text().to_owned();
                    let body=me.body.read(cx).text().to_owned();
                    if me.kind==Kind::Skill{
                        match me.skill.options(cx){
                            Ok(skill)=>me.save(Edit::SaveSkill{original:original.clone(),name,body,skill},cx),
                            Err(e)=>{me.error=Some(e);cx.notify();}
                        }
                    }else{
                        if me.timer.memory.read(cx).composing(){return;}
                        let memory=if me.kind==Kind::Routine{me.timer.memory.read(cx).text().to_owned()}else{String::new()};
                        let change=Edit::Save{original:original.clone(),kind:me.kind,name,body,project:me.project.clone(),memory};
                        if me.kind==Kind::Project && original.is_some(){me.confirm(change,cx);}else{me.save(change,cx);}
                    }
                }))))
            .child(field(t,"library-name","Name",&self.name))
            .when(self.kind==Kind::Project,|el|el.child(title("AGENTS.md")))
            .child(field(t,"library-body",if self.kind==Kind::Project{"Project instructions"}else{"Contents"},&self.body))
            .when(self.kind==Kind::Skill,|el|el.child(self.skill.ui(t)))
            .child(note(t,match self.kind{
                Kind::Skill=>"Text only. Personal skills with the same name take precedence in the / menu. Importing a skill never runs code.",
                Kind::Project=>"Task history stays separate. Instructions appear as a removable attachment before you send. Text cannot grant access to files, tabs or accounts.",
                Kind::Routine=>"Each run starts a separate task. Select a project to include its instructions.",
                Kind::Memory=>"Use a slash in a title to group notes. MEMORY.md is a short briefing and USER.md holds preferences. Keep passwords and keys out of notes."
            }));
        if self.kind == Kind::Routine {
            card=card.child(title("Routine memory"))
                .child(field(t,"timer-memory","Routine memory",&self.timer.memory))
                .child(note(t,"Only this routine uses this note. Scheduled runs send it with your prompt. Saving pauses the schedule until you review it again."));
            let options = std::iter::once((None, "No project".to_string())).chain(
                entries
                    .iter()
                    .filter(|e| e.kind == Kind::Project && !e.current.archived)
                    .map(|e| (Some(e.id.clone()), e.current.name.clone())),
            );
            card =
                card.child(title("Project"))
                    .child(line().flex_wrap().children(options.enumerate().map(
                        |(i, (key, name))| {
                            button(
                                ("library-project", i),
                                t,
                                name,
                                if self.project == key {
                                    Weight::Quiet
                                } else {
                                    Weight::Plain
                                },
                            )
                            .on_press(cx.listener(
                                move |me, _, _, cx| {
                                    me.project = key.clone();
                                    cx.notify();
                                },
                            ))
                        },
                    )));
        }
        card.into_any_element()
    }
    fn question(&self, t: &'static Theme, cx: &Context<Self>) -> Option<AnyElement> {
        let (words, confirm) = match self.question.as_ref()? {
            Edit::ForgetHistory(_) => (
                "Clear every earlier version of this item? The current version stays. You can’t undo this.",
                "Clear history",
            ),
            Edit::Remove(_) => (
                "Delete this item and its complete edit history? Existing conversations will keep any text you already shared.",
                "Delete permanently",
            ),
            Edit::Archive(p, true) if p.kind == Kind::Routine => (
                "Archive this routine? Automatic runs pause. Its event trigger is revoked and any active run from that source stops.",
                "Archive",
            ),
            Edit::Archive(_, true) => (
                "Move this item out of active use? You can restore it later. Existing tasks stay in your library.",
                "Archive",
            ),
            Edit::Restore(..) => (
                "Make this version current? The existing version will stay in history.",
                "Restore version",
            ),
            _ => return None,
        };
        Some(
            panel(t)
                .child(note(t, words))
                .child(
                    line()
                        .child(button("library-no", t, "Cancel", Weight::Plain).on_press(
                            cx.listener(|me, _, _, cx| {
                                me.question = None;
                                cx.notify();
                            }),
                        ))
                        .child(button("library-yes", t, confirm, Weight::Quiet).on_press(
                            cx.listener(|me, _, _, cx| {
                                if let Some(change) = me.question.take() {
                                    me.save(change, cx);
                                }
                            }),
                        )),
                )
                .into_any_element(),
        )
    }
    fn versions(&self, t: &'static Theme, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let id = entry.id.clone();
        let mut card=panel(t).child(line().child(heading("Edit history"))
            .child(button("library-back",t,"Done",Weight::Quiet).on_press(cx.listener(move|me,_,_,cx|me.go(Page::Inspect(id.clone()),cx)))))
            .child(note(t,"Changes from each saved version to the current text. The ten most recent earlier versions are kept. Up to 16 changed lines are shown."));
        let clear = entry.pick();
        card = card
            .when(
                entry.current.number > entry.history.len() as u64 + 1,
                |el| el.child(note(t, "Some earlier versions expired or were cleared.")),
            )
            .child(line().child(
                button("library-clear-history", t, "Clear history…", Weight::Plain).on_press(
                    cx.listener(move |me, _, _, cx| {
                        me.confirm(Edit::ForgetHistory(clear.clone()), cx)
                    }),
                ),
            ));
        for (i, past) in entry.history.iter().enumerate() {
            let pick = entry.pick();
            let version = past.number;
            let mut diff = difference(&past.body, &entry.current.body);
            if past.memory != entry.current.memory {
                diff.push_str("\nRoutine memory\n");
                diff.push_str(&difference(&past.memory, &entry.current.memory));
            }
            card = card
                .child(
                    line()
                        .child(title(format!(
                            "v{version} · {}  {}",
                            past.name,
                            if past.archived { "· archived" } else { "" }
                        )))
                        .child(note(t, time(past.time)))
                        .child(
                            button(("library-undo", i), t, "Restore…", Weight::Quiet).on_press(
                                cx.listener(move |me, _, _, cx| {
                                    me.confirm(Edit::Restore(pick.clone(), version), cx)
                                }),
                            ),
                        ),
                )
                .when(!diff.is_empty(), |card| {
                    card.child(
                        div()
                            .bg(rgba(t.page))
                            .rounded(px(radius::CONTROL))
                            .p(px(9.))
                            .max_h(px(175.))
                            .overflow_hidden()
                            .child(note(t, diff)),
                    )
                });
        }
        card.into_any_element()
    }
    fn detail(
        &self,
        t: &'static Theme,
        entry: &Entry,
        entries: &[Entry],
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let pick = entry.pick();
        let back_id = entry.id.clone();
        let name = entry.current.name.clone();
        let body = entry.current.body.clone();
        let archived = entry.current.archived;
        let mut card = panel(t)
            .child(
                line()
                    .child(
                        button("library-back", t, "‹ All", Weight::Plain)
                            .on_press(cx.listener(|me, _, _, cx| me.go(Page::List, cx))),
                    )
                    .child(title(name.clone()))
                    .child(note(t, time(entry.current.time)))
                    .child(
                        button(
                            "library-versions",
                            t,
                            format!("v{} · History", entry.current.number),
                            Weight::Plain,
                        )
                        .disabled(entry.history.is_empty())
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.go(Page::Versions(back_id.clone()), cx)
                        })),
                    ),
            )
            .when(!body.is_empty(), |el| {
                el.child(
                    div()
                        .id("library-reading")
                        .max_h(px(245.))
                        .overflow_y_scroll()
                        .bg(rgba(t.page))
                        .p(px(12.))
                        .rounded(px(radius::CONTROL))
                        .child(body.clone()),
                )
            });
        let mut actions = line().flex_wrap();
        if archived {
            let p = pick.clone();
            actions = actions
                .child(
                    button("library-restore", t, "Restore", Weight::Quiet).on_press(cx.listener(
                        move |me, _, _, cx| me.save(Edit::Archive(p.clone(), false), cx),
                    )),
                )
                .child(
                    button("library-delete", t, "Delete…", Weight::Plain).on_press(
                        cx.listener(move |me, _, _, cx| me.confirm(Edit::Remove(pick.clone()), cx)),
                    ),
                );
        } else {
            let data = entry.clone();
            let document = entry.routine_memory();
            if let Some((_, memory)) = &document {
                card = card.child(title("Routine memory")).child(
                    div()
                        .id("timer-reading")
                        .max_h(px(105.))
                        .overflow_y_scroll()
                        .child(note(t, memory.clone())),
                );
            }
            let label = match self.kind {
                Kind::Routine => "Review & run",
                Kind::Project => "New task",
                Kind::Skill | Kind::Memory => "Use in Ask",
            };
            let project = entry
                .current
                .project
                .as_deref()
                .and_then(|id| entries.iter().find(|e| e.id == id && !e.current.archived));
            if entry.current.project.is_some() {
                card = card.child(note(
                    t,
                    project.map_or_else(
                        || "This project was archived. Choose another project.".to_string(),
                        |e| format!("Project · {}", e.current.name),
                    ),
                ));
            }
            let ready = (self.kind != Kind::Memory || agents.memories_on(self.space(cx)))
                && (entry.current.project.is_none() || project.is_some())
                && (self.kind != Kind::Skill || !entry.current.skill.disabled);
            let (prompt, items) = if self.kind == Kind::Routine {
                (
                    body,
                    project.map(Entry::pick).into_iter().collect::<Vec<_>>(),
                )
            } else {
                (String::new(), vec![pick.clone()])
            };
            actions = actions
                .child(
                    button("library-use", t, label, Weight::Quiet)
                        .disabled(!ready)
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.open(
                                Launch {
                                    prompt: prompt.clone(),
                                    items: items.clone(),
                                    document: document.clone(),
                                    ..Default::default()
                                },
                                cx,
                            )
                        })),
                )
                .child(
                    button("library-edit", t, "Edit", Weight::Plain).on_press(cx.listener(
                        move |me, _, window, cx| {
                            me.edit(
                                Some(&data),
                                &data.current.name,
                                &data.current.body,
                                window,
                                cx,
                            )
                        },
                    )),
                )
                .child(
                    button("library-archive", t, "Archive…", Weight::Plain).on_press(cx.listener(
                        move |me, _, _, cx| me.confirm(Edit::Archive(pick.clone(), true), cx),
                    )),
                );
        }
        card = card.child(actions);
        if entry.kind == Kind::Skill {
            let settings = &entry.current.skill;
            let name = &entry.current.name;
            let custom = NOTES.iter().any(|n| n.name.eq_ignore_ascii_case(name));
            let exposure = if settings.disabled || archived {
                "Inactive"
            } else if custom {
                "Overrides built-in"
            } else {
                "Personal skill"
            };
            let terms = settings
                .words
                .iter()
                .chain(&settings.sites)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let pick = entry.pick();
            let disabled = settings.disabled;
            card = card
                .child(line().child(title(exposure)).when(!archived, |el| {
                    el.child(
                        button(
                            "skill-toggle",
                            t,
                            if disabled { "Enable" } else { "Disable" },
                            Weight::Quiet,
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.save(Edit::UseSkill(pick.clone(), disabled), cx)
                        })),
                    )
                }))
                .when(!settings.description.is_empty(), |el| {
                    el.child(note(t, settings.description.clone()))
                })
                .child(note(
                    t,
                    if terms.is_empty() {
                        "Use manually with / or $".to_string()
                    } else {
                        format!("Suggest for · {terms}")
                    },
                ))
                .child(self.skill_actions(t, name, &entry.current.body, settings, cx));
        }
        if entry.kind == Kind::Routine && !entry.current.archived {
            let project = entry
                .current
                .project
                .as_deref()
                .and_then(|id| entries.iter().find(|e| e.id == id && !e.current.archived));
            if entry.current.project.is_none() || project.is_some() {
                return div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(14.))
                    .child(card)
                    .child(self.timing(t, entry, project, agents, cx))
                    .into_any_element();
            }
        }
        if entry.kind == Kind::Project {
            return self.project_page(t, card, entry, entries, agents, cx);
        }
        card.into_any_element()
    }
    fn builtin(&self, t: &'static Theme, i: usize, cx: &Context<Self>) -> AnyElement {
        let item = &NOTES[i];
        let mut hosts = item.hosts.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if let Some(subdomain) = item.tenants {
            hosts.push(format!("*.{subdomain}"));
        }
        let active = agents::global(cx)
            .is_some_and(|a| a.read(cx).builtin_enabled(self.space(cx), item.name));
        panel(t)
            .child(
                line()
                    .child(
                        button("library-back", t, "‹ Skills", Weight::Plain)
                            .on_press(cx.listener(|me, _, _, cx| me.go(Page::List, cx))),
                    )
                    .child(title(item.name))
                    .child(note(t, "Built-in"))
                    .child(
                        button("library-custom", t, "Customize", Weight::Quiet).on_press(
                            cx.listener(move |me, _, window, cx| {
                                me.edit(None, item.name, item.text(), window, cx)
                            }),
                        ),
                    ),
            )
            .child(
                line()
                    .child(title(format!("{}{}", hosts.join(" · "), item.path)))
                    .child(
                        button(
                            "skill-use-builtin",
                            t,
                            if active {
                                "Disable in profile"
                            } else {
                                "Enable in profile"
                            },
                            Weight::Plain,
                        )
                        .on_press(
                            cx.listener(move |me, _, _, cx| me.set_builtin(item.name, !active, cx)),
                        ),
                    ),
            )
            .child(note(
                t,
                "Site guidance only. No files, executable code or extra permissions are included.",
            ))
            .child(self.skill_actions(t, item.name, item.text(), &Default::default(), cx))
            .child(div().child(item.text()))
            .into_any_element()
    }
    fn briefing_controls(
        &self,
        t: &'static Theme,
        entries: &[Entry],
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut controls = line().flex_wrap();
        for (i, label) in agents::library::BRIEF.iter().copied().enumerate() {
            let existing = entries
                .iter()
                .find(|e| {
                    e.kind == Kind::Memory
                        && !e.current.archived
                        && e.current.name.eq_ignore_ascii_case(label)
                })
                .map(|e| e.id.clone());
            let text = match (i, existing.is_some()) {
                (0, true) => "Briefing",
                (0, false) => "Add briefing",
                (_, true) => "About me",
                (_, false) => "Add preferences",
            };
            controls = controls.child(
                button(("memory-brief", i), t, text, Weight::Quiet).on_press(cx.listener(
                    move |me, _, window, cx| {
                        if let Some(id) = &existing {
                            me.go(Page::Inspect(id.clone()), cx);
                        } else {
                            me.edit(None, label, "", window, cx);
                            window.focus(&me.body.focus_handle(cx), cx);
                        }
                    },
                )),
            );
        }
        let picks = agents.briefing(self.space(cx));
        controls
            .child(self.combine_button(t, agents, cx))
            .when(!picks.is_empty(), |el| {
                el.child(
                    button("memory-start", t, "Use briefing in Ask", Weight::Quiet).on_press(
                        cx.listener(move |me, _, _, cx| {
                            me.open(
                                Launch {
                                    items: picks.clone(),
                                    ..Default::default()
                                },
                                cx,
                            );
                        }),
                    ),
                )
            })
            .into_any_element()
    }
    fn list(
        &self,
        t: &'static Theme,
        entries: &[Entry],
        agents: &Agents,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (heading, explanation, glyph, empty) = match self.kind {
            Kind::Memory => (
                "My memories",
                "Only notes you attach and confirm are sent to a provider.",
                Icon::History,
                "Write a note to use in Ask.",
            ),
            Kind::Project => (
                "Projects",
                "Group tasks and routines without granting access to files or sites.",
                Icon::Folder,
                "Start a project to keep related work together.",
            ),
            Kind::Skill => (
                "Personal skills",
                "Type / or $ in Ask to use a skill.",
                Icon::Puzzle,
                "Create a skill or import a Markdown file or a folder with SKILL.md.",
            ),
            Kind::Routine => (
                "Routines",
                "Review a saved prompt in a new task before each run.",
                Icon::Sync,
                "Save a prompt you use often.",
            ),
        };
        let query = self.filter.read(cx).text().trim().to_lowercase();
        let hidden = self.archived;
        let count = entries
            .iter()
            .filter(|entry| entry.kind == self.kind && entry.current.archived == hidden)
            .count();
        let searchable = count >= 6
            || !query.is_empty()
            || (!hidden && matches!(self.kind, Kind::Skill | Kind::Memory));
        let view = choice_bar(
            t,
            "library-view",
            "Show items",
            [
                ("library-active", "Active"),
                ("library-archived", "Archived"),
            ],
            if hidden {
                "library-archived"
            } else {
                "library-active"
            },
        )
        .on_change(cx.listener(|me, key: &Key, _, cx| {
            me.archived = key.as_ref() == "library-archived";
            me.go(Page::List, cx);
        }));
        let toolbar = line()
            .flex_wrap()
            .child(view)
            .child(div().flex_1().min_w_0().when(searchable, |slot| {
                slot.min_w(px(130.)).child(search_field(
                    t,
                    "library-filter",
                    "Search",
                    &self.filter,
                ))
            }))
            .when(!hidden, |bar| {
                bar.when(self.kind == Kind::Memory, |bar| {
                    bar.child(self.transfer_button(t, cx))
                })
                .child(
                    button("library-import", t, "Import…", Weight::Plain)
                        .disabled(self.importing)
                        .on_press(cx.listener(|me, _, _, cx| me.import(cx))),
                )
                .child(
                    primary_action(
                        "library-new",
                        t,
                        format!("New {}", self.kind.name().to_lowercase()),
                        Some(Icon::Plus),
                    )
                    .disabled(self.importing)
                    .on_press(cx.listener(|me, _, window, cx| me.edit(None, "", "", window, cx))),
                )
            });
        let mut matches = entries
            .iter()
            .filter(|e| e.kind == self.kind && e.current.archived == hidden && e.matches(&query))
            .collect::<Vec<_>>();
        if self.kind == Kind::Memory {
            matches.sort_by_cached_key(|e| e.current.name.to_lowercase());
        }
        let mut rows = Vec::new();
        if matches.is_empty() {
            let (mark, label, detail) = if !query.is_empty() {
                (
                    Icon::Search,
                    "No matches",
                    "Try a different name or phrase.",
                )
            } else if hidden {
                (
                    glyph,
                    "Archive is empty",
                    "Archived items will appear here.",
                )
            } else {
                (
                    glyph,
                    match self.kind {
                        Kind::Skill => "No personal skills yet",
                        Kind::Memory => "No memories yet",
                        Kind::Project => "No projects yet",
                        Kind::Routine => "No routines yet",
                    },
                    empty,
                )
            };
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py(px(20.))
                    .gap(px(5.))
                    .child(icon(mark, 18., t.ink2))
                    .child(title(label).flex_none())
                    .child(note(t, detail))
                    .into_any_element(),
            );
        }
        let mut last_parent = String::new();
        for (i, e) in matches.iter().enumerate() {
            let id = e.id.clone();
            let (parent, leaf) = if self.kind == Kind::Memory {
                e.current
                    .name
                    .rsplit_once('/')
                    .unwrap_or(("", &e.current.name))
            } else {
                ("", e.current.name.as_str())
            };
            if !parent.is_empty() && parent != last_parent {
                rows.push(
                    line()
                        .h(px(30.))
                        .child(icon(Icon::Folder, 13., t.ink2))
                        .child(note(t, parent.replace('/', "  ›  ")).truncate())
                        .into_any_element(),
                );
            }
            last_parent = parent.to_owned();
            let caption = if self.kind == Kind::Project {
                let space = self.space(cx);
                let n = agents
                    .tasks()
                    .filter(|task| {
                        !task.deleted
                            && task.labels.project.as_ref() == Some(&id)
                            && agents.task_in_profile(&task.agent, space)
                    })
                    .count();
                format!(
                    "{n} {} · {}",
                    if n == 1 { "task" } else { "tasks" },
                    time(e.current.time)
                )
            } else if self.kind == Kind::Skill && e.current.skill.disabled {
                "Disabled".to_string()
            } else if self.kind == Kind::Skill
                && NOTES
                    .iter()
                    .any(|n| n.name.eq_ignore_ascii_case(&e.current.name))
            {
                "Personal version".to_owned()
            } else {
                if let Some(s) = agents.schedule(self.space(cx), &e.id) {
                    if let Some(at) = s.next {
                        format!("Next · {}", time(at))
                    } else if s.attention {
                        "Needs attention".to_owned()
                    } else if !s.paused() {
                        s.rule.describe()
                    } else {
                        "Inactive".to_owned()
                    }
                } else {
                    format!("v{} · {}", e.current.number, time(e.current.time))
                }
            };
            let open = disclosure(
                t,
                ("library-open", i),
                leaf.trim().to_owned(),
                Some(caption),
                None,
            )
            .on_press(cx.listener(move |me, _, _, cx| me.go(Page::Inspect(id.clone()), cx)));
            rows.push(
                div()
                    .when(!parent.is_empty(), |row| row.pl(px(14.)))
                    .child(open)
                    .into_any_element(),
            );
        }
        let label = (!matches.is_empty()).then(|| {
            format!(
                "{} · {}",
                if hidden { "Archived" } else { heading },
                matches.len()
            )
        });
        let mut root = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(14.))
            .child(note(t, explanation))
            .child(toolbar)
            .child(section(t, label.as_deref(), rows));
        if self.kind == Kind::Memory && !hidden {
            let enabled = agents.memories_on(self.space(cx));
            if query.is_empty() {
                let card=list_block(t).child(line().child(title("Use memories in Ask"))
                    .child(setting_switch(t,"memory-toggle","Use memories in Ask",enabled).on_change(cx.listener(move|me,on:&bool,_,cx|{
                        let (Some(a),Some(owner))=(agents::global(cx),me.owner.as_deref())else{return;};
                        let space=me.space(cx);
                        me.error=a.update(cx,|agents,cx|agents.set_memories(space,owner,*on,cx)).err();
                        cx.notify();
                    }))))
                    .child(note(t,if enabled{"Choose notes for each prompt. Your briefing combines two short notes, up to 4 KB each."}else{"Notes stay editable. Sharing notes and indexing linked folders are paused in this profile."}));
                root = root.child(card.when(enabled, |el| {
                    el.child(self.briefing_controls(t, entries, agents, cx))
                }));
            }
            if enabled {
                root = root.child(self.linked_section(t, agents, &query, cx));
            }
        }
        if self.kind == Kind::Skill && !hidden {
            let enabled = agents.notes_on();
            let controls = line()
                .child(
                    button(
                        "library-expand",
                        t,
                        if self.expanded { "Hide" } else { "Browse" },
                        Weight::Plain,
                    )
                    .on_press(cx.listener(|me, _, _, cx| {
                        me.expanded = !me.expanded;
                        cx.notify();
                    })),
                )
                .child(
                    setting_switch(t, "library-notes", "Built-in site skills", enabled).on_change(
                        cx.listener(|_, on: &bool, _, cx| {
                            if let Some(state) = agents::global(cx) {
                                state.update(cx, |state, cx| state.set_notes_on(*on, cx));
                            }
                        }),
                    ),
                );
            let mut list = vec![
                setting_row(
                    t,
                    "site-skills",
                    "Built-in site skills",
                    Some(format!(
                        "{} site guides · All profiles on this device",
                        NOTES.len()
                    )),
                    None,
                    Some(controls.into_any_element()),
                )
                .into_any_element(),
            ];
            if self.expanded || !query.is_empty() {
                for (i, n) in NOTES.iter().enumerate() {
                    if !query.is_empty()
                        && !n.name.to_lowercase().contains(&query)
                        && !n.hosts.iter().any(|h| h.contains(&query))
                    {
                        continue;
                    }
                    let active = agents.builtin_enabled(self.space(cx), n.name);
                    let custom = entries.iter().any(|e| {
                        e.kind == Kind::Skill
                            && !e.current.archived
                            && !e.current.skill.disabled
                            && e.current.name.eq_ignore_ascii_case(n.name)
                    });
                    let read = disclosure(
                        t,
                        ("library-builtin", i),
                        n.name,
                        custom.then(|| "Using personal version".to_owned()),
                        None,
                    )
                    .on_press(cx.listener(move |me, _, _, cx| me.go(Page::Builtin(i), cx)));
                    list.push(
                        line()
                            .child(div().min_w_0().flex_1().child(read))
                            .child(
                                setting_switch(t, ("skill-switch", i), n.name, active)
                                    .disabled(!enabled || custom)
                                    .on_change(cx.listener(move |me, on: &bool, _, cx| {
                                        me.set_builtin(n.name, *on, cx)
                                    })),
                            )
                            .into_any_element(),
                    );
                }
            }
            root = root.child(section(t, None, list));
        }
        root.into_any_element()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(window, cx);
        let entity = agents::global(cx);
        let space = self.space(cx);
        let available = entity
            .as_ref()
            .ok_or("The library is unavailable.")
            .and_then(|a| a.read(cx).library_profile(space));
        if (self.transfer.is_some() || matches!(self.page, Page::Linked(_)))
            && (available.is_err() || available.as_ref().ok() != self.owner.as_ref())
        {
            self.transfer = None;
            self.linked.reset();
            self.page = Page::List;
            self.error = None;
        }
        let owner = match available {
            Ok(p) => p,
            Err(e) => return note(t, e).into_any_element(),
        };
        let Some(entity) = entity else {
            return note(t, "The library is unavailable.").into_any_element();
        };
        if self.owner.as_ref().is_some_and(|p| p != &owner) {
            return panel(t).child(note(t,"This window belongs to a different profile. Return to the original profile or close Settings and reopen it.")).into_any_element();
        }
        if self.kind == Kind::Memory && self.owner.is_none() {
            entity.update(cx, |agents, cx| agents.index_notes(space, None, cx));
        }
        self.owner = Some(owner);
        if let Some(draft) = self.pending.take() {
            self.edit(None, &draft.name, &draft.body, window, cx);
            if self.kind == Kind::Skill {
                self.skill.set(&draft.options, window, cx);
            }
        }
        let agents = entity.read(cx);
        let entries = match agents.library(space) {
            Ok(entries) => entries,
            Err(e) => return note(t, e).into_any_element(),
        };
        if let Some(review) = self.project_review(t, entries, agents, cx) {
            return div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .children(self.error.map(|err| panel(t).child(note(t, err))))
                .child(review)
                .into_any_element();
        }
        let content = match &self.page {
            Page::List => self.list(t, entries, agents, cx),
            Page::Edit(pick) => self.editor(t, entries, pick.clone(), cx),
            Page::Inspect(id) | Page::Versions(id) => {
                match entries.iter().find(|e| e.id == *id && e.kind == self.kind) {
                    Some(e) if matches!(self.page, Page::Versions(_)) => self.versions(t, e, cx),
                    Some(e) => self.detail(t, e, entries, agents, cx),
                    None => button("library-back", t, "Item removed · See all", Weight::Quiet)
                        .on_press(cx.listener(|me, _, _, cx| me.go(Page::List, cx)))
                        .into_any_element(),
                }
            }
            Page::Builtin(i) => self.builtin(t, *i, cx),
            Page::Combine => self.combine_page(t, window, cx),
            Page::Transfer => self.transfer_page(t, cx),
            Page::Linked(pick) => self.linked_page(t, agents, pick.as_ref(), cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .gap(px(14.))
            .children(self.error.map(|err| panel(t).child(note(t, err))))
            .children(self.question(t, cx))
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn instruction_reviews_distinguish_edits_from_a_missing_final_newline() {
        assert_eq!(super::patch("One\nTwo", "One\nThree"), "−  Two\n+  Three\n");
        assert_eq!(
            super::patch("Two", "Two\n"),
            "−  Two  [no final newline]\n+  Two\n"
        );
        assert_eq!(super::patch("", "Hello"), "+  Hello\n");
        assert_eq!(super::patch("Hello", "Hello"), "No changes.");
    }
    #[test]
    fn changes_omit_unedited_prefix_and_suffix() {
        assert_eq!(super::difference("1\n2\n3", "1\n4\n3"), "−  2\n+  4");
        assert_eq!(super::difference("1\n2", "1\n2"), "");
    }
}
