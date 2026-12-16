use std::path::PathBuf;

use gpui::Context;

use crate::agents::Agents;
use crate::agents::access::ACCESS_ACTION;
use crate::agents::files::{self, At, Decision, Names, Op, Picked, shown_name};
use crate::agents::lines::Happened;
use crate::agents::tier::Tier;
use crate::agents::wall::Granted;

pub fn added_logged(added: &Names) -> String {
    match (&added.folder, added.files.len()) {
        (Some(_), _) => "You added a folder".into(),
        (None, 1) => "You added a file".into(),
        (None, files) => format!("You added {files} files"),
    }
}

pub fn added_told(paths: &[PathBuf], edits: bool) -> String {
    let right = match edits {
        true => "you can read and edit it.",
        false => "you can read it, not edit it.",
    };
    let told = |path: &PathBuf| {
        format!(
            "The user added \"{}\" to this thread. From this message on, {right}",
            path.display()
        )
    };
    paths.iter().map(told).collect::<Vec<_>>().join(" ")
}

pub fn removed_logged(files: usize) -> String {
    match files {
        1 => "You removed a file".into(),
        files => format!("You removed {files} files"),
    }
}

pub fn removed_told(paths: &[PathBuf]) -> String {
    let told = |path: &PathBuf| {
        format!(
            "The user removed \"{}\" from this thread. You can no longer read it.",
            path.display()
        )
    };
    paths.iter().map(told).collect::<Vec<_>>().join(" ")
}

impl Agents {
    pub(in crate::agents) fn adds_files(&self, task: &super::Task) -> bool {
        task.holds_files() && self.files_available()
    }

    pub(super) fn add_files(&mut self, agent: &str, picked: Picked, cx: &mut Context<Self>) {
        let Some(task) = self.task(agent) else { return };
        if !self.adds_files(task) || task.copying {
            return;
        }
        if let Some(folder) = picked.folder {
            match self.not_given(&folder) {
                Some(why) => log!("browser: task {agent} folder not added: {why:?}"),
                None => self.add_folder_to(agent, folder, cx),
            }
        }
        if !picked.files.is_empty() {
            let into = self.attached_dir(agent);
            let names: Vec<String> = picked.files.iter().map(|file| shown_name(file)).collect();
            let files = picked.files;
            let copy = (cx.background_executor())
                .spawn(async move { files::copy_attached(&files, &into).ok() });
            let agent = agent.to_string();
            cx.spawn(async move |agents, cx| {
                let copies = copy.await;
                _ = agents.update(cx, |agents, cx| agents.copied(&agent, names, copies, cx));
            })
            .detach();
        }
        cx.notify();
    }

    fn add_folder_to(&mut self, agent: &str, folder: Granted, cx: &mut Context<Self>) {
        if self
            .task(agent)
            .is_some_and(|task| task.files.folder.is_some())
        {
            self.revoke_folder(agent, cx);
        }
        let Some(task) = self.task(agent) else { return };
        let told = added_told(
            &[folder.root().to_path_buf()],
            self.edits(task.tier, &folder),
        );
        let name = shown_name(folder.root());
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        task.files.folder = Some(folder);
        task.names.folder = Some(name.clone());
        let added = Names {
            folder: Some(name),
            files: Vec::new(),
        };
        self.said_added(agent, added, told);
    }

    fn edits(&self, tier: Tier, folder: &Granted) -> bool {
        let row = self.folder_row(folder);
        files::decide(tier, At::Folder(row), Op::Change, false) == Decision::Allow
    }

    fn copied(
        &mut self,
        agent: &str,
        names: Vec<String>,
        copies: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        let Some(copies) = copies else {
            log!("browser: task {agent} couldn't copy {} files", names.len());
            if self.task(agent).is_some_and(|task| task.holds_files()) {
                self.place_in(agent, Happened::NotCopiedHere { files: names });
                cx.notify();
            }
            return;
        };
        let into = self.attached_dir(agent);
        let Some(task) = self.task_mut(agent).filter(|task| task.holds_files()) else {
            for copy in &copies {
                _ = std::fs::remove_file(copy);
            }
            _ = std::fs::remove_dir(&into);
            return;
        };
        task.files.attached = Some(into);
        task.names.files.extend(names.iter().cloned());
        task.copies.extend(copies.iter().cloned());
        let added = Names {
            folder: None,
            files: names,
        };
        self.said_added(agent, added, added_told(&copies, false));
        cx.notify();
    }

    fn said_added(&mut self, agent: &str, added: Names, told: String) {
        let logged = added_logged(&added);
        self.place_in(agent, Happened::Added { added });
        self.note_on(agent, 0, ACCESS_ACTION, "", &logged, "");
        let Some(task) = self.task_mut(agent) else {
            return;
        };
        task.told = Some(match task.told.take() {
            Some(before) => format!("{before}\n\n{told}"),
            None => told,
        });
        task.reach_changed = true;
        task.file_version += 1;
        log!("browser: task {agent} {}", logged.to_lowercase());
    }

    pub(super) fn remove_file(&mut self, agent: &str, at: usize, cx: &mut Context<Self>) {
        let Some(task) = self.task_mut(agent).filter(|task| task.holds_files()) else {
            return;
        };
        if at >= task.copies.len() || at >= task.names.files.len() {
            return;
        }
        let copy = task.copies.remove(at);
        let name = task.names.files.remove(at);
        _ = std::fs::remove_file(&copy);
        if task.copies.is_empty()
            && let Some(into) = task.files.attached.take()
        {
            _ = std::fs::remove_dir_all(into);
        }
        task.reach_changed = true;
        task.file_version += 1;
        let told = removed_told(&[copy]);
        task.told = Some(match task.told.take() {
            Some(before) => format!("{before}\n\n{told}"),
            None => told,
        });
        log!(
            "browser: task {agent} file removed, {} left",
            task.copies.len()
        );
        self.place_removed(agent, name);
        self.note_on(agent, 0, ACCESS_ACTION, "", &removed_logged(1), "");
        cx.notify();
    }
}
