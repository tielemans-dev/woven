use super::super::LIVE;
use super::*;
use browser::agents::{
    self,
    library::{Kind, Pick},
};
use browser::shell::ask::{HomeAction, Launch, PromptTrigger};
use browser::tokens::{desktop as type_size, radius, text};
use std::collections::HashMap;
use woven_ui::{
    button::{Weight, button},
    settings::SettingsRoom,
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[default]
    Tasks,
    Routines,
    Projects,
}

#[derive(Clone)]
enum Target {
    Thread(String),
    Item(Pick),
}

struct Tile {
    target: Target,
    caption: String,
    title: String,
    preview: String,
    attention: bool,
}

#[derive(Clone)]
struct Draft {
    text: SharedString,
    caret: usize,
    model: Option<ModelChoice>,
    choices: Composer,
}

#[derive(Default)]
pub(crate) struct Drafts(HashMap<(u64, u64), Draft>);

impl Draft {
    fn composer(&self, mut current: ComposerState) -> ComposerState {
        current.menu = None;
        current.composer.effort = self.choices.effort;
        current.composer.tier = self.choices.tier;
        current.composer.model = self
            .model
            .as_ref()
            .and_then(|saved| {
                current
                    .models
                    .iter()
                    .position(|m| m.provider == saved.provider && m.id == saved.id)
            })
            .unwrap_or(current.models.len());
        current.reconcile_effort();
        current
    }
}

#[derive(Default)]
pub(super) struct Home {
    scope: Option<(u64, u64)>,
    pending: Option<Draft>,
    previous: Option<String>,
    skill: Option<Pick>,
    resumed: bool,
    submitting: Option<(u64, u64)>,
    group: Section,
    archived: bool,
    all: bool,
    items: Vec<Tile>,
    error: Option<&'static str>,
    watching: Option<Subscription>,
}
impl Home {
    pub(super) fn has_draft(&self) -> bool {
        self.pending.is_some()
    }
    fn contains(&self, which: Section) -> bool {
        self.items.iter().any(|tile| tile.in_group(which))
    }
    pub(super) fn empty(&self) -> bool {
        self.items.is_empty() && !self.archived
    }
}
impl Tile {
    fn in_group(&self, which: Section) -> bool {
        match &self.target {
            Target::Thread(_) => which == Section::Tasks,
            Target::Item(pick) => matches!(
                (pick.kind, which),
                (Kind::Routine, Section::Routines) | (Kind::Project, Section::Projects)
            ),
        }
    }
}

impl Modal {
    pub(super) fn load_draft(&mut self, window: u64, profile: u64) {
        let key = (self.space, profile);
        self.work.scope = Some((window, profile));
        self.work.pending = LIVE.with_borrow(|all| {
            all.iter()
                .find(|live| live.window == window)?
                .drafts
                .0
                .get(&key)
                .cloned()
        });
    }

    pub(super) fn stash_draft(&mut self, cx: &App) {
        let Some((window, profile)) = self.work.scope.take() else {
            return;
        };
        let field = self.field.read(cx);
        if field.mode() != FieldMode::Ask {
            return;
        }
        let input = field.input().read(cx);
        let text = input.committed();
        if text.trim().is_empty() && !self.work.resumed {
            return;
        }
        let caret = if input.composing() {
            text.len()
        } else {
            input.selection().end
        };
        LIVE.with_borrow_mut(|all| {
            let Some(live) = all.iter_mut().find(|live| live.window == window) else {
                return;
            };
            let key = (self.space, profile);
            if text.trim().is_empty() {
                live.drafts.0.remove(&key);
            } else {
                let mut model = field.composer().model().cloned();
                if model.is_none() && self.work.resumed {
                    model = live.drafts.0.get(&key).and_then(|d| d.model.clone());
                }
                live.drafts.0.insert(
                    key,
                    Draft {
                        text: text.into(),
                        caret,
                        model,
                        choices: field.composer().composer,
                    },
                );
            }
        });
    }

    pub(super) fn switch_to_address(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.field.read(cx).mode() != FieldMode::Ask {
            return;
        }
        if let Some((window, profile)) = self.work.scope {
            self.stash_draft(cx);
            self.load_draft(window, profile);
        }
        self.work.resumed = false;
        self.work.error = None;
        self.field.update(cx, |field, cx| {
            field.set_mode(FieldMode::Search, cx);
            field
                .input()
                .update(cx, |input, cx| input.reset("".into(), win, cx));
        });
        self.update_suggestions(cx);
        cx.notify();
    }

    fn suggested_skill(&self, cx: &App) -> Option<Pick> {
        let field = self.field.read(cx);
        if self.work.scope.is_none() || self.private || field.mode() != FieldMode::Ask {
            return None;
        }
        let input = field.input().read(cx);
        if input.composing() || input.text().trim().is_empty() {
            return None;
        }
        agents::global(cx)?
            .read(cx)
            .suggested_skill(self.space, input.text(), &[])
    }

    pub(super) fn track_prompt(&mut self, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        if self.work.scope.is_none() || field.mode() != FieldMode::Ask {
            self.work.previous = None;
            if self.work.skill.take().is_some() {
                cx.notify();
            }
            return;
        }
        let input = field.input().read(cx);
        if input.composing() {
            return;
        }
        let text = input.text();
        if self.work.previous.as_deref() == Some(text) {
            return;
        }
        let trigger = self
            .work
            .previous
            .as_ref()
            .and_then(|before| PromptTrigger::typed(before, text, input.selection().end));
        text.clone_into(self.work.previous.get_or_insert_with(String::new));
        let skill = if trigger.is_none() {
            self.suggested_skill(cx)
        } else {
            None
        };
        let open = field.composer().menu.is_none();
        if self.work.skill != skill {
            self.work.skill = skill;
            cx.notify();
        }
        if let Some(trigger) = trigger
            && open
        {
            self.open_context(HomeAction::Trigger(trigger), cx);
        }
    }

    pub(super) fn open_context(&self, action: HomeAction, cx: &mut Context<Self>) {
        let shown = self.shown;
        let Some(Shown::Field { window, .. }) = shown.filter(|s| s.is_home()) else {
            return;
        };
        let owner = (self.space, self.profile);
        if owner.1.is_none() || self.private {
            return;
        }
        let entity = cx.entity();
        cx.defer(move |cx| {
            let Some((shell, ..)) = super::super::live(window) else {
                return;
            };
            let modal = entity.read(cx);
            if modal.shown != shown
                || (shell.read(cx).space(), shell.read(cx).personal_profile()) != owner
            {
                return;
            }
            let field = modal.field.read(cx);
            let input = field.input().read(cx);
            if field.mode() != FieldMode::Ask || input.composing() {
                return;
            }
            if let HomeAction::Trigger(t) = &action
                && (!input.selection().is_empty()
                    || !t.current(input.text(), input.selection().end))
            {
                return;
            }
            let prompt = input.text().to_owned();
            let choices = field.composer().clone();
            if shell.update(cx, |v, cx| v.edit_home_ask(prompt, &choices, action, cx)) {
                entity.update(cx, |modal, _| modal.moved_to_context());
            }
        });
    }

    fn moved_to_context(&mut self) {
        if self.work.resumed {
            self.remove_saved();
        }
        self.work.scope = None;
    }

    fn remove_saved(&mut self) {
        self.work.pending = None;
        if let Some((window, profile)) = self.work.scope {
            LIVE.with_borrow_mut(|all| {
                if let Some(live) = all.iter_mut().find(|live| live.window == window) {
                    live.drafts.0.remove(&(self.space, profile));
                }
            });
        }
    }

    pub(super) fn pending_submission(&self, window: u64) -> Option<(u64, u64)> {
        self.work.scope.filter(|(owner, _)| *owner == window)
    }

    pub(super) fn begin_submission(&mut self, scope: Option<(u64, u64)>) {
        self.work.submitting = scope;
    }

    pub(super) fn finish_submission(&mut self, editor: &browser::shell::ask::Composer, cx: &App) {
        let Some((window, profile)) = self.work.submitting.take() else {
            return;
        };
        let key = (self.space, profile);
        LIVE.with_borrow_mut(|all| {
            let Some(live) = all.iter_mut().find(|live| live.window == window) else {
                return;
            };
            match editor.unsent_prompt(cx) {
                Some((text, caret)) if !text.trim().is_empty() => {
                    if let Some(draft) = live.drafts.0.get_mut(&key) {
                        draft.text = text.into();
                        draft.caret = caret;
                    }
                }
                _ => {
                    live.drafts.0.remove(&key);
                }
            }
        });
    }

    pub(super) fn resume_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.work.pending.take() else {
            return;
        };
        self.work.resumed = true;
        self.work.previous = None;
        self.field.update(cx, |field, cx| {
            field.set_mode(FieldMode::Ask, cx);
            field.set_composer(draft.composer(field.composer().clone()), cx);
            field.input().update(cx, |input, cx| {
                input.set_text(draft.text, draft.caret, window, cx)
            });
            window.focus(&field.input().focus_handle(cx), cx);
        });
        self.track_prompt(cx);
        cx.notify();
    }

    pub(super) fn draft_actions(
        &self,
        t: &'static Theme,
        y: f32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (owner, profile) = self.work.scope?;
        let field = self.field.read(cx);
        if self.suggested != 0 || field.composer().menu.is_some() {
            return None;
        }
        let input = field.input().read(cx);
        if !input.text().is_empty()
            && (self.work.skill.is_none()
                || field.mode() != FieldMode::Ask
                || self.private
                || input.composing())
        {
            return None;
        }
        let context = super::super::live(owner)
            .is_some_and(|(shell, ..)| shell.read(cx).has_context_draft(cx));
        if !input.text().is_empty() {
            if context {
                return None;
            }
            let skill = self.work.skill.clone()?;
            return Some(
                div()
                    .absolute()
                    .top(px(y))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .gap(px(6.))
                    .text_color(rgba(t.ink2))
                    .text_size(px(type_size::DETAIL))
                    .child(
                        div()
                            .max_w(px(280.))
                            .truncate()
                            .child(format!("Suggested skill · {}", skill.name)),
                    )
                    .child(
                        button("ask-suggested-skill", t, "Attach", Weight::Plain).on_press(
                            cx.listener(move |me, _, _, cx| {
                                me.open_context(HomeAction::Skill(skill.clone()), cx);
                            }),
                        ),
                    )
                    .into_any_element(),
            );
        }
        if self.work.pending.is_none() && !context {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(px(y))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .items_center()
                .gap(px(6.))
                .when(context, |row| {
                    row.child(
                        button("home-context", t, "Resume with context", Weight::Quiet).on_press(
                            cx.listener(move |me, _, _, cx| {
                                let Some((shell, ..)) = super::super::live(owner) else {
                                    return;
                                };
                                if me.work.scope != Some((owner, profile))
                                    || shell.read(cx).personal_profile() != Some(profile)
                                    || shell.read(cx).space() != me.space
                                    || !shell.read(cx).has_context_draft(cx)
                                {
                                    return;
                                }
                                let state = me.field.read(cx).composer().clone();
                                shell.update(cx, |v, cx| {
                                    v.edit_home_ask(String::new(), &state, HomeAction::Add, cx)
                                });
                            }),
                        ),
                    )
                })
                .when(self.work.pending.is_some(), |row| {
                    row.child(
                        button("home-draft", t, "Resume Ask draft", Weight::Quiet)
                            .on_press(cx.listener(|me, _, window, cx| me.resume_draft(window, cx))),
                    )
                    .child(
                        button("home-discard", t, "Discard", Weight::Plain).on_press(cx.listener(
                            |me, _, window, cx| {
                                me.remove_saved();
                                window.focus(&me.field.read(cx).input().focus_handle(cx), cx);
                                cx.notify();
                            },
                        )),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn load_home(&mut self, space: u64, all: Vec<AgentSummary>, cx: &mut Context<Self>) {
        self.work = Home::default();
        self.update_home(space, all, cx);
        if let Some(a) = agents::global(cx) {
            self.work.watching = Some(cx.observe(&a, move |me, _, cx| {
                if let Some(Shown::Field {
                    window, placement, ..
                }) = me.shown
                    && placement.anchor() == FieldAnchor::Center
                    && !me.private
                    && let Some((shell, ..)) = super::super::live(window)
                    && shell.read(cx).space() == space
                {
                    me.update_home(space, super::super::live_agents(space, cx), cx);
                    me.work.skill = me.suggested_skill(cx);
                    cx.notify();
                }
            }));
        }
    }
    fn update_home(&mut self, space: u64, all: Vec<AgentSummary>, cx: &App) {
        let Some(a) = agents::global(cx) else {
            return;
        };
        let a = a.read(cx);
        let mut items = Vec::new();
        let order = cx
            .try_global::<browser::woven2_settings::Ui2Prefs>()
            .map(|prefs| prefs.task_order)
            .unwrap_or_default();
        let ordered = woven_ui::agents_row::ordered(&all, order);
        for agent in ordered.into_iter().flat_map(|row| row.agents) {
            let Some(task) = a.task(&agent.id) else {
                continue;
            };
            if task.private() || !a.task_in_profile(&agent.id, space) {
                continue;
            }
            let age = task
                .ended
                .unwrap_or(task.started)
                .elapsed()
                .unwrap_or_default()
                .as_secs();
            let status = match agent.state {
                AgentState::Working => agent
                    .running
                    .map_or("Working".to_string(), |s| format!("Working for {s}s")),
                AgentState::Handoff => "Your turn".to_string(),
                AgentState::Waiting => "Waiting".to_string(),
                AgentState::Idle if age < 60 => "Just now".to_string(),
                AgentState::Idle if age < 3600 => format!("{}m ago", age / 60),
                AgentState::Idle if age < 86400 => format!("{}h ago", age / 3600),
                AgentState::Idle => format!("{}d ago", age / 86400),
            };
            let name = if agent.title.is_empty() {
                agent.name.to_string()
            } else {
                agent.title.to_string()
            };
            let caption = if agent.pinned {
                format!("Pinned · {status}")
            } else {
                status
            };
            items.push(Tile {
                target: Target::Thread(agent.id.to_string()),
                caption,
                title: name,
                preview: agent.doing.to_string(),
                attention: agent.state.needs_you() || agent.unread,
            });
        }
        if let Ok(entries) = a.library(space) {
            for e in entries
                .iter()
                .filter(|e| matches!(e.kind, Kind::Routine | Kind::Project) && !e.current.archived)
            {
                let caption = if e.kind == Kind::Routine {
                    e.current
                        .project
                        .as_deref()
                        .and_then(|id| entries.iter().find(|e| e.id == id))
                        .map_or("Review & run".to_string(), |project| {
                            format!("Routine · {}", project.current.name)
                        })
                } else {
                    let n = a
                        .tasks()
                        .filter(|task| {
                            task.labels.project.as_ref() == Some(&e.id)
                                && !task.deleted
                                && a.task_in_profile(&task.agent, space)
                        })
                        .count();
                    format!("{n} {} · New task", if n == 1 { "task" } else { "tasks" })
                };
                items.push(Tile {
                    target: Target::Item(e.pick()),
                    title: e.current.name.clone(),
                    preview: e.current.body.chars().take(350).collect(),
                    caption,
                    attention: false,
                });
            }
        }
        self.work.items = items;
        self.work.archived = a.has_archived_tasks(space);
        if !self.work.contains(self.work.group) && !self.work.empty() {
            self.work.group = [Section::Tasks, Section::Routines, Section::Projects]
                .into_iter()
                .find(|s| self.work.contains(*s))
                .unwrap_or_default();
        }
    }
    fn launch_work(&mut self, owner: bc_safe::Id, item: &Target, cx: &mut Context<Self>) {
        let Some((shell, ..)) = super::super::live(owner) else {
            return;
        };
        let space = shell.read(cx).space();
        if self.private || shell.read(cx).private() || space != self.space {
            return;
        }
        match item {
            Target::Thread(task) => {
                let task = task.clone();
                cx.defer(move |cx| {
                    if let Some((shell, ..)) = super::super::live(owner)
                        && shell.read(cx).space() == space
                        && !shell.read(cx).private()
                    {
                        _ = super::super::open_thread(owner, &task, cx);
                    }
                });
            }
            Target::Item(pick) => {
                let Some(a) = agents::global(cx) else {
                    return;
                };
                let Ok(entries) = a.read(cx).library(space) else {
                    return;
                };
                let Some(entry) = entries
                    .iter()
                    .find(|e| e.pick() == *pick && !e.current.archived)
                else {
                    return;
                };
                let (prompt, materials) = if entry.kind == Kind::Project {
                    (String::new(), vec![pick.clone()])
                } else {
                    let mut items = Vec::new();
                    if let Some(project) = &entry.current.project {
                        let Some(p) = entries.iter().find(|e| {
                            e.kind == Kind::Project && e.id == *project && !e.current.archived
                        }) else {
                            self.work.error = Some(
                                "The project for this routine was archived. Choose another in Settings.",
                            );
                            cx.notify();
                            return;
                        };
                        items.push(p.pick());
                    }
                    (entry.current.body.clone(), items)
                };
                let draft = Launch {
                    prompt,
                    items: materials,
                    document: entry.routine_memory(),
                    ..Default::default()
                };
                if !shell.update(cx, |shell, cx| shell.task_from_library(draft, cx)) {
                    self.work.error =
                        Some("Choose Resume with context to finish or discard your draft first.");
                    cx.notify();
                }
            }
        }
    }
    pub(super) fn recent_work(
        &self,
        owner: bc_safe::Id,
        t: &'static Theme,
        y: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = (self.viewport.0 - 72.).clamp(0., 820.);
        let cols = ((width / 236.).floor() as usize).clamp(1, 3);
        let group = self.work.group;
        let items = self
            .work
            .items
            .iter()
            .filter(|item| item.in_group(group))
            .collect::<Vec<_>>();
        let count = items.len();
        let limit = if self.work.all {
            count
        } else {
            count.min(cols)
        };
        let rows = items[..limit].chunks(cols).enumerate().map(|(row, items)| {
            div()
                .flex()
                .flex_none()
                .gap(px(12.))
                .children(items.iter().enumerate().map(|(col, tile)| {
                    let target = tile.target.clone();
                    let id = gpui::ElementId::from(("home-task", row * cols + col));
                    div()
                        .id(id.clone())
                        .role(gpui::Role::Button)
                        .aria_label(tile.title.clone())
                        .relative()
                        .children(woven_ui::probe::track_id(&id, tile.title.clone()))
                        .w(px((width - 12. * (cols - 1) as f32) / cols as f32))
                        .h(px(154.))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .p(px(14.))
                        .rounded(px(radius::ROW))
                        .bg(rgba(t.lift))
                        .border_1()
                        .border_color(rgba(t.hair))
                        .hover(|s| s.bg(rgba(t.fill)))
                        .text_color(rgba(t.ink2))
                        .text_size(px(text::BODY))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(type_size::CAPTION))
                                .text_color(rgba(if tile.attention { t.signal } else { t.ink3 }))
                                .child(tile.caption.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_color(rgba(t.ink))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(tile.title.clone()),
                        )
                        .child(
                            div()
                                .line_height(px(type_size::LABEL_LINE))
                                .line_clamp(4)
                                .child(tile.preview.clone()),
                        )
                        .on_click(
                            cx.listener(move |modal, _, _, cx| {
                                modal.launch_work(owner, &target, cx)
                            }),
                        )
                }))
        });
        let mut header = div()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap(px(4.))
            .text_color(rgba(t.ink2))
            .text_size(px(text::BODY));
        for (page, id, label) in [
            (Section::Tasks, "home-tasks", "Tasks"),
            (Section::Routines, "home-routines", "Routines"),
            (Section::Projects, "home-projects", "Projects"),
        ] {
            if page != Section::Tasks && !self.work.contains(page) && width < 510. {
                continue;
            }
            header = header.child(
                button(
                    id,
                    t,
                    label,
                    if group == page {
                        Weight::Quiet
                    } else {
                        Weight::Plain
                    },
                )
                .on_press(cx.listener(move |me, _, _, cx| {
                    me.work.group = page;
                    me.work.all = false;
                    me.work.error = None;
                    cx.notify();
                })),
            );
        }
        let can_expand = count > cols;
        let group_name = match group {
            Section::Tasks => "tasks",
            Section::Routines => "routines",
            Section::Projects => "projects",
        };
        let label = if self.work.all {
            "Show recent".to_string()
        } else {
            format!("All {group_name} ›")
        };
        header = header.child(div().flex_1()).when(can_expand, |el| {
            el.child(
                button("home-all-tasks", t, label, Weight::Plain).on_press(cx.listener(
                    |me, _, _, cx| {
                        me.work.all = !me.work.all;
                        cx.notify();
                    },
                )),
            )
        });
        if group == Section::Tasks && self.work.archived {
            let space = self.space;
            header = header.child(
                button("home-archive", t, "Archived tasks", Weight::Plain).on_press(cx.listener(
                    move |me, _, _, cx| {
                        let Some((shell, ..)) = super::super::live(owner) else {
                            return;
                        };
                        if me.space != space
                            || me.private
                            || shell.read(cx).personal_profile() != me.profile
                        {
                            return;
                        }
                        shell.update(cx, |v, cx| v.show_task_archive(space, cx));
                    },
                )),
            );
        } else if group != Section::Tasks {
            header = header.child(button("home-manage", t, "Manage", Weight::Plain).on_press(
                cx.listener(move |me, _, _, cx| {
                    me.hide_with(false, cx);
                    crate::settings::show_room(
                        if group == Section::Routines {
                            SettingsRoom::Routines
                        } else {
                            SettingsRoom::Projects
                        },
                        cx,
                    );
                }),
            ));
        }
        div()
            .id("home-work")
            .absolute()
            .top(px(y))
            .bottom(px(18.))
            .left(px((self.viewport.0 - width) / 2.))
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(12.))
            .overflow_y_scroll()
            .child(header)
            .children(self.work.error.map(|err| {
                div()
                    .text_color(rgba(t.ink2))
                    .text_size(px(text::BODY))
                    .child(err)
            }))
            .when(count == 0, |el| {
                el.child(
                    div()
                        .text_color(rgba(t.ink3))
                        .p(px(14.))
                        .text_size(px(text::BODY))
                        .child(if group == Section::Tasks && self.work.archived {
                            "No active tasks.".into()
                        } else {
                            format!("No {group_name} yet.")
                        }),
                )
            })
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn choice(provider: &str, id: &str) -> ModelChoice {
        ModelChoice {
            provider: provider.into(),
            id: id.into(),
            label: id.into(),
            efforts: Effort::supported(["low", "medium", "high"]),
        }
    }
    #[test]
    fn ask_draft_does_not_send_to_a_different_model_after_reconfiguration() {
        let saved = choice("studio", "small");
        let mut draft = Draft {
            text: "private question".into(),
            caret: 2,
            model: Some(saved.clone()),
            choices: Composer {
                effort: Effort::High,
                ..Default::default()
            },
        };
        let other = choice("office", "small");
        let loaded = draft.composer(ComposerState::new(
            vec![other.clone(), saved.clone()],
            Default::default(),
        ));
        assert_eq!(loaded.model(), Some(&saved));
        assert_eq!(loaded.composer.effort, Effort::High);
        for previous in [Some(saved), None] {
            draft.model = previous;
            let mut loaded =
                draft.composer(ComposerState::new(vec![other.clone()], Default::default()));
            assert_eq!(loaded.model(), None);
            assert!(field::submit(FieldMode::Ask, &draft.text, &loaded).is_none());
            loaded.composer.model = 0;
            assert!(field::submit(FieldMode::Ask, &draft.text, &loaded).is_some());
        }
    }
}
