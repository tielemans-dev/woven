pub(crate) mod scoped;
use std::path::Path;
use std::time::SystemTime;

use gpui::{Context, SharedString};
use serde_json::{Value, json};

use super::files::{self, Listed, Never, Row};
use super::wall::Granted;
use super::{Activity, Agents, LOG_LENGTH, entry_id};

pub const AGENT: &str = "folders";
pub const ADDED: &str = "folder_added";
pub const REMOVED: &str = "folder_removed";
pub const CAN_VIEW: &str = "Can view";
pub const CAN_EDIT: &str = "Can edit";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folder {
    Thread,
    Added(SharedString),
}

#[derive(Clone, Default)]
pub struct Folders {
    view: Vec<Granted>,
    edit: Vec<Granted>,
    version: u64,
}

impl Folders {
    fn row(&self, row: Row) -> &Vec<Granted> {
        match row {
            Row::Read => &self.view,
            Row::Change => &self.edit,
        }
    }

    fn row_mut(&mut self, row: Row) -> &mut Vec<Granted> {
        match row {
            Row::Read => &mut self.view,
            Row::Change => &mut self.edit,
        }
    }

    pub fn shown(&self, row: Row) -> Vec<Folder> {
        let thread = (row == Row::Change).then_some(Folder::Thread);
        let added = (self.row(row).iter()).map(|folder| Folder::Added(name_of(folder)));
        thread.into_iter().chain(added).collect()
    }

    fn add(&mut self, row: Row, folder: Granted) -> bool {
        if self.row(row).contains(&folder) {
            return false;
        }
        let other = match row {
            Row::Read => Row::Change,
            Row::Change => Row::Read,
        };
        self.row_mut(other)
            .retain(|each| each.root() != folder.root());
        let here = self.row_mut(row);
        match here.iter().position(|each| each.root() == folder.root()) {
            Some(at) => here[at] = folder,
            None => here.push(folder),
        }
        self.version += 1;
        true
    }

    fn remove(&mut self, row: Row, index: usize) -> Option<Granted> {
        let index = match row {
            Row::Change => index.checked_sub(1)?,
            Row::Read => index,
        };
        let added = self.row_mut(row);
        let removed = (index < added.len()).then(|| added.remove(index))?;
        self.version += 1;
        Some(removed)
    }

    pub fn listed(&self) -> Vec<Listed> {
        let view = (self.view.iter()).map(|folder| Listed::of(folder, Row::Read));
        let edit = (self.edit.iter()).map(|folder| Listed::of(folder, Row::Change));
        view.chain(edit).collect()
    }

    pub(super) fn saved(&self) -> Value {
        let paths = |row: &Vec<Granted>| -> Vec<String> {
            (row.iter())
                .map(|folder| folder.root().to_string_lossy().into_owned())
                .collect()
        };
        let ids: serde_json::Map<String, Value> = self
            .view
            .iter()
            .chain(&self.edit)
            .map(|folder| {
                (
                    folder.root().to_string_lossy().into_owned(),
                    json!(folder.file_id()),
                )
            })
            .collect();
        json!({ "view": paths(&self.view), "edit": paths(&self.edit), "ids": ids })
    }

    pub(super) fn read(saved: Option<&Value>, never: &Never) -> Folders {
        let mut folders = Folders::default();
        let ids = saved.and_then(|s| s.get("ids"));
        for row in [Row::Change, Row::Read] {
            let key = match row {
                Row::Read => "view",
                Row::Change => "edit",
            };
            let paths = (saved.and_then(|saved| saved.get(key)))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str);
            for path in paths {
                match files::grant(Path::new(path), never) {
                    Some(folder)
                        if folder.root() == Path::new(path)
                            && ids.is_none_or(|ids| {
                                ids.get(path) == Some(&json!(folder.file_id()))
                            }) =>
                    {
                        folders.add(row, folder);
                    }
                    _ => crate::log!("browser: agents folders left one out"),
                }
            }
        }
        folders
    }
}

fn name_of(folder: &Granted) -> SharedString {
    files::shown_name(folder.root()).into()
}

fn row_name(row: Row) -> &'static str {
    match row {
        Row::Read => CAN_VIEW,
        Row::Change => CAN_EDIT,
    }
}

impl Agents {
    pub fn folders(&self, row: Row) -> Vec<Folder> {
        self.folders.shown(row)
    }

    pub(crate) fn approved_folders(&self) -> impl Iterator<Item = &Granted> {
        self.folders.view.iter().chain(&self.folders.edit)
    }

    pub fn listed_folders(&self) -> Vec<Listed> {
        self.folders.listed()
    }

    pub fn folders_version(&self) -> u64 {
        self.folders.version
    }

    pub fn inspect_folder(&self, picked: &Path) -> Option<Granted> {
        if !picked.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let folder = files::grant(picked, &Never::here(Some(self.tasks_dir())))?;
        let path = folder.root().to_str()?;
        if path
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        {
            return None;
        }
        Some(folder)
    }

    pub fn grant_folder(
        &mut self,
        row: Row,
        picked: &Granted,
        version: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        if version != self.folders.version
            || self.inspect_folder(picked.root()).as_ref() != Some(picked)
        {
            return false;
        }
        self.store_folder(row, picked.clone(), cx)
    }

    pub(super) fn folder_row(&self, folder: &Granted) -> Row {
        let never = Never::here(Some(self.tasks_dir()));
        match never.at(folder.root(), &self.listed_folders(), None) {
            files::At::Folder(row) => row,
            _ => Row::Change,
        }
    }

    fn folder_changed(&mut self, folder: &Granted, removed: bool, cx: &mut Context<Self>) {
        let never = Never::here(Some(self.tasks_dir()));
        let overlap = |picked: &Granted| {
            never.within(picked.root(), folder.root()) || never.within(folder.root(), picked.root())
        };
        let sessions: Vec<String> = self
            .tasks
            .tasks
            .iter()
            .filter(|t| {
                t.folder_session
                    .as_ref()
                    .is_some_and(|s| overlap(&s.folder))
            })
            .map(|t| t.agent.clone())
            .collect();
        for agent in sessions {
            self.close_folder_session(&agent, cx);
        }
        let affected: Vec<String> = self
            .tasks
            .tasks
            .iter()
            .filter(|t| t.holds_files() && t.files.folder.as_ref().is_some_and(overlap))
            .map(|t| t.agent.clone())
            .collect();
        for agent in affected {
            if removed {
                self.revoke_folder(&agent, cx);
                continue;
            }
            let Some(task) = self.task_mut(&agent) else {
                continue;
            };
            task.file_version += 1;
            task.reach_changed = true;
            let told = "The user changed folder permissions. Check current access before working with files.";
            if task.running_cli() {
                self.tell_task(&agent, told.into(), false, cx);
            } else {
                task.told = Some(told.into());
            }
        }
        #[cfg(test)]
        if removed && self.tasks.files.folder.as_ref().is_some_and(overlap) {
            self.tasks.files.folder = None;
        }
    }

    pub fn add_folder(&mut self, row: Row, picked: &Path, cx: &mut Context<Self>) -> bool {
        let Some(folder) = self.inspect_folder(picked) else {
            crate::log!("browser: agents folders refused one for {}", row_name(row));
            return false;
        };
        self.store_folder(row, folder, cx)
    }

    fn store_folder(&mut self, row: Row, folder: Granted, cx: &mut Context<Self>) -> bool {
        let name = name_of(&folder);
        if self.folders.add(row, folder.clone()) {
            self.folder_changed(&folder, false, cx);
            self.note_folders(ADDED, row, &name);
            self.save();
            cx.notify();
        }
        true
    }

    pub fn remove_folder(&mut self, row: Row, index: usize, cx: &mut Context<Self>) {
        let Some(folder) = self.folders.remove(row, index) else {
            return;
        };
        self.folder_changed(&folder, true, cx);
        self.note_folders(REMOVED, row, &name_of(&folder));
        self.save();
        cx.notify();
    }

    fn note_folders(&mut self, action: &str, row: Row, name: &str) {
        let target = format!("{}: {name}", row_name(row));
        crate::log!("browser: agents {action} to {}", row_name(row));
        let entry = Activity {
            at: SystemTime::now(),
            agent: AGENT.into(),
            connection: 0,
            action: SharedString::from(action.to_string()),
            site: SharedString::default(),
            target: target.into(),
            refused: SharedString::default(),
            steps: Vec::new(),
            by: SharedString::default(),
            id: entry_id(),
            url: SharedString::default(),
            sent: Vec::new(),
            said: SharedString::default(),
            tier: SharedString::default(),
            notes: SharedString::default(),
            strand: SharedString::default(),
            opened_in: None,
            command_profile: None,
            call: 0,
            failed: None,
        };
        if self.log.len() >= LOG_LENGTH {
            self.log.remove(0);
        }
        self.log.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn folder(name: &str) -> (PathBuf, Granted) {
        let base = files::test_folders().join(format!("folders-{}", std::process::id()));
        let root = base.join(name);
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        (root.clone(), Granted::at_for_test(root))
    }

    fn rows(folders: &Folders) -> Vec<(PathBuf, Row)> {
        (folders.listed().iter())
            .map(|listed| (listed.root().to_path_buf(), listed.row))
            .collect()
    }

    #[test]
    fn a_folder_lowered_to_can_view_is_no_longer_editable() {
        let (root, trip) = folder("lowered");
        let mut folders = Folders::default();
        assert!(folders.add(Row::Change, trip.clone()));
        assert!(folders.add(Row::Read, trip.clone()));
        assert_eq!(rows(&folders), [(root.clone(), Row::Read)]);
        assert!(!folders.add(Row::Read, trip.clone()), "already there");
        assert!(folders.add(Row::Change, trip));
        assert_eq!(rows(&folders), [(root, Row::Change)]);
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_folder_moved_to_can_view_leaves_no_edit_row_behind() {
        let (root, before) = folder("replaced");
        let mut folders = Folders::default();
        folders.add(Row::Change, before.clone());
        std::fs::rename(&root, root.with_file_name("replaced-original")).unwrap();
        std::fs::create_dir(&root).unwrap();
        let after = Granted::at_for_test(root.clone());
        assert_ne!(before, after, "a new folder at the same path");
        assert!(folders.add(Row::Read, after.clone()));
        assert_eq!(rows(&folders), [(root.clone(), Row::Read)]);
        assert!(folders.add(Row::Read, before));
        assert_eq!(rows(&folders), [(root, Row::Read)], "re-picked in place");
    }

    #[test]
    fn a_folder_saved_in_both_rows_comes_back_as_can_view() {
        let (root, _) = folder("both");
        let path = root.to_string_lossy().into_owned();
        let saved = json!({ "view": [path], "edit": [path] });
        let folders = Folders::read(Some(&saved), &Never::here(None));
        assert_eq!(rows(&folders), [(root, Row::Read)]);
    }

    #[cfg(unix)]
    #[test]
    fn a_replacement_at_the_same_path_is_not_restored_after_restart() {
        let (root, first) = folder("swapped");
        let mut folders = Folders::default();
        folders.add(Row::Change, first);
        let saved = folders.saved();
        let never = Never::here(None);
        assert_eq!(
            Folders::read(Some(&saved), &never).listed(),
            folders.listed()
        );
        std::fs::rename(&root, root.with_file_name("original")).unwrap();
        std::fs::create_dir(&root).unwrap();
        assert!(Folders::read(Some(&saved), &never).listed().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_folder_now_a_link_is_left_out() {
        let (target, _) = folder("link-target");
        let link = target.with_file_name("link-saved");
        _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let saved = json!({ "edit": [link.to_string_lossy()] });
        let read = |saved| Folders::read(Some(&saved), &Never::here(None)).listed();
        assert!(read(saved).is_empty());
        assert_eq!(read(json!({ "edit": [target.to_string_lossy()] })).len(), 1);
    }
}
