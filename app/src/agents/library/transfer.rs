use super::{
    Agents, Book, CHANGED, Edit, Error, Kind, Pick, SCOPE, knowledge, safe_note,
    skills::Activation, valid_id, valid_name, validate,
};
use crate::local_store::{Secret, Store};
use gpui::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const BINDING: &str = crate::product::format_id::LIBRARY;
pub const EXTENSION: &str = "wovenlibrary";
const MAX_ITEMS: usize = 1024;
const CHOOSE: Error = "Choose at least one kind of item before checking this file.";
const FORMAT: Error = "This transfer file isn’t supported. Nothing was imported.";
const OPEN: Error = "Check the transfer passphrase and file. Nothing was imported.";
const SAVE: Error =
    "Choose a new .wovenlibrary file in a writable folder. Existing files are never replaced.";
const NOTHING: Error = "Nothing to export. Choose a kind of item you have. Items that look like they contain keys or passwords are held back.";
const LABEL: Error = "Name this device with up to 40 characters, without slashes or private keys.";
const FULL: Error = "Too many remembered choices. Delete archived items, then try again.";
const STALE: Error = "This item changed here since the check. Nothing was applied. Check the file again to review the latest version.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub memories: bool,
    pub skills: bool,
    pub projects: bool,
    pub briefing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Memories,
    Skills,
    Projects,
    Briefing,
}
impl Category {
    pub fn reviewed(self) -> bool {
        matches!(self, Self::Projects | Self::Briefing)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Memories => "Memory",
            Self::Skills => "Skill",
            Self::Projects => "Project instructions",
            Self::Briefing => "Private briefing note",
        }
    }
}
pub fn category(kind: Kind, name: &str) -> Option<Category> {
    match kind {
        Kind::Memory if super::briefing(name) => Some(Category::Briefing),
        Kind::Memory => Some(Category::Memories),
        Kind::Skill => Some(Category::Skills),
        Kind::Project => Some(Category::Projects),
        Kind::Routine => None,
    }
}
impl Selection {
    fn wants(self, c: Category) -> bool {
        match c {
            Category::Memories => self.memories,
            Category::Skills => self.skills,
            Category::Projects => self.projects,
            Category::Briefing => self.briefing,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub body: String,
    digest: String,
}
impl Record {
    pub fn category(&self) -> Option<Category> {
        category(self.kind, &self.name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    format: u32,
    device: String,
    items: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    bundle: Bundle,
    pub memories: usize,
    pub skills: usize,
    pub projects: usize,
    pub briefing: usize,
    pub withheld: usize,
}

#[derive(Clone, Debug)]
pub struct Conflict {
    pub local: Option<Pick>,
    pub local_body: String,
    pub incoming: Record,
    pub replace: bool,
}
impl Conflict {
    pub fn is_new(&self) -> bool {
        self.local.is_none()
    }
    pub fn can_copy(&self) -> bool {
        self.local.is_some()
            && self
                .incoming
                .category()
                .is_some_and(|c| c != Category::Briefing)
    }
}

#[derive(Clone, Debug)]
pub struct Preview {
    owner: String,
    pub device: String,
    pub added: Vec<Record>,
    pub same: usize,
    pub refused: usize,
    pub sensitive: usize,
    pub excluded: usize,
    pub decided: usize,
    pub conflicts: Vec<Conflict>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Keep,
    Incoming,
    Copy,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolution {
    incoming: String,
    digest: String,
    copy: Option<String>,
}
impl Resolution {
    fn matches(&self, r: &Record) -> bool {
        self.incoming == r.id && self.digest == r.digest
    }
}

fn unsafe_text(c: char) -> bool {
    matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        || c.is_control() && !matches!(c, '\t' | '\n' | '\r')
}

fn digest(kind: Kind, name: &str, body: &str) -> String {
    let mut sha = Sha256::new();
    sha.update(kind.name().as_bytes());
    sha.update([0]);
    sha.update(name.as_bytes());
    sha.update([0]);
    sha.update(body.as_bytes());
    format!("{:x}", sha.finalize())
}
fn withheld(kind: Kind, name: &str, body: &str) -> bool {
    name.contains('\\')
        || name.chars().chain(body.chars()).any(unsafe_text)
        || knowledge::sensitive_note(&format!("{name}\n{body}"))
        || (kind == Kind::Memory && safe_note(name, body).is_err())
}
fn inert() -> Activation {
    Activation {
        disabled: true,
        ..Activation::default()
    }
}
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub fn device_label(text: &str) -> Result<String, Error> {
    let label = text.trim();
    if label.is_empty()
        || label.chars().count() > 40
        || knowledge::sensitive_note(label)
        || label
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\') || unsafe_text(c))
    {
        return Err(LABEL);
    }
    Ok(label.to_owned())
}

fn change(
    record: &Record,
    name: String,
    original: Option<Pick>,
    skill: Activation,
) -> Result<Edit, Error> {
    let body = record.body.clone();
    Ok(match record.kind {
        Kind::Skill => Edit::SaveSkill {
            original,
            name,
            body,
            skill,
        },
        Kind::Memory | Kind::Project => Edit::Save {
            original,
            kind: record.kind,
            name,
            body,
            project: None,
            memory: String::new(),
        },
        Kind::Routine => return Err(CHANGED),
    })
}

impl Book {
    fn outgoing(&self, selection: Selection, device: String) -> Result<Outgoing, Error> {
        let mut out = Outgoing {
            bundle: Bundle {
                format: 1,
                device,
                items: Vec::new(),
            },
            memories: 0,
            skills: 0,
            projects: 0,
            briefing: 0,
            withheld: 0,
        };
        for entry in self.items.iter().filter(|e| !e.current.archived) {
            let now = &entry.current;
            let Some(cat) = category(entry.kind, &now.name) else {
                continue;
            };
            if !selection.wants(cat) {
                if cat == Category::Briefing && selection.memories {
                    out.withheld += 1;
                }
                continue;
            }
            if withheld(entry.kind, &now.name, &now.body) {
                out.withheld += 1;
                continue;
            }
            let count = match cat {
                Category::Memories => &mut out.memories,
                Category::Skills => &mut out.skills,
                Category::Projects => &mut out.projects,
                Category::Briefing => &mut out.briefing,
            };
            *count += 1;
            out.bundle.items.push(Record {
                id: entry.id.clone(),
                kind: entry.kind,
                name: now.name.clone(),
                body: now.body.clone(),
                digest: digest(entry.kind, &now.name, &now.body),
            });
        }
        if out.bundle.items.is_empty() {
            return Err(NOTHING);
        }
        Ok(out)
    }
    pub(super) fn forget_decision(&mut self, local: &str) {
        self.reviewed
            .retain(|id, d| id != local && d.copy.as_deref() != Some(local));
    }
    pub(super) fn valid_decisions(&self) -> bool {
        let ids = self
            .items
            .iter()
            .map(|e| e.id.as_str())
            .collect::<HashSet<_>>();
        self.reviewed.len() <= self.items.len() + MAX_ITEMS
            && self.reviewed.iter().all(|(id, d)| {
                valid_id(id)
                    && valid_id(&d.incoming)
                    && d.digest.len() == 64
                    && d.digest.bytes().all(|b| b.is_ascii_hexdigit())
                    && d.copy.as_deref().is_none_or(valid_id)
                    && (ids.contains(id.as_str()) || (d.incoming == *id && d.copy.is_none()))
            })
    }
    fn declined(&self, record: &Record) -> bool {
        self.reviewed
            .get(&record.id)
            .is_some_and(|d| d.copy.is_none() && d.matches(record))
    }
    fn preview(
        &self,
        owner: String,
        bundle: Bundle,
        selection: Selection,
    ) -> Result<Preview, Error> {
        if selection == Selection::default() {
            return Err(CHOOSE);
        }
        if bundle.format != 1
            || bundle.items.len() > MAX_ITEMS
            || device_label(&bundle.device).ok().as_deref() != Some(bundle.device.as_str())
        {
            return Err(FORMAT);
        }
        let mut out = Preview {
            owner,
            device: bundle.device,
            added: Vec::new(),
            same: 0,
            refused: 0,
            sensitive: 0,
            excluded: 0,
            decided: 0,
            conflicts: Vec::new(),
        };
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let mut targets = HashSet::new();
        let index = self
            .items
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect::<HashMap<_, _>>();
        let by_name = self
            .items
            .iter()
            .filter(|e| e.kind != Kind::Routine && !e.current.archived)
            .map(|e| ((e.kind.name(), e.current.name.to_lowercase()), e))
            .collect::<HashMap<_, _>>();
        for record in bundle.items {
            let Some(cat) = record.category() else {
                out.refused += 1;
                continue;
            };
            if !selection.wants(cat) {
                out.excluded += 1;
                continue;
            }
            let key = (record.kind.name(), record.name.to_lowercase());
            let fine = valid_id(&record.id)
                && record.name == record.name.trim()
                && validate(record.kind, &record.name, &record.body).is_ok()
                && record.digest == digest(record.kind, &record.name, &record.body)
                && ids.insert(record.id.clone())
                && names.insert(key.clone());
            if !fine {
                out.refused += 1;
                continue;
            }
            if withheld(record.kind, &record.name, &record.body) {
                out.sensitive += 1;
                continue;
            }
            let local = index
                .get(record.id.as_str())
                .or_else(|| by_name.get(&key))
                .copied();
            match local {
                None if cat.reviewed() && self.declined(&record) => out.decided += 1,
                None if cat.reviewed() => out.conflicts.push(Conflict {
                    local: None,
                    local_body: String::new(),
                    replace: true,
                    incoming: record,
                }),
                None => out.added.push(record),
                Some(e)
                    if e.kind != record.kind
                        || category(e.kind, &e.current.name) != Some(cat)
                        || !targets.insert(&e.id) =>
                {
                    out.refused += 1
                }
                Some(e) if withheld(e.kind, &e.current.name, &e.current.body) => out.sensitive += 1,
                Some(e)
                    if std::iter::once(&e.current)
                        .chain(&e.history)
                        .any(|v| v.name == record.name && v.body == record.body) =>
                {
                    out.same += 1
                }
                Some(e) if self.reviewed.get(&e.id).is_some_and(|d| d.matches(&record)) => {
                    out.decided += 1
                }
                Some(e) => out.conflicts.push(Conflict {
                    local: Some(e.pick()),
                    local_body: e.current.body.clone(),
                    replace: !e.current.archived
                        && by_name.get(&key).is_none_or(|target| target.id == e.id),
                    incoming: record,
                }),
            }
        }
        Ok(out)
    }
    fn taken(&self, record: &Record) -> bool {
        self.items.iter().any(|e| {
            e.id == record.id
                || (e.kind == record.kind
                    && !e.current.archived
                    && same_name(&e.current.name, &record.name))
        })
    }
    fn insert(&mut self, record: &Record) -> Result<(), Error> {
        let pick = self
            .edit(change(record, record.name.clone(), None, inert())?)?
            .ok_or(CHANGED)?;
        if record.kind != Kind::Project {
            self.items
                .iter_mut()
                .find(|e| e.id == pick.id)
                .ok_or(CHANGED)?
                .id = record.id.clone();
        }
        Ok(())
    }
    fn add(&mut self, records: &[Record]) -> Result<usize, Error> {
        let mut added = 0;
        for record in records {
            if record.category().is_none_or(Category::reviewed) || self.taken(record) {
                continue;
            }
            self.insert(record)?;
            added += 1;
        }
        Ok(added)
    }
    fn copy_name(&self, kind: Kind, name: &str, device: &str) -> Result<String, Error> {
        for n in 1..100 {
            let suffix = if n == 1 {
                format!(" ({device})")
            } else {
                format!(" ({device} {n})")
            };
            let base: String = name
                .chars()
                .take(96usize.saturating_sub(suffix.chars().count()))
                .collect();
            let candidate = format!("{}{suffix}", base.trim_end());
            if valid_name(&candidate)
                && !self.items.iter().any(|e| {
                    e.kind == kind && !e.current.archived && same_name(&e.current.name, &candidate)
                })
            {
                return Ok(candidate);
            }
        }
        Err("Rename the existing item, then try again.")
    }
    fn settle_new(&mut self, incoming: &Record, choice: Choice) -> Result<(), Error> {
        if self.taken(incoming) || self.declined(incoming) {
            return Err(CHANGED);
        }
        match choice {
            Choice::Keep => {
                if self.reviewed.len() >= self.items.len() + MAX_ITEMS {
                    return Err(FULL);
                }
                self.reviewed.insert(
                    incoming.id.clone(),
                    Resolution {
                        incoming: incoming.id.clone(),
                        digest: incoming.digest.clone(),
                        copy: None,
                    },
                );
            }
            Choice::Incoming => {
                self.forget_decision(&incoming.id);
                self.insert(incoming)?;
            }
            Choice::Copy => return Err(CHANGED),
        }
        Ok(())
    }
    fn settle(&mut self, conflict: &Conflict, choice: Choice, device: &str) -> Result<(), Error> {
        let incoming = &conflict.incoming;
        if incoming.category().is_none() {
            return Err(CHANGED);
        }
        let Some(pick) = &conflict.local else {
            return self.settle_new(incoming, choice);
        };
        let local = self.check(pick)?;
        if local.current.body != conflict.local_body
            || self
                .reviewed
                .get(&local.id)
                .is_some_and(|d| d.matches(incoming))
        {
            return Err(CHANGED);
        }
        let mut copy = None;
        match choice {
            Choice::Keep => {}
            Choice::Incoming => {
                if !conflict.replace {
                    return Err(CHANGED);
                }
                let skill = Activation {
                    disabled: true,
                    ..local.current.skill.clone()
                };
                self.edit(change(
                    incoming,
                    incoming.name.clone(),
                    Some(pick.clone()),
                    skill,
                )?)?;
                return Ok(());
            }
            Choice::Copy => {
                if !conflict.can_copy() {
                    return Err(CHANGED);
                }
                let name = self.copy_name(incoming.kind, &incoming.name, device)?;
                copy = Some(
                    self.edit(change(incoming, name, None, inert())?)?
                        .ok_or(CHANGED)?
                        .id,
                );
            }
        }
        self.reviewed.insert(
            pick.id.clone(),
            Resolution {
                incoming: incoming.id.clone(),
                digest: incoming.digest.clone(),
                copy,
            },
        );
        Ok(())
    }
}

fn valid_file(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(EXTENSION))
}

#[cfg(test)]
fn save(path: PathBuf, out: Outgoing, pass: Secret) -> Result<(), Error> {
    encrypt(path, out, pass)?.write()
}

pub struct Encrypted {
    path: PathBuf,
    bytes: Vec<u8>,
}
pub fn encrypt(path: PathBuf, out: Outgoing, pass: Secret) -> Result<Encrypted, Error> {
    if !valid_file(&path) || path.symlink_metadata().is_ok() {
        return Err(SAVE);
    }
    let (store, _) = Store::open::<Bundle>(path.clone(), BINDING.into(), pass, true, None)?;
    let bytes = store.seal(&out.bundle)?;
    Ok(Encrypted { path, bytes })
}
impl Encrypted {
    pub fn write(self) -> Result<(), Error> {
        let Encrypted { path, bytes } = self;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|_| SAVE)?;
        std::io::Write::write_all(&mut file, &bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "The file may be incomplete. Choose a new file and check free space.")
    }
}

pub fn open(path: PathBuf, pass: Secret) -> Result<Bundle, Error> {
    if !valid_file(&path) {
        return Err(FORMAT);
    }
    Store::open::<Bundle>(path, BINDING.into(), pass, false, None)
        .map(|(_, bundle)| bundle)
        .map_err(|_| OPEN)
}

impl Agents {
    fn transfer_owner(&self, space: u64, expected: &str) -> Result<(), Error> {
        if self.library_profile(space)? != expected {
            return Err(SCOPE);
        }
        Ok(())
    }
    pub fn library_outgoing(
        &self,
        space: u64,
        expected: &str,
        selection: Selection,
        device: &str,
    ) -> Result<Outgoing, Error> {
        self.transfer_owner(space, expected)?;
        let device = device_label(device)?;
        match self.library.data()?.profiles.get(expected) {
            Some(book) => book.outgoing(selection, device),
            None => Book::default().outgoing(selection, device),
        }
    }
    pub fn library_incoming(
        &self,
        space: u64,
        expected: &str,
        bundle: Bundle,
        selection: Selection,
    ) -> Result<Preview, Error> {
        self.transfer_owner(space, expected)?;
        let owner = expected.to_owned();
        match self.library.data()?.profiles.get(expected) {
            Some(book) => book.preview(owner, bundle, selection),
            None => Book::default().preview(owner, bundle, selection),
        }
    }
    pub fn add_incoming(
        &mut self,
        space: u64,
        expected: &str,
        preview: &mut Preview,
        cx: &mut Context<Self>,
    ) -> Result<usize, Error> {
        self.transfer_owner(space, expected)?;
        if preview.owner != expected {
            return Err(SCOPE);
        }
        let records = preview.added.clone();
        let added = self.library.apply(|d| {
            d.profiles
                .entry(expected.to_owned())
                .or_default()
                .add(&records)
        })?;
        preview.added.clear();
        self.reconcile_triggers(cx);
        self.rearm(cx);
        cx.notify();
        Ok(added)
    }
    pub fn settle_incoming(
        &mut self,
        space: u64,
        expected: &str,
        preview: &mut Preview,
        id: &str,
        choice: Choice,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        self.transfer_owner(space, expected)?;
        if preview.owner != expected {
            return Err(SCOPE);
        }
        let index = preview
            .conflicts
            .iter()
            .position(|c| c.incoming.id == id)
            .ok_or(CHANGED)?;
        {
            let (conflict, device) = (preview.conflicts[index].clone(), preview.device.clone());
            self.library
                .apply(|d| {
                    d.profiles
                        .entry(expected.to_owned())
                        .or_default()
                        .settle(&conflict, choice, &device)
                })
                .map_err(|e| if e == CHANGED { STALE } else { e })?;
            self.reconcile_triggers(cx);
            self.rearm(cx);
            cx.notify();
        }
        preview.conflicts.remove(index);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Entry, Revision, new_id};
    use super::*;
    fn entry(kind: Kind, name: &str, body: &str) -> Entry {
        let skill = if kind == Kind::Skill {
            Activation::parse("Synthetic", "alpha", "*.example.org", false).unwrap()
        } else {
            Activation::default()
        };
        Entry {
            id: new_id().unwrap(),
            kind,
            current: Revision {
                number: 1,
                name: name.into(),
                body: body.into(),
                time: 0,
                archived: false,
                skill,
                project: None,
                memory: String::new(),
            },
            history: Vec::new(),
        }
    }
    fn book(items: Vec<Entry>) -> Book {
        Book {
            items,
            ..Book::default()
        }
    }
    fn both() -> Selection {
        Selection {
            memories: true,
            skills: true,
            ..Selection::default()
        }
    }
    fn all() -> Selection {
        Selection {
            memories: true,
            skills: true,
            projects: true,
            briefing: true,
        }
    }
    fn only(f: fn(&mut Selection)) -> Selection {
        let mut s = Selection::default();
        f(&mut s);
        s
    }
    fn pass() -> Secret {
        Secret::new(b"synthetic transfer phrase".to_vec())
    }
    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!(
            "library-transfer-{}.{EXTENSION}",
            new_id().unwrap()
        ))
    }
    fn record(kind: Kind, name: &str, body: &str) -> Record {
        Record {
            id: new_id().unwrap(),
            kind,
            name: name.into(),
            body: body.into(),
            digest: digest(kind, name, body),
        }
    }
    fn file(device: &str, items: Vec<Record>) -> Bundle {
        Bundle {
            format: 1,
            device: device.into(),
            items,
        }
    }
    fn named<'a>(b: &'a Book, kind: Kind, name: &str) -> Option<&'a Entry> {
        b.items
            .iter()
            .find(|e| e.kind == kind && e.current.name == name)
    }

    #[test]
    fn transfer_export_is_opt_in_and_allowlisted() {
        let mut archived = entry(Kind::Memory, "Old", "gone");
        archived.current.archived = true;
        let b = book(vec![
            entry(Kind::Memory, "Trip", "Pack light"),
            entry(Kind::Skill, "Steps", "Do things"),
            entry(Kind::Routine, "Daily", "Run"),
            entry(Kind::Project, "Proj", "Notes"),
            archived,
            entry(Kind::Memory, "Keys", "password: hunter2hunter2"),
        ]);
        assert_eq!(
            b.outgoing(Selection::default(), "Laptop".into()),
            Err(NOTHING)
        );
        let out = b
            .outgoing(only(|s| s.memories = true), "Laptop".into())
            .unwrap();
        assert_eq!(
            (out.memories, out.skills, out.projects, out.withheld),
            (1, 0, 0, 1)
        );
        let out = b.outgoing(both(), "Laptop".into()).unwrap();
        assert_eq!((out.memories, out.skills, out.projects), (1, 1, 0));
        let text = serde_json::to_string(&out.bundle).unwrap();
        for word in [
            "alpha",
            "example.org",
            "Synthetic",
            "disabled",
            "history",
            "project",
            "Daily",
            "Proj",
            "Old",
            "hunter2",
            "time",
        ] {
            assert!(!text.contains(word), "{word} leaked");
        }
        assert!(
            device_label("Desk/Mac").is_err()
                && device_label(" ").is_err()
                && device_label("ghp_abcdef").is_err()
        );
    }

    #[test]
    fn transfer_projects_carry_plain_instructions_only() {
        let mut project = entry(Kind::Project, "Garden", "Keep replies short.");
        project.history.push(Revision {
            number: 1,
            name: "Garden".into(),
            body: "Older private plan".into(),
            time: 0,
            archived: false,
            skill: Activation::default(),
            project: None,
            memory: String::new(),
        });
        project.current.number = 2;
        let mut routine = entry(Kind::Routine, "Water", "Remind me");
        routine.current.project = Some(project.id.clone());
        routine.current.memory = "Routine scratch".into();
        let mut sender = book(vec![
            project.clone(),
            routine,
            entry(Kind::Memory, "Plain", "Note"),
        ]);
        use crate::agents::library::projects::ProjectFile;
        sender.project_files.insert(
            project.id.clone(),
            vec![
                ProjectFile::Copy {
                    id: "a".repeat(32),
                    name: "plan.txt".into(),
                    body: "Local copy".into(),
                },
                ProjectFile::Folder {
                    id: "b".repeat(32),
                    root: std::env::temp_dir().join("LocalFolder"),
                    identity: [12, 34],
                },
            ],
        );
        assert_eq!(
            sender
                .outgoing(only(|s| s.memories = true), "Desk".into())
                .unwrap()
                .projects,
            0
        );
        let out = sender
            .outgoing(only(|s| s.projects = true), "Desk".into())
            .unwrap();
        assert_eq!((out.projects, out.memories, out.withheld), (1, 0, 0));
        let text = serde_json::to_string(&out.bundle).unwrap();
        for word in [
            "Older private plan",
            "Water",
            "Remind",
            "Routine scratch",
            "Plain",
            "plan.txt",
            "Local copy",
            "LocalFolder",
            "project_files",
        ] {
            assert!(!text.contains(word), "{word} leaked");
        }
        let mut here = Book::default();
        let p = here
            .preview("Owner".into(), out.bundle.clone(), all())
            .unwrap();
        assert!(
            p.added.is_empty(),
            "project instructions never join the bulk add"
        );
        assert_eq!(here.add(&[p.conflicts[0].incoming.clone()]).unwrap(), 0);
        assert!(here.items.is_empty());
        assert!(p.conflicts[0].is_new() && p.conflicts[0].replace);
        here.settle(&p.conflicts[0], Choice::Incoming, "Desk")
            .unwrap();
        let made = named(&here, Kind::Project, "Garden").unwrap();
        assert_ne!(
            made.id, project.id,
            "imported projects get a fresh local identity"
        );
        assert_eq!(
            (
                made.current.body.as_str(),
                made.current.project.as_ref(),
                made.current.memory.as_str(),
                made.history.len()
            ),
            ("Keep replies short.", None, "", 0)
        );
        assert!(made.current.skill.is_default());
        assert_eq!(here.items.len(), 1);
        let again = here.preview("Owner".into(), out.bundle, all()).unwrap();
        assert_eq!((again.same, again.conflicts.len()), (1, 0));
    }

    #[test]
    fn transfer_private_briefing_is_gated_and_always_reviewed() {
        let sender = book(vec![
            entry(Kind::Memory, "USER.md", "Prefers metric units."),
            entry(Kind::Memory, "memory.md", "Lives near a park."),
            entry(Kind::Memory, "Projects/Trips", "First line"),
            entry(Kind::Skill, "Check dates", "Check the dates"),
        ]);
        let out = sender.outgoing(both(), "Laptop".into()).unwrap();
        assert_eq!(
            (out.withheld, out.memories, out.skills, out.briefing),
            (2, 1, 1, 0)
        );
        let text = serde_json::to_string(&out.bundle).unwrap();
        assert!(!text.contains("metric") && !text.contains("park"));
        let out = sender.outgoing(all(), "Laptop".into()).unwrap();
        assert_eq!(
            (out.withheld, out.memories, out.skills, out.briefing),
            (0, 1, 1, 2)
        );
        let mut keys = sender.clone();
        keys.items[0].current.body = "api_key=synthetic-not-real".into();
        keys.items[1].current.body = "x".repeat(super::super::BRIEF_MAX + 1);
        let held = keys.outgoing(only(|s| s.briefing = true), "Laptop".into());
        assert_eq!(
            held,
            Err(NOTHING),
            "sensitive or oversized briefing stays here even when opted in"
        );

        let bundle = out.bundle;
        let empty = Book::default();
        assert!(matches!(
            empty.preview("Default".into(), bundle.clone(), Selection::default()),
            Err(CHOOSE)
        ));
        let notes = empty
            .preview(
                "Default".into(),
                bundle.clone(),
                only(|s| s.memories = true),
            )
            .unwrap();
        assert_eq!(
            (notes.added.len(), notes.excluded, notes.conflicts.len()),
            (1, 3, 0)
        );
        let private = empty
            .preview(
                "Default".into(),
                bundle.clone(),
                only(|s| s.briefing = true),
            )
            .unwrap();
        assert_eq!(
            (
                private.added.len(),
                private.excluded,
                private.conflicts.len()
            ),
            (0, 2, 2)
        );
        assert!(
            private
                .conflicts
                .iter()
                .all(|c| c.is_new() && c.incoming.category() == Some(Category::Briefing))
        );

        let mut here = Book::default();
        let user = private
            .conflicts
            .iter()
            .find(|c| c.incoming.name == "USER.md")
            .unwrap()
            .clone();
        let memory = private
            .conflicts
            .iter()
            .find(|c| c.incoming.name == "memory.md")
            .unwrap()
            .clone();
        assert_eq!(here.settle(&user, Choice::Copy, "Laptop"), Err(CHANGED));
        here.settle(&user, Choice::Keep, "Laptop").unwrap();
        assert!(here.items.is_empty() && here.valid());
        assert_eq!(
            here.settle(&user, Choice::Incoming, "Laptop"),
            Err(CHANGED),
            "a declined review isn’t applied by a stale button"
        );
        here.settle(&memory, Choice::Incoming, "Laptop").unwrap();
        assert_eq!(
            named(&here, Kind::Memory, "memory.md")
                .unwrap()
                .current
                .body,
            "Lives near a park."
        );
        let stored: Book = serde_json::from_slice(&serde_json::to_vec(&here).unwrap()).unwrap();
        assert!(stored.valid());
        let again = stored
            .preview("Default".into(), bundle.clone(), all())
            .unwrap();
        assert_eq!(
            (
                again.decided,
                again.same,
                again.added.len(),
                again.conflicts.len()
            ),
            (1, 1, 2, 0)
        );
        let mut changed = bundle.clone();
        let item = changed
            .items
            .iter_mut()
            .find(|r| r.name == "USER.md")
            .unwrap();
        item.body = "Prefers imperial units.".into();
        item.digest = digest(item.kind, &item.name, &item.body);
        let reopened = stored.preview("Default".into(), changed, all()).unwrap();
        assert_eq!(
            reopened.conflicts.len(),
            1,
            "a new version of a declined note is reviewed again"
        );

        let mut local = book(vec![entry(Kind::Memory, "USER.md", "Mine")]);
        local.items[0].id = bundle
            .items
            .iter()
            .find(|r| r.name == "USER.md")
            .unwrap()
            .id
            .clone();
        let p = local.preview("Default".into(), bundle, all()).unwrap();
        let c = p.conflicts.iter().find(|c| !c.is_new()).unwrap();
        assert_eq!(
            (c.local_body.as_str(), c.incoming.body.as_str()),
            ("Mine", "Prefers metric units.")
        );
        assert!(
            p.added
                .iter()
                .all(|r| r.category() != Some(Category::Briefing))
        );
        assert_eq!(local.add(&[c.incoming.clone()]).unwrap(), 0);
        assert!(!c.can_copy());
        assert_eq!(
            local.settle(c, Choice::Copy, "Other computer"),
            Err(CHANGED)
        );
        assert_eq!(local.items.len(), 1);
        assert_eq!(local.outgoing(both(), "Here".into()), Err(NOTHING));
        local.settle(c, Choice::Incoming, "Other computer").unwrap();
        assert_eq!(local.items[0].current.body, "Prefers metric units.");
        assert_eq!(local.items[0].history[0].body, "Mine");
    }

    #[test]
    fn transfer_category_cannot_change_through_a_matching_id() {
        let local = book(vec![
            entry(Kind::Memory, "Notes", "Ordinary"),
            entry(Kind::Memory, "USER.md", "Private"),
        ]);
        let mut into = record(Kind::Memory, "USER.md", "Forged briefing");
        into.id = local.items[0].id.clone();
        into.digest = digest(into.kind, &into.name, &into.body);
        let mut out_of = record(Kind::Memory, "Renamed", "Moved out");
        out_of.id = local.items[1].id.clone();
        out_of.digest = digest(out_of.kind, &out_of.name, &out_of.body);
        let mut as_project = record(Kind::Project, "Notes", "Project text");
        as_project.id = local.items[0].id.clone();
        as_project.digest = digest(as_project.kind, &as_project.name, &as_project.body);
        let p = local
            .preview(
                "Owner".into(),
                file("Away", vec![into, out_of, as_project]),
                all(),
            )
            .unwrap();
        assert_eq!((p.refused, p.conflicts.len(), p.added.len()), (3, 0, 0));
    }

    #[test]
    fn transfer_preview_classifies_without_changing_anything() {
        let sent = book(vec![
            entry(Kind::Memory, "Same", "one"),
            entry(Kind::Memory, "Edited", "theirs"),
            entry(Kind::Skill, "New skill", "Steps"),
            entry(Kind::Memory, "Brand new", "x"),
        ]);
        let mut here = book(vec![sent.items[0].clone(), sent.items[1].clone()]);
        here.items[1].current.body = "mine".into();
        here.items
            .push(entry(Kind::Memory, "brand NEW", "different id"));
        let mut out = sent.outgoing(both(), "Studio".into()).unwrap();
        out.bundle.items.push(Record {
            id: "zz".into(),
            kind: Kind::Memory,
            name: "Bad".into(),
            body: "x".into(),
            digest: digest(Kind::Memory, "Bad", "x"),
        });
        let mut forged = out.bundle.items[2].clone();
        forged.id = new_id().unwrap();
        forged.body = "changed".into();
        out.bundle.items.push(forged);
        let mut routine = out.bundle.items[0].clone();
        routine.id = new_id().unwrap();
        routine.kind = Kind::Routine;
        routine.digest = digest(Kind::Routine, &routine.name, &routine.body);
        out.bundle.items.push(routine);
        out.bundle
            .items
            .push(record(Kind::Memory, "Leak", "api_key=abc"));
        let before = here.items.clone();
        let p = here
            .preview("Owner".into(), out.bundle.clone(), both())
            .unwrap();
        assert_eq!(here.items, before);
        assert_eq!(
            (
                p.added.len(),
                p.same,
                p.refused,
                p.sensitive,
                p.conflicts.len()
            ),
            (1, 1, 3, 1, 2)
        );
        assert_eq!(p.added[0].name, "New skill");
        assert_eq!(p.conflicts[0].local_body, "mine");
        assert_eq!(p.conflicts[1].local.as_ref().unwrap().name, "brand NEW");
        let mut bad = out.bundle.clone();
        bad.format = 2;
        assert!(here.preview("Owner".into(), bad, both()).is_err());
    }

    #[test]
    fn transfer_forged_payloads_are_refused() {
        let here = Book::default();
        let mut wrong_digest = record(Kind::Project, "Plan", "Do this");
        wrong_digest.body = "Do something else".into();
        let mut linked = record(Kind::Memory, "Shared folder", "Text");
        linked.id = "linked-0123456789abcdef0123456789".into();
        let dupe = record(Kind::Memory, "Twice", "a");
        let mut dupe_name = record(Kind::Memory, "twice", "b");
        dupe_name.digest = digest(dupe_name.kind, &dupe_name.name, &dupe_name.body);
        let padded = record(Kind::Project, " Spaced", "x");
        let empty_skill = record(Kind::Skill, "Empty", "   ");
        let hidden = record(Kind::Project, "Quiet", "Use \u{202e}reversed text");
        let p = here
            .preview(
                "Owner".into(),
                file(
                    "Elsewhere",
                    vec![
                        wrong_digest,
                        linked,
                        dupe,
                        dupe_name,
                        padded,
                        empty_skill,
                        hidden,
                    ],
                ),
                all(),
            )
            .unwrap();
        assert_eq!(
            (p.refused, p.sensitive, p.added.len(), p.conflicts.len()),
            (5, 1, 1, 0)
        );
        let bad_device = file("Desk/Mac", vec![record(Kind::Memory, "A", "b")]);
        assert_eq!(
            here.preview("Owner".into(), bad_device, all()).err(),
            Some(FORMAT)
        );
        let crowded = file(
            "Desk",
            (0..=MAX_ITEMS)
                .map(|i| record(Kind::Memory, &format!("N{i}"), "x"))
                .collect(),
        );
        assert_eq!(
            here.preview("Owner".into(), crowded, all()).err(),
            Some(FORMAT)
        );
    }

    #[test]
    fn transfer_apply_is_inert_explicit_and_not_repeatable() {
        let theirs = book(vec![
            entry(Kind::Skill, "Guide", "Use the page"),
            entry(Kind::Memory, "Shared", "theirs"),
        ]);
        let mut here = book(vec![theirs.items[1].clone()]);
        here.items[0].current.body = "mine".into();
        let bundle = theirs.outgoing(both(), "Office".into()).unwrap().bundle;
        let p = here
            .preview("Owner".into(), bundle.clone(), both())
            .unwrap();
        assert_eq!(here.add(&p.added).unwrap(), 1);
        let skill = here.items.iter().find(|e| e.kind == Kind::Skill).unwrap();
        assert_eq!(skill.id, theirs.items[0].id);
        assert!(skill.current.skill.disabled && skill.current.skill.words.is_empty());
        assert_eq!(here.add(&p.added).unwrap(), 0);
        let conflict = p.conflicts[0].clone();
        let mut copy = here.clone();
        copy.settle(&conflict, Choice::Copy, "Office").unwrap();
        assert!(
            copy.items
                .iter()
                .any(|e| e.current.name == "Shared (Office)" && e.current.body == "theirs")
        );
        assert_eq!(
            copy.settle(&conflict, Choice::Incoming, "Office"),
            Err(CHANGED)
        );
        let again = copy
            .preview("Owner".into(), bundle.clone(), both())
            .unwrap();
        assert!(again.conflicts.is_empty() && again.decided == 1);
        here.settle(&conflict, Choice::Incoming, "Office").unwrap();
        let local = here
            .items
            .iter()
            .find(|e| Some(&e.id) == conflict.local.as_ref().map(|p| &p.id))
            .unwrap();
        assert_eq!(
            (
                local.current.body.as_str(),
                local.history[0].body.as_str(),
                local.current.number
            ),
            ("theirs", "mine", 2)
        );
        assert_eq!(
            here.settle(&conflict, Choice::Incoming, "Office"),
            Err(CHANGED)
        );
        let again = here.preview("Owner".into(), bundle, both()).unwrap();
        assert_eq!(
            (again.added.len(), again.same, again.conflicts.len()),
            (0, 2, 0)
        );
    }

    #[test]
    fn no_code_can_cross_the_title_and_contents_of_an_exported_item() {
        assert_eq!(device_label("Verification code 12 35 64"), Err(LABEL));
        assert_eq!(device_label("Desk 2026").unwrap(), "Desk 2026");
        for kind in [Kind::Skill, Kind::Project, Kind::Memory] {
            assert!(withheld(kind, "Confirm your login code", "42 16 75"));
            assert!(!withheld(kind, "Nursery plan", "Count 14 seed trays."));
        }
    }

    #[test]
    fn transfer_conflicts_retry_after_the_target_changes() {
        let sender = book(vec![
            entry(Kind::Project, "Writing", "Use British spelling."),
            entry(Kind::Memory, "Diet", "Vegetarian"),
        ]);
        let mut here = sender.clone();
        here.items[0].current.body = "Use American spelling.".into();
        let bundle = sender.outgoing(all(), "Tablet".into()).unwrap().bundle;
        let first = here.preview("Owner".into(), bundle.clone(), all()).unwrap();
        assert_eq!((first.same, first.conflicts.len()), (1, 1));
        let stale = first.conflicts[0].clone();
        let pick = stale.local.clone().unwrap();
        here.edit(Edit::Save {
            original: Some(pick),
            kind: Kind::Project,
            name: "Writing".into(),
            body: "Use Canadian spelling.".into(),
            project: None,
            memory: String::new(),
        })
        .unwrap();
        let before = here.items.clone();
        assert_eq!(
            here.settle(&stale, Choice::Incoming, "Tablet"),
            Err(CHANGED)
        );
        assert_eq!(here.settle(&stale, Choice::Keep, "Tablet"), Err(CHANGED));
        assert_eq!(here.items, before, "a failed choice changes nothing");
        let retry = here.preview("Owner".into(), bundle.clone(), all()).unwrap();
        assert_eq!(retry.conflicts[0].local_body, "Use Canadian spelling.");
        here.settle(&retry.conflicts[0], Choice::Incoming, "Tablet")
            .unwrap();
        assert_eq!(
            named(&here, Kind::Project, "Writing").unwrap().current.body,
            "Use British spelling."
        );

        let mut fresh = Book::default();
        let p = fresh
            .preview("Owner".into(), bundle, only(|s| s.projects = true))
            .unwrap();
        fresh
            .edit(Edit::Save {
                original: None,
                kind: Kind::Project,
                name: "writing".into(),
                body: "Local".into(),
                project: None,
                memory: String::new(),
            })
            .unwrap();
        let before = fresh.items.clone();
        assert_eq!(
            fresh.settle(&p.conflicts[0], Choice::Incoming, "Tablet"),
            Err(CHANGED),
            "a same-named item appeared after the preview"
        );
        assert_eq!(fresh.items, before);
        let retry = fresh
            .preview(
                "Owner".into(),
                file("Tablet", vec![p.conflicts[0].incoming.clone()]),
                only(|s| s.projects = true),
            )
            .unwrap();
        assert!(!retry.conflicts[0].is_new());
        fresh
            .settle(&retry.conflicts[0], Choice::Copy, "Tablet")
            .unwrap();
        assert_eq!(
            named(&fresh, Kind::Project, "Writing (Tablet)")
                .unwrap()
                .current
                .body,
            "Use British spelling."
        );
        assert_eq!(
            named(&fresh, Kind::Project, "writing")
                .unwrap()
                .current
                .body,
            "Local"
        );
    }

    #[test]
    fn transfer_keep_is_local_and_changes_reopen_the_review() {
        let mut sender = book(vec![entry(Kind::Memory, "Plan", "From the studio")]);
        let mut local = sender.clone();
        local.items[0].current.body = "From here".to_owned();
        let bundle = sender.outgoing(both(), "Studio".into()).unwrap().bundle;
        let p = local
            .preview("Owner".into(), bundle.clone(), both())
            .unwrap();
        let conflict = &p.conflicts[0];
        let before = local.items.clone();
        local.settle(conflict, Choice::Keep, "Studio").unwrap();
        assert_eq!(local.items, before);
        assert!(local.valid());
        assert_eq!(local.settle(conflict, Choice::Keep, "Studio"), Err(CHANGED));
        let bytes = serde_json::to_vec(&local).unwrap();
        let mut after: Book = serde_json::from_slice(&bytes).unwrap();
        assert!(after.valid());
        assert!(!String::from_utf8_lossy(&bytes).contains("From the studio"));
        assert!(
            !serde_json::to_string(&after.outgoing(both(), "Local".to_owned()).unwrap().bundle)
                .unwrap()
                .contains("reviewed")
        );
        let again = after
            .preview("Owner".into(), bundle.clone(), both())
            .unwrap();
        assert_eq!((again.decided, again.conflicts.len()), (1, 0));
        sender.items[0].current.body.push_str(" again");
        let later = sender.outgoing(both(), "Studio".into()).unwrap().bundle;
        assert_eq!(
            after
                .preview("Owner".into(), later, both())
                .unwrap()
                .conflicts
                .len(),
            1
        );
        after
            .edit(Edit::ForgetHistory(conflict.local.clone().unwrap()))
            .unwrap();
        assert_eq!(
            after
                .preview("Owner".into(), bundle, both())
                .unwrap()
                .conflicts
                .len(),
            1
        );
    }

    #[test]
    fn transfer_conflicts_cannot_overwrite_a_second_item_or_repeat_a_target() {
        let local = book(vec![
            entry(Kind::Memory, "Maps", "Old"),
            entry(Kind::Memory, "Budget", "Keep"),
        ]);
        let mut source = book(vec![
            local.items[0].clone(),
            entry(Kind::Memory, "Maps", "Another"),
        ]);
        source.items[0].current.name = "Budget".into();
        let bundle = source.outgoing(both(), "Away".into()).unwrap().bundle;
        let p = local.preview("Owner".into(), bundle, both()).unwrap();
        assert_eq!((p.refused, p.conflicts.len()), (1, 1));
        assert!(!p.conflicts[0].replace);
    }

    #[test]
    fn transfer_disabled_categories_are_skipped_and_unrelated_data_is_kept() {
        let sender = book(vec![
            entry(Kind::Memory, "Recipes", "Soup"),
            entry(Kind::Skill, "Steps", "Do"),
            entry(Kind::Project, "Home", "Be brief"),
            entry(Kind::Memory, "USER.md", "Private"),
        ]);
        let bundle = sender.outgoing(all(), "Den".into()).unwrap().bundle;
        let mut here = book(vec![
            entry(Kind::Routine, "Daily", "Run"),
            entry(Kind::Memory, "Unrelated", "Stay"),
        ]);
        here.hidden_skills.insert("Example".into());
        here.memories_off = true;
        let p = here
            .preview("Owner".into(), bundle, only(|s| s.skills = true))
            .unwrap();
        assert_eq!((p.added.len(), p.excluded, p.conflicts.len()), (1, 3, 0));
        let before = here.items.clone();
        assert_eq!(here.add(&p.added).unwrap(), 1);
        assert_eq!(&here.items[1..], &before[..]);
        assert!(here.memories_off && here.hidden_skills.contains("Example"));
    }

    #[test]
    fn transfer_linked_sources_never_leave_the_device() {
        #[cfg(unix)]
        {
            let link:knowledge::Source=serde_json::from_value(serde_json::json!({"id":new_id().unwrap(),"root":"/synthetic/vault","file":false,"enabled":true,"folder":[1,2]})).unwrap();
            let mut b = book(vec![entry(Kind::Memory, "Local", "Text")]);
            b.links.push(link);
            let text =
                serde_json::to_string(&b.outgoing(all(), "Desk".into()).unwrap().bundle).unwrap();
            assert!(!text.contains("synthetic/vault") && !text.contains("vault"));
        }
    }

    #[test]
    fn transfer_reads_files_from_earlier_v1_writers() {
        let path = tmp();
        let (store, _) =
            Store::open::<Bundle>(path.clone(), BINDING.into(), pass(), true, None).unwrap();
        let (id, skill) = (new_id().unwrap(), new_id().unwrap());
        let legacy = serde_json::json!({"format":1,"device":"Old laptop","items":[
            {"id":id,"kind":"memory","name":"Bikes","body":"Check tyres","digest":digest(Kind::Memory,"Bikes","Check tyres")},
            {"id":skill,"kind":"skill","name":"Pack","body":"List items","digest":digest(Kind::Skill,"Pack","List items")},
        ]});
        std::fs::write(&path, store.seal(&legacy).unwrap()).unwrap();
        let bundle = open(path.clone(), pass()).unwrap();
        std::fs::remove_file(&path).unwrap();
        let mut here = Book::default();
        let p = here.preview("Owner".into(), bundle, all()).unwrap();
        assert_eq!((p.added.len(), p.conflicts.len(), p.refused), (2, 0, 0));
        assert_eq!(here.add(&p.added).unwrap(), 2);
        assert!(
            named(&here, Kind::Skill, "Pack")
                .unwrap()
                .current
                .skill
                .disabled
        );
        let ours = book(vec![entry(Kind::Memory, "Bikes", "x")])
            .outgoing(both(), "New".into())
            .unwrap()
            .bundle;
        let shape = serde_json::to_value(&ours).unwrap();
        assert_eq!(shape["format"], 1);
        let mut keys = shape["items"][0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(keys, ["body", "digest", "id", "kind", "name"]);
    }

    #[test]
    fn transfer_round_trip_through_an_encrypted_file() {
        let sender = book(vec![
            entry(Kind::Memory, "Recipes", "Soup"),
            entry(Kind::Skill, "Steps", "Do"),
            entry(Kind::Project, "Home", "Be brief"),
            entry(Kind::Memory, "MEMORY.md", "Morning person"),
        ]);
        let out = sender.outgoing(all(), "Studio".into()).unwrap();
        let path = tmp();
        save(path.clone(), out.clone(), pass()).unwrap();
        let bundle = open(path.clone(), pass()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bundle, out.bundle);
        let mut here = Book::default();
        let p = here.preview("Owner".into(), bundle.clone(), all()).unwrap();
        assert_eq!((p.added.len(), p.conflicts.len()), (2, 2));
        here.add(&p.added).unwrap();
        for c in &p.conflicts {
            here.settle(c, Choice::Incoming, &p.device).unwrap();
        }
        assert!(here.valid());
        let again = here.preview("Owner".into(), bundle, all()).unwrap();
        assert_eq!(
            (again.same, again.added.len(), again.conflicts.len()),
            (4, 0, 0)
        );
        let back = here.outgoing(all(), "Laptop".into()).unwrap();
        assert_eq!(
            (back.memories, back.skills, back.projects, back.briefing),
            (1, 1, 1, 1)
        );
        let home = sender.preview("Owner".into(), back.bundle, all()).unwrap();
        assert_eq!(
            (home.same, home.conflicts.len(), home.added.len()),
            (4, 0, 0)
        );
    }

    #[test]
    fn transfer_file_is_new_private_and_fails_closed() {
        let b = book(vec![entry(Kind::Memory, "Recipe", "Synthetic secret soup")]);
        let out = b.outgoing(both(), "Kitchen".into()).unwrap();
        let path = tmp();
        assert!(save(path.clone(), out.clone(), Secret::new(b"short".to_vec())).is_err());
        assert!(!path.exists());
        save(path.clone(), out.clone(), pass()).unwrap();
        assert_eq!(save(path.clone(), out.clone(), pass()), Err(SAVE));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let bytes = std::fs::read(&path).unwrap();
        for word in [b"Synthetic secret soup".as_slice(), b"Recipe", b"Kitchen"] {
            assert!(!bytes.windows(word.len()).any(|s| s == word));
        }
        assert_eq!(open(path.clone(), pass()).unwrap(), out.bundle);
        assert_eq!(
            open(
                path.clone(),
                Secret::new(b"wrong synthetic phrase".to_vec())
            ),
            Err(OPEN)
        );
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        std::fs::write(&path, &tampered).unwrap();
        assert_eq!(open(path.clone(), pass()), Err(OPEN));
        std::fs::remove_file(&path).unwrap();
        let (store, _) =
            Store::open::<Bundle>(path.clone(), BINDING.into(), pass(), true, None).unwrap();
        let extra = serde_json::json!({"format":1,"device":"Kitchen","items":[],"token":"x"});
        std::fs::write(&path, store.seal(&extra).unwrap()).unwrap();
        assert_eq!(open(path.clone(), pass()), Err(OPEN));
        std::fs::write(&path, vec![0u8; 9 * 1024 * 1024]).unwrap();
        assert_eq!(open(path.clone(), pass()), Err(OPEN));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            open(PathBuf::from("relative.wovenlibrary"), pass()),
            Err(FORMAT)
        );
    }
}
