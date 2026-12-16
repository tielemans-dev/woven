use super::*;
use crate::{
    agents::library::projects::{ProjectFile, check_copy},
    woven2_settings::panels::{line, note, title},
};
use std::sync::Arc;
use woven_ui::{
    button::{Weight, button},
    tokens::Theme,
};

const STALE: &str =
    "The project, source or destination changed. Remove this attachment and choose it again.";
const TOO_LONG: &str =
    "This task is over 64 KB. Choose a smaller excerpt in the conversation instead.";

#[derive(Clone, PartialEq, Eq)]
enum Source {
    File(String),
    Task(String),
}

#[derive(Clone)]
pub(super) struct Choice {
    project: Pick,
    destination: Option<String>,
    source: Source,
    label: String,
}

#[derive(Clone)]
pub(super) struct Selected {
    choice: Choice,
    pub(super) text: Arc<str>,
}

impl Selected {
    pub(super) fn label(&self) -> &str {
        &self.choice.label
    }
    pub(super) fn task(&self) -> bool {
        matches!(self.choice.source, Source::Task(_))
    }
    pub(super) fn validate(&self, composer: &Composer, cx: &App) -> Result<(), &'static str> {
        let current = composer.project_text(&self.choice, cx)?;
        if current != self.text.as_ref() {
            return Err(STALE);
        }
        Ok(())
    }
}

impl Composer {
    pub(super) fn selected_project(&self, cx: &App) -> Option<Pick> {
        if self.private() {
            return None;
        }
        let space = self.space(cx)?;
        let entity = agents::global(cx)?;
        let agents = entity.read(cx);
        if let Some(id) = &self.agent {
            return agents.project_for_task(space, id);
        }
        let pick = self
            .materials
            .iter()
            .find(|p| p.kind == Material::Project)?;
        agents.material(space, pick).ok()?;
        Some(pick.clone())
    }

    pub(super) fn project_choices(&self, cx: &App) -> Vec<Choice> {
        let (Some(project), Some(space), Some(entity)) = (
            self.selected_project(cx),
            self.space(cx),
            agents::global(cx),
        ) else {
            return vec![];
        };
        let agents = entity.read(cx);
        let mut choices = Vec::new();
        let mut offer = |source, label| {
            if !self
                .attached
                .iter()
                .any(|a| matches!(&a.source,Attachment::Project(item) if item.choice.source==source))
            {
                choices.push(Choice {
                    project: project.clone(),
                    destination: self.agent.clone(),
                    source,
                    label,
                });
            }
        };
        for file in agents.project_files(space, &project).unwrap_or_default() {
            if let ProjectFile::Copy { id, name, .. } = file {
                offer(Source::File(id.clone()), format!("Copy · {name}"));
            }
        }
        if let Some(from) = &self.agent {
            for task in agents.tasks().filter(|task| {
                task.labels.project.as_ref() == Some(&project.id)
                    && agents.project_peers(space, from, &task.agent, &project)
            }) {
                offer(
                    Source::Task(task.agent.clone()),
                    format!("Task · {}", snapshot::redact(&task.shown_title()).trim()),
                );
            }
        }
        choices
    }

    fn project_text(&self, choice: &Choice, cx: &App) -> Result<String, &'static str> {
        let entity = agents::global(cx).ok_or(STALE)?;
        let agents = entity.read(cx);
        let space = self.space(cx).ok_or(STALE)?;
        if self.agent != choice.destination
            || self.selected_project(cx).as_ref() != Some(&choice.project)
        {
            return Err(STALE);
        }
        match &choice.source {
            Source::File(id) => {
                let files = agents.project_files(space, &choice.project)?;
                let Some(ProjectFile::Copy { name, body, .. }) =
                    files.iter().find(|f| f.id() == id)
                else {
                    return Err(STALE);
                };
                check_copy(name, body)?;
                Ok(body.clone())
            }
            Source::Task(id) => {
                let from = self.agent.as_deref().ok_or(STALE)?;
                if !agents.project_peers(space, from, id, &choice.project) {
                    return Err(STALE);
                }
                let conversation = agents.conversation(id, cx).ok_or(STALE)?;
                let text = snapshot::text(&conversation)?;
                if text.len() > 64 * 1024 {
                    return Err(TOO_LONG);
                }
                Ok(text)
            }
        }
    }

    pub(super) fn select_project_text(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if self.sending || !self.active || self.menu != Some(Menu::Project) {
            return;
        }
        match self.project_text(&choice, cx) {
            Ok(text) => {
                let at = self.attached.len();
                self.add_files(
                    vec![Attachment::Project(Selected {
                        choice,
                        text: text.into(),
                    })],
                    0,
                    cx,
                );
                if self.attached.len() > at {
                    self.preview(at, cx);
                }
            }
            Err(error) => {
                self.notice = Some(error.into());
                self.menu = None;
                cx.notify();
            }
        }
    }

    pub(super) fn project_menu(&self, t: &'static Theme, cx: &Context<Self>) -> AnyElement {
        let choices = self.project_choices(cx);
        let name = self
            .selected_project(cx)
            .map_or_else(|| "Project unavailable".to_string(), |p| p.name);
        let mut list=div().flex().flex_none().flex_col().gap(px(6.)).child(line().child(title(name))
            .child(button("ask-project-close",t,"Done",Weight::Plain).on_press(cx.listener(|me,_,_,cx|me.toggle(Menu::Project,cx)))))
            .child(note(t,if choices.is_empty(){"No more copies or eligible tasks here. Open a saved project task to link another conversation."}else{"Review a copy or a redacted task excerpt. Only this selection can be sent. Future messages stay separate."}));
        for (i, choice) in choices.into_iter().enumerate() {
            list = list.child(
                line()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(choice.label.clone()),
                    )
                    .child(
                        button(
                            ("ask-project-pick", i),
                            t,
                            "Preview",
                            if self.highlighted == i {
                                Weight::Quiet
                            } else {
                                Weight::Plain
                            },
                        )
                        .on_press(cx.listener(move |me, _, _, cx| {
                            me.select_project_text(choice.clone(), cx)
                        })),
                    ),
            );
        }
        list.into_any_element()
    }
}
