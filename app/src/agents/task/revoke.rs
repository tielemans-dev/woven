use gpui::{Context, SharedString};

use crate::agents::Agents;
use crate::agents::access::ACCESS_ACTION;
use crate::agents::files::Given;
use crate::agents::lines::Happened;

pub(in crate::agents) fn revoked_told(by_user: bool, attached: bool) -> String {
    let who = match by_user {
        true => "The user revoked this task's folder.",
        false => concat!(env!("PRODUCT_NAME"), " revoked this task's folder."),
    };
    let mut told = format!(
        "{who} You can no longer read or change anything in it. Don't try to reach it another \
         way: carry on with the rest, and say what you couldn't finish. Only the user can give a \
         task a folder."
    );
    if attached {
        told.push_str(" The files attached to this task are still there.");
    }
    told
}

pub const REVOKED_LOGGED: &str = "You revoked its folder";

#[derive(Clone, PartialEq)]
pub struct FolderInUse {
    pub agent: SharedString,
    pub task: SharedString,
    pub folder: SharedString,
}

impl std::fmt::Debug for FolderInUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderInUse")
            .field("agent", &self.agent)
            .finish()
    }
}

impl Agents {
    pub(in crate::agents) fn disconnect_program(
        &mut self,
        cli: crate::agents::runner::Cli,
        cx: &mut Context<Self>,
    ) {
        self.detach_tasks(
            |road| matches!(road, super::Road::Program(which) if *which == cli),
            cx,
        );
    }

    pub(in crate::agents) fn disconnect_account(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tasks.personal.stop_outputs(Some(id));
        self.detach_tasks(
            |road| matches!(road, super::Road::Loop { account, .. } if account == id),
            cx,
        );
    }

    fn detach_tasks(&mut self, matches: impl Fn(&super::Road) -> bool, cx: &mut Context<Self>) {
        let ids = self
            .tasks
            .tasks
            .iter()
            .filter(|task| task.session.is_none() && task.road.as_ref().is_some_and(&matches))
            .map(|task| task.agent.clone())
            .collect::<Vec<_>>();
        for id in ids {
            self.stop_task(&id, cx);
            self.end_folder_access(&id, cx);
            self.cancel_agent_reviews(&id, cx);
            self.grants.remove(&id);
            self.end_outgrown_run(&id, cx);
            if let Some(task) = self.task_mut(&id) {
                task.token = crate::agents::random_token();
                task.file_version += 1;
            }
            self.require_explicit_return(&id);
            if let Some((server, _)) = &self.server {
                server.disconnect(&id);
            }
            if self.live.remove(&id) {
                self.browser.disconnected(&id, cx);
            }
        }
        self.tokens_changed();
    }

    pub fn folders_in_use(&self) -> Vec<FolderInUse> {
        (self.tasks.tasks.iter().rev())
            .filter(|task| {
                task.folder_session.is_some() || (task.holds_files() && task.files.folder.is_some())
            })
            .filter_map(|task| {
                Some(FolderInUse {
                    agent: task.agent.clone().into(),
                    task: task.title.clone(),
                    folder: task
                        .folder_session
                        .as_ref()
                        .map(|session| crate::agents::files::shown_name(session.path()))
                        .or_else(|| task.names.folder.clone())?
                        .into(),
                })
            })
            .collect()
    }

    pub fn revoke_folder(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.detach_folder(agent, true, cx);
    }

    pub(in crate::agents) fn end_folder_access(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.detach_folder(agent, false, cx);
    }

    fn detach_folder(&mut self, agent: &str, requested: bool, cx: &mut Context<Self>) {
        self.close_folder_session(agent, cx);
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        let Some(folder) = task.files.folder.take() else {
            return;
        };
        task.file_version += 1;
        task.reach_changed = true;
        let (runs, attached) = (task.running_cli(), task.files.attached.is_some());
        let files = Given {
            folder: Some(folder),
            attached: None,
        };
        self.place_in(agent, Happened::Revoked { files });
        let event = if requested {
            REVOKED_LOGGED
        } else {
            "Folder access ended"
        };
        self.note_on(agent, 0, ACCESS_ACTION, "", event, "");
        if !requested {
            cx.notify();
            return;
        }
        if runs {
            self.tell_task(agent, revoked_told(true, attached), false, cx);
        } else if let Some(task) = self.task_mut(agent) {
            task.told = Some(revoked_told(true, attached));
        }
        cx.notify();
    }
}
