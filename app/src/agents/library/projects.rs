use super::{
    Agents, Book, CHANGED, Context, Edit, Entry, Error, Kind, MAX_BODY, Pick, SCOPE, knowledge,
    new_id, valid_id,
};
use crate::agents::{snapshots::hidden, wall::Granted};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const UNAVAILABLE: Error = "This project or reference changed. Open the project again.";
const FOLDER: Error = "Choose a folder that is still approved and available on this device.";
const PROTECTED: Error =
    "Remove private keys, credentials and hidden characters before copying this document.";
const LIMIT: usize = 32;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ProjectFile {
    Copy {
        id: String,
        name: String,
        body: String,
    },
    Folder {
        id: String,
        root: PathBuf,
        identity: [u64; 2],
    },
}

#[derive(Clone)]
pub(crate) enum Change {
    Copy {
        name: String,
        body: String,
    },
    Folder {
        index: usize,
        version: u64,
        replace: Option<String>,
    },
    Remove(String),
}

impl ProjectFile {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Copy { id, .. } | Self::Folder { id, .. } => id,
        }
    }

    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Copy { name, .. } => name,
            Self::Folder { root, .. } => root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Folder"),
        }
    }

    fn valid(&self) -> bool {
        valid_id(self.id())
            && match self {
                Self::Copy { name, body, .. } => suitable(name, body),
                Self::Folder { root, .. } => {
                    root.is_absolute()
                        && root.file_name().is_some()
                        && root
                            .to_str()
                            .is_some_and(|s| !s.chars().any(|c| hidden(c) || c.is_control()))
                }
            }
    }
}

fn suitable(name: &str, body: &str) -> bool {
    name.len() <= 255
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.chars().any(|c| hidden(c) || c.is_control())
        && Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                ["txt", "md", "markdown"]
                    .iter()
                    .any(|allowed| ext.eq_ignore_ascii_case(allowed))
            })
        && body.len() <= MAX_BODY
        && !body.trim().is_empty()
        && !body.contains('\0')
}

pub(crate) fn check_copy(name: &str, body: &str) -> Result<(), Error> {
    if !suitable(name, body) {
        return Err("Choose a nonempty plain text or Markdown file up to 64 KB.");
    }
    if knowledge::sensitive_note(body) || knowledge::sensitive(name) || body.chars().any(hidden) {
        return Err(PROTECTED);
    }
    Ok(())
}

pub(crate) fn routines<'a>(
    entries: &'a [Entry],
    project: &'a str,
) -> impl Iterator<Item = &'a Entry> {
    entries.iter().filter(move |e| {
        e.kind == Kind::Routine
            && !e.current.archived
            && e.current.project.as_deref() == Some(project)
    })
}

impl Book {
    pub(super) fn valid_project_files(&self) -> bool {
        self.project_files.iter().all(|(id, files)| {
            let mut ids = std::collections::BTreeSet::new();
            valid_id(id)
                && files.len() <= LIMIT
                && files
                    .iter()
                    .all(|file| file.valid() && ids.insert(file.id()))
        })
    }

    fn project(&self, pick: &Pick) -> Result<&Entry, Error> {
        let entry = self.check(pick)?;
        if pick.kind != Kind::Project || entry.current.archived {
            return Err(UNAVAILABLE);
        }
        Ok(entry)
    }

    pub(super) fn attach(&mut self, project: Pick, routine: Pick) -> Result<Option<Pick>, Error> {
        self.project(&project)?;
        let current = &self.check(&routine)?.current;
        if routine.kind != Kind::Routine || current.archived || current.project.is_some() {
            return Err(CHANGED);
        }
        self.edit(Edit::Save {
            original: Some(routine),
            kind: Kind::Routine,
            name: current.name.clone(),
            body: current.body.clone(),
            project: Some(project.id.clone()),
            memory: current.memory.clone(),
        })?;
        Ok(Some(project))
    }

    fn change_files(
        &mut self,
        project: &Pick,
        change: Change,
        folder: Option<&Granted>,
    ) -> Result<(), Error> {
        self.project(project)?;
        let files = self.project_files.entry(project.id.clone()).or_default();
        let (file, replace) = match change {
            Change::Remove(id) => {
                let at = files.iter().position(|f| f.id() == id).ok_or(UNAVAILABLE)?;
                files.remove(at);
                if files.is_empty() {
                    self.project_files.remove(&project.id);
                }
                return Ok(());
            }
            Change::Copy { name, body } => {
                check_copy(&name, &body)?;
                if files.iter().any(|f|matches!(f,ProjectFile::Copy{name:n,..} if n.to_lowercase()==name.to_lowercase())) {
                    return Err("There’s already a copy with this name. Remove it first or rename the source file.");
                }
                (
                    ProjectFile::Copy {
                        id: new_id()?,
                        name,
                        body,
                    },
                    None,
                )
            }
            Change::Folder { replace, .. } => {
                let folder = folder.ok_or(FOLDER)?;
                if files.iter().any(|f| {
                    Some(f.id()) != replace.as_deref()
                        && matches!(f,ProjectFile::Folder{root,..} if root==folder.root())
                }) {
                    return Err("This folder is already linked.");
                }
                (
                    ProjectFile::Folder {
                        id: new_id()?,
                        root: folder.root().to_owned(),
                        identity: folder.file_id(),
                    },
                    replace,
                )
            }
        };
        if !file.valid() {
            return Err(UNAVAILABLE);
        }
        if let Some(id) = replace {
            let previous = files
                .iter_mut()
                .find(|f| matches!(f,ProjectFile::Folder{id:old,..} if old==&id))
                .ok_or(UNAVAILABLE)?;
            *previous = file;
        } else {
            if files.len() >= LIMIT {
                return Err("Remove a project reference before adding another.");
            }
            files.push(file);
        }
        Ok(())
    }
}

impl Agents {
    pub(crate) fn project_files(
        &self,
        space: u64,
        project: &Pick,
    ) -> Result<&[ProjectFile], Error> {
        let owner = self.library_profile(space)?;
        let book = self
            .library
            .data()?
            .profiles
            .get(&owner)
            .ok_or(UNAVAILABLE)?;
        if project.kind != Kind::Project {
            return Err(UNAVAILABLE);
        }
        book.check(project)?;
        Ok(book
            .project_files
            .get(&project.id)
            .map_or(&[], Vec::as_slice))
    }

    pub(crate) fn edit_project_files(
        &mut self,
        space: u64,
        owner: &str,
        project: &Pick,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner {
            return Err(SCOPE);
        }
        let mut selected = None;
        if let Change::Folder { index, version, .. } = &change {
            if *version != self.folders_version() {
                return Err(FOLDER);
            }
            let folder = self.approved_folders().nth(*index).ok_or(FOLDER)?;
            if self.inspect_folder(folder.root()).as_ref() != Some(folder) {
                return Err(FOLDER);
            }
            selected = Some(folder.clone());
        }
        self.library.apply(|data| {
            data.profiles
                .get_mut(owner)
                .ok_or(UNAVAILABLE)?
                .change_files(project, change, selected.as_ref())
        })?;
        cx.notify();
        Ok(())
    }

    pub(crate) fn project_for_task(&self, space: u64, agent: &str) -> Option<Pick> {
        let task = self.task(agent)?;
        if task.private()
            || task.temporary
            || task.labels.restricted
            || task.deleted
            || task.dismissed
            || task.session.is_some()
            || !self.task_in_profile(agent, space)
        {
            return None;
        }
        let id = task.labels.project.as_deref()?;
        self.library(space)
            .ok()?
            .iter()
            .find(|e| e.id == id && e.kind == Kind::Project && !e.current.archived)
            .map(Entry::pick)
    }

    pub(crate) fn project_peers(&self, space: u64, from: &str, to: &str, project: &Pick) -> bool {
        from != to
            && self.project_for_task(space, from).as_ref() == Some(project)
            && self.project_for_task(space, to).as_ref() == Some(project)
    }

    pub(crate) fn record_project_reference(
        &mut self,
        agent: &str,
        task: bool,
        cx: &mut Context<Self>,
    ) {
        let action = if task {
            "Shared a project task excerpt"
        } else {
            "Shared a project file copy"
        };
        self.note(agent, 0, action, "", "");
        cx.notify();
    }
}
