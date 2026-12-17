pub mod consolidation;
pub mod knowledge;
pub(crate) mod outputs;
pub(crate) mod projects;
pub mod routines;
pub mod skills;
pub mod transfer;
use super::{Agents, clients, notes};
use gpui::Context;
use serde::{Deserialize, Serialize};
use skills::Activation;
use std::{
    cell::OnceCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
};

type Error = &'static str;
const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_BODY: usize = 64 * 1024;
const HISTORY: usize = 10;
pub const BRIEF: [&str; 2] = ["MEMORY.md", "USER.md"];
const PRIVATE: Error =
    "This note may include a password, sign-in code, key or payment detail. Remove it first.";
const BRIEF_MAX: usize = 4096;
const DISABLED: Error = "Memories in Ask are off for this profile.";
fn briefing(name: &str) -> bool {
    BRIEF.iter().any(|label| name.eq_ignore_ascii_case(label))
}
fn safe_note(name: &str, text: &str) -> Result<(), Error> {
    if knowledge::sensitive_note(&format!("{name}\n{text}")) {
        return Err(PRIVATE);
    }
    if briefing(name) && text.len() > BRIEF_MAX {
        return Err("Keep each briefing note under 4 KB. Use a separate note for details.");
    }
    Ok(())
}
const UNREADABLE: Error = "This library could not be read. Its file has been left untouched.";
const CHANGED: Error = "This item changed. Reopen it and check the latest version.";
const SCOPE: Error = "Open a regular window for this profile to use your library.";
const SAVE: Error = "Couldn’t save the library. Your changes are still in the editor.";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Memory,
    Skill,
    Project,
    Routine,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Memory => "Memory",
            Self::Skill => "Skill",
            Self::Project => "Project",
            Self::Routine => "Routine",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub number: u64,
    pub name: String,
    pub body: String,
    pub time: i64,
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Activation::is_default")]
    pub skill: Activation,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub memory: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub current: Revision,
    pub history: Vec<Revision>,
}
impl Entry {
    pub fn routine_memory(&self) -> Option<(String, String)> {
        (self.kind == Kind::Routine && !self.current.archived && !self.current.memory.is_empty())
            .then(|| ("Routine memory".to_owned(), self.current.memory.clone()))
    }
    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| {
            let part = word.to_lowercase();
            self.current.name.to_lowercase().contains(&part)
                || self.current.body.to_lowercase().contains(&part)
        })
    }
    pub fn pick(&self) -> Pick {
        Pick {
            kind: self.kind,
            name: self.current.name.clone(),
            id: self.id.clone(),
            version: self.current.number,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    pub kind: Kind,
    pub id: String,
    pub version: u64,
    pub name: String,
}
impl Pick {
    pub fn label(&self) -> String {
        format!("{} · {}", self.kind.name(), self.name)
    }
}

pub enum Edit {
    SaveSkill {
        original: Option<Pick>,
        name: String,
        body: String,
        skill: Activation,
    },
    UseSkill(Pick, bool),
    Save {
        original: Option<Pick>,
        kind: Kind,
        name: String,
        body: String,
        project: Option<String>,
        memory: String,
    },
    Attach(Pick, Pick),
    Detach(Pick, Pick),
    Archive(Pick, bool),
    Restore(Pick, u64),
    Remove(Pick),
    ForgetHistory(Pick),
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    hidden_skills: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    memories_off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consolidate: Option<consolidation::Plan>,
    items: Vec<Entry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    reviewed: BTreeMap<String, transfer::Resolution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    links: Vec<knowledge::Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    stores: Vec<knowledge::stores::Store>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outputs: Vec<outputs::Record>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    snapshots: Vec<super::snapshots::Record>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    schedules: BTreeMap<String, routines::Schedule>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    project_files: BTreeMap<String, Vec<projects::ProjectFile>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    version: u32,
    profiles: BTreeMap<String, Book>,
}

pub(super) struct Library {
    path: Option<PathBuf>,
    pub(super) sharing: std::collections::BTreeSet<String>,
    pub(super) share_generation: u64,
    timer: Option<gpui::Task<()>>,
    running: BTreeMap<String, routines::Running>,
    drafts: BTreeMap<String, consolidation::Draft>,
    indexes: BTreeMap<(String, String), knowledge::Live>,
    sessions: BTreeMap<(String, String), knowledge::stores::Session>,
    data: OnceCell<Result<Data, Error>>,
}
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn new_id() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| SAVE)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 96
        && !name.chars().any(|c| c.is_control())
        && name
            .split('/')
            .all(|part| !matches!(part.trim(), "" | "." | ".."))
}
fn valid_memory(kind: Kind, text: &str) -> bool {
    text.is_empty() || (kind == Kind::Routine && text.len() <= 8 * 1024 && !text.contains('\0'))
}
fn validate(kind: Kind, name: &str, body: &str) -> Result<(), Error> {
    if !valid_name(name) {
        return Err("Use a name up to 96 characters. Separate folders with a slash.");
    }
    if body.len() > MAX_BODY || body.contains('\0') {
        return Err("Use plain text or Markdown up to 64 KB.");
    }
    if kind != Kind::Project && body.trim().is_empty() {
        return Err("Add some text before saving.");
    }
    Ok(())
}
impl Book {
    fn check(&self, pick: &Pick) -> Result<&Entry, Error> {
        self.items
            .iter()
            .find(|entry| {
                entry.id == pick.id
                    && entry.kind == pick.kind
                    && entry.current.number == pick.version
                    && entry.current.name == pick.name
            })
            .ok_or(CHANGED)
    }
    fn active_project(&self, id: &str) -> bool {
        self.items
            .iter()
            .any(|e| e.id == id && e.kind == Kind::Project && !e.current.archived)
    }
    fn edit(&mut self, change: Edit) -> Result<Option<Pick>, Error> {
        let now = chrono::Utc::now().timestamp();
        let (original, kind, mut next) = match change {
            Edit::ForgetHistory(pick) => {
                self.check(&pick)?;
                self.forget_decision(&pick.id);
                self.items
                    .iter_mut()
                    .find(|e| e.id == pick.id)
                    .ok_or(CHANGED)?
                    .history
                    .clear();
                return Ok(Some(pick));
            }
            Edit::Attach(project, routine) => return self.attach(project, routine),
            Edit::Detach(project, routine) => {
                self.check(&project)?;
                let mut next = self.check(&routine)?.current.clone();
                if project.kind != Kind::Project
                    || routine.kind != Kind::Routine
                    || next.project.as_ref() != Some(&project.id)
                {
                    return Err(CHANGED);
                }
                next.project = None;
                (Some(routine), Kind::Routine, next)
            }
            Edit::Remove(pick) => {
                if !self.check(&pick)?.current.archived {
                    return Err("Archive this item before deleting it.");
                }
                if pick.kind == Kind::Project
                    && self
                        .items
                        .iter()
                        .any(|e| e.current.project.as_ref() == Some(&pick.id))
                {
                    return Err("Move the routines in this project before deleting it.");
                }
                self.forget_decision(&pick.id);
                self.invalidate(&pick.id);
                self.schedules.remove(&pick.id);
                self.project_files.remove(&pick.id);
                self.items.retain(|entry| entry.id != pick.id);
                return Ok(None);
            }
            Edit::SaveSkill {
                original,
                name,
                body,
                skill,
            } => {
                let name = name.trim().to_owned();
                validate(Kind::Skill, &name, &body)?;
                if !skill.valid() {
                    return Err("Use a description, keywords and valid website patterns.");
                }
                if let Some(pick) = &original
                    && (pick.kind != Kind::Skill || self.check(pick)?.current.archived)
                {
                    return Err(CHANGED);
                }
                (
                    original,
                    Kind::Skill,
                    Revision {
                        number: 1,
                        name,
                        body,
                        time: now,
                        archived: false,
                        project: None,
                        skill,
                        memory: String::new(),
                    },
                )
            }
            Edit::UseSkill(pick, on) => {
                let mut next = self.check(&pick)?.current.clone();
                if pick.kind != Kind::Skill || next.archived {
                    return Err(CHANGED);
                }
                next.skill.disabled = !on;
                (Some(pick), Kind::Skill, next)
            }
            Edit::Save {
                original,
                kind,
                name,
                body,
                project,
                memory,
            } => {
                let memory = memory.trim().to_owned();
                if !valid_memory(kind, &memory) {
                    return Err("Use up to 8 KB of plain text for routine memory.");
                }
                let name = name.trim().to_owned();
                validate(kind, &name, &body)?;
                if let Some(pick) = &original
                    && (pick.kind != kind || self.check(pick)?.current.archived)
                {
                    return Err(CHANGED);
                }
                (
                    original,
                    kind,
                    Revision {
                        number: 1,
                        name,
                        body,
                        time: now,
                        archived: false,
                        project,
                        memory,
                        skill: Activation::default(),
                    },
                )
            }
            Edit::Archive(pick, archived) => {
                let mut next = self.check(&pick)?.current.clone();
                next.archived = archived;
                let kind = pick.kind;
                (Some(pick), kind, next)
            }
            Edit::Restore(pick, number) => {
                let previous = self
                    .check(&pick)?
                    .history
                    .iter()
                    .find(|v| v.number == number)
                    .ok_or(CHANGED)?
                    .clone();
                let kind = pick.kind;
                (Some(pick), kind, previous)
            }
        };
        if kind == Kind::Memory && !next.archived {
            safe_note(&next.name, &next.body)?;
        }
        if kind == Kind::Routine && !next.archived && knowledge::sensitive_note(&next.memory) {
            return Err(PRIVATE);
        }
        if let Some(id) = &next.project
            && !next.archived
            && (kind != Kind::Routine || !self.active_project(id))
        {
            return Err("Choose an active project or remove the project.");
        }
        if !next.archived
            && self.items.iter().any(|e| {
                e.kind == kind
                    && !e.current.archived
                    && original.as_ref().is_none_or(|pick| pick.id != e.id)
                    && e.current.name.to_lowercase() == next.name.to_lowercase()
            })
        {
            return Err("There’s already an item with this name. Choose a different name.");
        }
        let entry = if let Some(pick) = original {
            let index = self
                .items
                .iter()
                .position(|e| e.id == pick.id)
                .ok_or(CHANGED)?;
            self.forget_decision(&pick.id);
            self.invalidate(&pick.id);
            let mut entry = self.items.remove(index);
            next.number = entry.current.number.checked_add(1).ok_or(CHANGED)?;
            next.time = now;
            entry
                .history
                .insert(0, std::mem::replace(&mut entry.current, next));
            entry.history.truncate(HISTORY);
            entry
        } else {
            if self.items.len() >= 1024 {
                return Err("Delete archived items to make room.");
            }
            Entry {
                id: new_id()?,
                kind,
                current: next,
                history: Vec::new(),
            }
        };
        let pick = entry.pick();
        self.items.insert(0, entry);
        Ok(Some(pick))
    }
    fn valid(&self) -> bool {
        let mut ids = std::collections::HashSet::new();
        self.valid_project_files()
            && self
                .schedules
                .iter()
                .all(|(id, s)| valid_id(id) && s.valid())
            && self.valid_decisions()
            && super::snapshots::valid(&self.snapshots)
            && outputs::valid(&self.outputs)
            && knowledge::valid(&self.links)
            && knowledge::stores::valid(&self.stores)
            && self.items.len() <= 1024
            && self.items.iter().all(|e| {
                valid_id(&e.id)
                    && ids.insert(&e.id)
                    && e.history.len() <= HISTORY
                    && std::iter::once(&e.current).chain(&e.history).all(|r| {
                        r.number > 0
                            && valid_memory(e.kind, &r.memory)
                            && r.skill.valid()
                            && validate(e.kind, &r.name, &r.body).is_ok()
                            && r.project.as_deref().is_none_or(valid_id)
                    })
            })
    }
}

impl Library {
    pub(super) fn new(dir: Option<&Path>) -> Self {
        Self {
            sharing: Default::default(),
            share_generation: 0,
            timer: None,
            running: BTreeMap::new(),
            drafts: BTreeMap::new(),
            indexes: BTreeMap::new(),
            sessions: BTreeMap::new(),
            path: dir.map(|d| d.join("PersonalLibrary")),
            data: OnceCell::new(),
        }
    }
    fn data(&self) -> Result<&Data, Error> {
        self.data
            .get_or_init(|| {
                let Some(file) = &self.path else {
                    return Ok(Data {
                        version: 1,
                        ..Default::default()
                    });
                };
                match file.symlink_metadata() {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(Data {
                            version: 1,
                            ..Default::default()
                        });
                    }
                    Ok(m) if m.is_file() && m.len() <= MAX_FILE as u64 => {}
                    _ => return Err(UNREADABLE),
                }
                let bytes = std::fs::read(file).map_err(|_| UNREADABLE)?;
                let data: Data = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
                if data.version != 1 || !data.profiles.values().all(Book::valid) {
                    return Err(UNREADABLE);
                }
                Ok(data)
            })
            .as_ref()
            .map_err(|e| *e)
    }
    fn apply<T>(&mut self, change: impl FnOnce(&mut Data) -> Result<T, Error>) -> Result<T, Error> {
        let mut next = self.data()?.clone();
        let result = change(&mut next)?;
        for book in next.profiles.values_mut() {
            if book
                .consolidate
                .as_ref()
                .is_some_and(|plan| !plan.valid_in(book))
            {
                book.consolidate = None;
            }
        }
        if let Some(file) = &self.path {
            let bytes = serde_json::to_vec(&next).map_err(|_| SAVE)?;
            if bytes.len() > MAX_FILE {
                return Err("The library is full. Remove some archived items first.");
            }
            clients::write_private(file, &bytes).map_err(|_| SAVE)?;
        }
        self.drafts.retain(|owner, draft| {
            next.profiles
                .get(owner)
                .is_some_and(|book| draft.plan.valid_in(book))
        });
        self.data = OnceCell::from(Ok(next));
        Ok(result)
    }
    pub(super) fn snapshots(&self, owner: &str) -> Result<&[super::snapshots::Record], Error> {
        Ok(self
            .data()?
            .profiles
            .get(owner)
            .map_or(&[], |book| book.snapshots.as_slice()))
    }

    pub(super) fn edit_snapshots(
        &mut self,
        owner: &str,
        change: impl FnOnce(&mut Vec<super::snapshots::Record>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if self.path.is_none() && !cfg!(test) {
            return Err(SAVE);
        }
        self.apply(|data| {
            let list = &mut data.profiles.entry(owner.to_owned()).or_default().snapshots;
            change(list)?;
            if !super::snapshots::valid(list) {
                return Err(SAVE);
            }
            Ok(())
        })
    }

    pub(super) fn forget(&mut self, profiles: &[String]) {
        self.indexes
            .retain(|(owner, _), _| !profiles.contains(owner));
        self.sessions
            .retain(|(owner, _), _| !profiles.contains(owner));
        self.drafts.retain(|p, _| !profiles.contains(p));
        if self
            .data()
            .is_ok_and(|d| profiles.iter().any(|p| d.profiles.contains_key(p)))
            && self
                .apply(|data| {
                    data.profiles.retain(|p, _| !profiles.contains(p));
                    Ok(())
                })
                .is_err()
        {
            log!("browser: could not remove library from disk");
        }
    }
}

impl Agents {
    pub fn library_profile(&self, space: u64) -> Result<String, Error> {
        if space == 0 || self.browser.private_space(space) {
            return Err(SCOPE);
        }
        let profile = self.browser.space_profile(space);
        if profile.is_empty() || !self.browser.has_profile(&profile) {
            return Err(SCOPE);
        }
        Ok(profile)
    }
    pub fn library(&self, space: u64) -> Result<&[Entry], Error> {
        let profile = self.library_profile(space)?;
        Ok(self
            .library
            .data()?
            .profiles
            .get(&profile)
            .map_or(&[], |book| book.items.as_slice()))
    }
    pub fn edit_library(
        &mut self,
        space: u64,
        expected: &str,
        edit: Edit,
        cx: &mut Context<Self>,
    ) -> Result<Option<Pick>, Error> {
        let profile = self.library_profile(space)?;
        if profile != expected {
            return Err(SCOPE);
        }
        let pick = self
            .library
            .apply(|data| data.profiles.entry(profile).or_default().edit(edit))?;
        self.reconcile_triggers(cx);
        self.rearm(cx);
        cx.notify();
        Ok(pick)
    }
    pub fn memories_on(&self, space: u64) -> bool {
        self.library_profile(space).is_ok_and(|owner| {
            self.library
                .data()
                .is_ok_and(|d| d.profiles.get(&owner).is_none_or(|b| !b.memories_off))
        })
    }
    pub fn set_memories(
        &mut self,
        space: u64,
        expected: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != expected {
            return Err(SCOPE);
        }
        self.library.apply(|d| {
            let book = d.profiles.entry(expected.to_owned()).or_default();
            book.memories_off = !on;
            Ok(())
        })?;
        if on {
            self.index_notes(space, None, cx);
        } else {
            self.end_local_where(
                |p, s| {
                    p == expected
                        && matches!(s, super::LocalScope::Memory | super::LocalScope::Library)
                },
                cx,
            );
            self.library
                .indexes
                .retain(|(which, _), _| which != expected);
            self.library
                .sessions
                .retain(|(which, _), _| which != expected);
        }
        self.rearm(cx);
        self.note(
            "Memories",
            0,
            if on {
                "Enabled memory selection in Ask"
            } else {
                "Disabled memory selection and local indexing"
            },
            "",
            "",
        );
        cx.notify();
        Ok(())
    }
    pub fn briefing(&self, space: u64) -> Vec<Pick> {
        if !self.memories_on(space) {
            return Vec::new();
        }
        let Ok(items) = self.library(space) else {
            return Vec::new();
        };
        BRIEF
            .iter()
            .filter_map(|name| {
                items
                    .iter()
                    .find(|e| {
                        e.kind == Kind::Memory
                            && !e.current.archived
                            && e.current.name.eq_ignore_ascii_case(name)
                            && safe_note(name, &e.current.body).is_ok()
                    })
                    .map(Entry::pick)
            })
            .collect()
    }
    pub fn material_options(&self, space: u64, kind: Kind, query: &str) -> Vec<Pick> {
        self.material_choices(space, kind, query, true)
    }
    pub(super) fn material_choices(
        &self,
        space: u64,
        kind: Kind,
        query: &str,
        linked: bool,
    ) -> Vec<Pick> {
        if kind == Kind::Memory && !self.memories_on(space) {
            return vec![];
        }
        let Ok(entries) = self.library(space) else {
            return Vec::new();
        };
        let mut options: Vec<_> = entries
            .iter()
            .filter(|e| {
                e.kind == kind
                    && !e.current.archived
                    && (kind != Kind::Skill || !e.current.skill.disabled)
                    && e.matches(query)
            })
            .map(Entry::pick)
            .collect();
        if linked && kind == Kind::Memory {
            options.extend(self.linked_notes(space, query, 32));
        }
        if kind == Kind::Skill && self.notes_on() {
            let Ok(owner) = self.library_profile(space) else {
                return options;
            };
            for (i, note) in notes::NOTES.iter().enumerate() {
                if !self.builtin_for_profile(&owner, note.name) {
                    continue;
                }
                if !query.is_empty() && !note.name.to_lowercase().contains(&query.to_lowercase()) {
                    continue;
                }
                options.push(Pick {
                    kind,
                    id: format!("builtin-{i}"),
                    version: 0,
                    name: note.name.to_string(),
                });
            }
        }
        options
    }
    pub fn material(&self, space: u64, pick: &Pick) -> Result<&str, Error> {
        let profile = self.library_profile(space)?;
        let book = self.library.data()?.profiles.get(&profile);
        if pick.kind == Kind::Skill && pick.version == 0 && self.notes_on() {
            if !self.builtin_for_profile(&profile, &pick.name) {
                return Err(CHANGED);
            }
            return notes::NOTES
                .iter()
                .enumerate()
                .find(|(i, n)| n.name == pick.name && pick.id == format!("builtin-{i}"))
                .map(|(_, n)| n.text())
                .ok_or(CHANGED);
        }
        if pick.kind == Kind::Memory && !self.memories_on(space) {
            return Err(DISABLED);
        }
        if pick.linked() {
            return self.linked_text(space, pick);
        }
        let item = book.ok_or(CHANGED)?.check(pick)?;
        if item.current.archived
            || (item.kind == Kind::Skill && item.current.skill.disabled)
            || item.kind == Kind::Routine
        {
            return Err(CHANGED);
        }
        if item.kind == Kind::Memory {
            safe_note(&item.current.name, &item.current.body)?;
        }
        Ok(&item.current.body)
    }
    pub fn record_material(&mut self, agent: &str, item: &Pick, cx: &mut Context<Self>) {
        let action = match item.kind {
            Kind::Project => "Shared project instructions",
            Kind::Memory => "Shared selected memory",
            Kind::Skill => "Shared selected skill",
            Kind::Routine => "Ran a routine",
        };
        let version = if item.linked() {
            "Linked note".to_string()
        } else if item.version == 0 {
            "Built-in".to_string()
        } else {
            format!("v{}", item.version)
        };
        self.note(agent, 0, action, &version, "");
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn save(original: Option<Pick>, name: &str, body: &str) -> Edit {
        Edit::Save {
            original,
            kind: Kind::Memory,
            name: name.into(),
            body: body.into(),
            project: None,
            memory: String::new(),
        }
    }
    #[test]
    fn codes_cannot_enter_new_or_revised_notes_even_across_the_title_boundary() {
        let mut book = Book::default();
        let original = book
            .edit(save(None, "People/Mina", "The bulbs arrive on Thursday."))
            .unwrap()
            .unwrap();
        for (name, body) in [
            (
                "People/Mina",
                "Please keep this verification code 45-12-93 in my diary.",
            ),
            ("One-time code", "42 16 75"),
            ("MEMORY.md", "Security code\n１２３ ４５６"),
            ("USER.md", "See https://example.test/confirm?otp=446633"),
        ] {
            assert_eq!(book.edit(save(None, name, body)), Err(PRIVATE));
            assert_eq!(
                book.edit(save(Some(original.clone()), name, body)),
                Err(PRIVATE)
            );
        }
        let entry = book.check(&original).unwrap();
        assert_eq!(entry.current.body, "The bulbs arrive on Thursday.");
        assert!(entry.history.is_empty());
        assert_eq!(book.items.len(), 1);
        assert!(safe_note("Garden", "Bought 18 bulbs for the 2027 season.").is_ok());
    }
    #[test]
    fn history_blocks_stale_drafts_and_restores_by_new_revision() {
        let mut b = Book::default();
        let old = b.edit(save(None, "Places/東京", "abc")).unwrap().unwrap();
        let new = b
            .edit(save(Some(old.clone()), "Places/京都", "def"))
            .unwrap()
            .unwrap();
        assert_eq!(b.check(&old), Err(CHANGED));
        assert_eq!(b.edit(save(Some(old), "Oops", "stale")), Err(CHANGED));
        let next = b.edit(Edit::Restore(new, 1)).unwrap().unwrap();
        assert_eq!(next.version, 3);
        assert!(b.check(&next).unwrap().matches("東京 bC"));
        assert!(b.edit(Edit::Remove(next.clone())).is_err());
        let next = b.edit(Edit::Archive(next, true)).unwrap().unwrap();
        b.edit(Edit::Remove(next)).unwrap();
        assert!(b.items.is_empty());
    }
    #[test]
    fn versions_are_bounded_and_names_are_unique() {
        let mut b = Book::default();
        let mut p = None;
        for i in 0..15 {
            p = b.edit(save(p, "Briefing", &i.to_string())).unwrap();
        }
        assert!(b.valid());
        assert_eq!(b.items[0].history.len(), HISTORY);
        assert!(b.edit(save(None, "briefing", "x")).is_err());
        assert!(b.edit(save(None, "..", "x")).is_err());
        assert!(
            b.edit(save(None, "Other", &"x".repeat(MAX_BODY + 1)))
                .is_err()
        );
    }
    #[test]
    fn on_disk_profiles_are_independent_and_corruption_is_preserved() {
        let dir = std::env::temp_dir().join(new_id().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let open = || Library::new(Some(&dir));
        let mut lib = open();
        for p in ["One", "Two"] {
            lib.apply(|d| {
                d.profiles
                    .entry(p.into())
                    .or_default()
                    .edit(save(None, "Doc", p))
            })
            .unwrap();
        }
        let mut read = open();
        assert_eq!(
            read.data().unwrap().profiles["Two"].items[0].current.body,
            "Two"
        );
        read.forget(&["Two".into()]);
        assert_eq!(open().data().unwrap().profiles.len(), 1);
        let file = dir.join("PersonalLibrary");
        std::fs::write(&file, b"{").unwrap();
        assert_eq!(open().apply(|_| Ok(())), Err(UNREADABLE));
        assert_eq!(std::fs::read(file).unwrap(), b"{");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
