pub mod git;
mod letta;
pub(crate) mod services;
pub(crate) mod stores;
pub mod write;
use super::{Agents, CHANGED, Context, DISABLED, Error, Kind, Pick, SCOPE, new_id, valid_id};
use crate::{agents::files, shell::ask};
use futures::{StreamExt, channel::mpsc};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAX_SOURCES: usize = 8;
const MAX_DOCUMENTS: usize = 512;
const MAX_TOTAL: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_DEPTH: usize = 12;
const BLOCKED: Error = "Choose a local notes folder or text file outside protected locations. Links and hidden files are skipped.";
const MOVED: Error = "This source moved or became unavailable. Locate it again or detach it.";
const STALE: Error =
    "Your linked note changed or access ended. Remove it and review the current file.";
const DUPLICATE: Error =
    "This location overlaps an existing source. Detach it first or choose a separate location.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub root: PathBuf,
    pub file: bool,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub git: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letta: Option<String>,
    #[cfg(unix)]
    folder: (u64, u64),
}

impl Source {
    pub fn label(&self) -> String {
        if let Some(id) = &self.letta {
            return format!("Letta · {id}");
        }
        self.root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    fn valid_location(&self) -> bool {
        if let Some(id) = &self.letta {
            !self.git
                && !self.file
                && letta::valid(id)
                && self
                    .root
                    .ends_with(Path::new(".letta/agents").join(id).join("memory"))
        } else {
            !(self.git && self.file) && !letta::inside(&self.root)
        }
    }
    fn permits(&self, path: &Path, never: &files::Never) -> bool {
        if self.letta.is_some() {
            letta::permitted(&self.root, path)
        } else {
            allowed(path, never)
        }
    }
    fn folder(&self) -> &Path {
        if self.file {
            self.root.parent().unwrap_or(&self.root)
        } else {
            &self.root
        }
    }
    fn check(&self, never: &files::Never) -> Result<(), Error> {
        if !self.enabled {
            return Err(STALE);
        }
        if !self.valid_location() {
            return Err(BLOCKED);
        }
        let now = if let Some(id) = &self.letta {
            letta::inspect(id)?
        } else {
            inspect(&self.root, never)?
        };
        if now.root != self.root || now.file != self.file {
            return Err(MOVED);
        }
        #[cfg(unix)]
        if now.folder != self.folder {
            return Err(MOVED);
        }
        Ok(())
    }
}

pub(super) fn valid(links: &[Source]) -> bool {
    links.len() <= MAX_SOURCES
        && links.iter().enumerate().all(|(i, s)| {
            valid_id(&s.id)
                && s.root.is_absolute()
                && s.root.to_str().is_some()
                && s.valid_location()
                && links[..i]
                    .iter()
                    .all(|other| s.id != other.id && !overlap(s, other))
        })
}
fn overlap(a: &Source, b: &Source) -> bool {
    a.root.starts_with(&b.root) || b.root.starts_with(&a.root)
}
fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_lowercase().as_str(), "md" | "markdown" | "txt"))
}
fn allowed(path: &Path, never: &files::Never) -> bool {
    matches!(never.at(path, &[], None), files::At::Outside) && !files::never_grantable(path, never)
}
fn inspect(path: &Path, never: &files::Never) -> Result<Source, Error> {
    if !path.is_absolute()
        || letta::inside(path)
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(|c| c.is_control()))
        || !allowed(path, never)
        || ask::file_name(path).is_err()
    {
        return Err(BLOCKED);
    }
    let meta = path.symlink_metadata().map_err(|_| MOVED)?;
    let root = path.canonicalize().map_err(|_| MOVED)?;
    if path != root || !(meta.is_dir() || (meta.is_file() && supported(path))) {
        return Err(BLOCKED);
    }
    #[cfg(unix)]
    let folder = {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() != 1 {
            return Err(BLOCKED);
        }
        let dir = if meta.is_file() {
            path.parent()
                .ok_or(BLOCKED)?
                .symlink_metadata()
                .map_err(|_| MOVED)?
        } else {
            meta.clone()
        };
        (dir.dev(), dir.ino())
    };
    Ok(Source {
        id: new_id()?,
        root,
        file: meta.is_file(),
        enabled: true,
        git: false,
        letta: None,
        #[cfg(unix)]
        folder,
    })
}

pub enum Change {
    Link(Option<Source>, Source),
    Access(Source, bool),
    Git(Source, bool),
    Detach(Source),
}
fn apply(links: &mut Vec<Source>, change: Change) -> Result<(), Error> {
    let find = |s: &Source| links.iter().position(|v| v == s).ok_or(CHANGED);
    match change {
        Change::Link(old, new) => {
            let position = old.as_ref().map(find).transpose()?;
            if !new.valid_location()
                || !new.enabled
                || !valid_id(&new.id)
                || !new.root.is_absolute()
            {
                return Err(BLOCKED);
            }
            if links
                .iter()
                .enumerate()
                .any(|(i, other)| Some(i) != position && overlap(other, &new))
            {
                return Err(DUPLICATE);
            }
            if let Some(i) = position {
                links[i] = new;
            } else {
                if links.len() >= MAX_SOURCES {
                    return Err("Detach a source before linking more than eight.");
                }
                links.push(new);
            }
        }
        Change::Access(original, on) => {
            let i = find(&original)?;
            links[i].enabled = on;
            links[i].git &= on;
            links[i].id = new_id()?;
        }
        Change::Git(original, on) => {
            let i = find(&original)?;
            if on && (original.file || original.letta.is_some() || !original.enabled) {
                return Err(BLOCKED);
            }
            links[i].git = on;
            links[i].id = new_id()?;
        }
        Change::Detach(original) => {
            let i = find(&original)?;
            links.remove(i);
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Report {
    pub skipped: usize,
    pub full: bool,
    pub vault: bool,
    pub error: Option<Error>,
    pub watched: bool,
    pub at: i64,
    pub repo: bool,
    pub git: Option<Result<git::Status, Error>>,
    documents: Vec<Document>,
}
impl Report {
    pub fn count(&self) -> usize {
        self.documents.len()
    }
    pub fn relative(&self, source: &Source, pick: &Pick) -> Option<String> {
        let doc = self.documents.iter().find(|d| d.pick == *pick)?;
        doc.path
            .strip_prefix(&source.root)
            .ok()?
            .to_str()
            .map(str::to_owned)
    }
}

struct Document {
    path: PathBuf,
    pick: Pick,
    text: String,
    index: String,
}
impl Pick {
    pub fn linked(&self) -> bool {
        self.kind == Kind::Memory && self.id.starts_with("linked-")
    }
}
fn read(source: &Source, path: &Path, never: &files::Never) -> Result<Document, Error> {
    if !path.starts_with(&source.root)
        || !supported(path)
        || !source.permits(path, never)
        || path.canonicalize().ok().as_deref() != Some(path)
    {
        return Err(BLOCKED);
    }
    let meta = path.symlink_metadata().map_err(|_| MOVED)?;
    if !meta.is_file() {
        return Err(BLOCKED);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(BLOCKED);
        }
    }
    let text = if source.letta.is_some() {
        letta::text(&source.root, path)?
    } else {
        ask::import_checked_text(path, never)?.1
    };
    if text.trim().is_empty() || sensitive_note(&text) {
        return Err("This note is empty or may contain private credentials.");
    }
    let pick = pick(source, path, &text)?;
    let index = format!("{}\n{}", pick.name, text).to_lowercase();
    Ok(Document {
        path: path.to_path_buf(),
        pick,
        text,
        index,
    })
}
fn pick(source: &Source, path: &Path, text: &str) -> Result<Pick, Error> {
    let name = if source.file {
        source.label()
    } else {
        format!(
            "{}/{}",
            source.label(),
            path.strip_prefix(&source.root)
                .map_err(|_| BLOCKED)?
                .to_str()
                .ok_or(BLOCKED)?
        )
    };
    let mut sha = Sha256::new();
    sha.update(name.as_bytes());
    sha.update([0]);
    sha.update(text.as_bytes());
    Ok(Pick {
        kind: Kind::Memory,
        id: format!("linked-{}-{:x}", source.id, sha.finalize()),
        version: 1,
        name,
    })
}

pub(in crate::agents) fn sensitive_note(text: &str) -> bool {
    crate::agents::check_shared_text(text).is_err()
}

pub(in crate::agents) fn sensitive(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    if low
        .split_whitespace()
        .any(|s| s.len() >= 16 && s.trim_start_matches(['\'', '"', '`']).starts_with("sk-"))
    {
        return true;
    }
    [
        "private key-----",
        "-----begin openssh",
        "authorization: bearer ",
        "api_key=",
        "api_key:",
        "api-key:",
        "api key:",
        "api key =",
        "api_key =",
        "password:",
        "password=",
        "password =",
        "client_secret",
        "access_token",
        "github_pat_",
        "sk-proj-",
        "ghp_",
        "xoxb-",
        "cookie:",
    ]
    .iter()
    .any(|k| low.contains(k))
}

fn scan(source: &Source, never: &files::Never) -> Report {
    let mut out = Report {
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    if let Err(e) = source.check(never) {
        out.error = Some(e);
        return out;
    }
    if source.file {
        match read(source, &source.root, never) {
            Ok(doc) => out.documents.push(doc),
            Err(e) => out.error = Some(e),
        }
        return out;
    }
    let mut dirs = vec![(source.root.clone(), 0)];
    let mut total = 0;
    let mut seen = 0;
    'dirs: while let Some((dir, depth)) = dirs.pop() {
        if dir.canonicalize().ok().as_deref() != Some(dir.as_path()) || !source.permits(&dir, never)
        {
            out.skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            if depth == 0 {
                out.error = Some(MOVED);
            } else {
                out.skipped += 1;
            }
            continue;
        };
        let mut paths = Vec::new();
        for entry in entries {
            seen += 1;
            if seen > MAX_ENTRIES {
                out.full = true;
                break;
            }
            if let Ok(e) = entry {
                paths.push(e.path());
            }
        }
        paths.sort();
        for path in paths {
            let Ok(meta) = path.symlink_metadata() else {
                out.skipped += 1;
                continue;
            };
            if path.file_name().is_some_and(|s| s == ".obsidian") && depth == 0 && meta.is_dir() {
                out.vault = true;
            }
            if ask::file_name(&path).is_err() || meta.is_symlink() {
                out.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    dirs.push((path, depth + 1));
                } else {
                    out.full = true;
                }
                continue;
            }
            if !meta.is_file() || !supported(&path) {
                continue;
            }
            let Ok(doc) = read(source, &path, never) else {
                out.skipped += 1;
                continue;
            };
            total += doc.text.len();
            if total > MAX_TOTAL || out.documents.len() >= MAX_DOCUMENTS {
                out.full = true;
                break 'dirs;
            }
            out.documents.push(doc);
        }
        if seen > MAX_ENTRIES {
            break;
        }
    }
    if source.check(never).is_err() {
        out.documents.clear();
        out.error = Some(MOVED);
        return out;
    }
    out.documents.sort_by(|a, b| a.pick.name.cmp(&b.pick.name));
    out.repo = source.letta.is_none() && git::is_repository(&source.root);
    if source.git && out.error.is_none() {
        out.git = Some(if out.repo {
            git::Git::find().and_then(|g| git::status(&g, &source.root))
        } else {
            Err(
                "This folder is no longer a Git repository. Disconnect Git or locate the folder again.",
            )
        });
    }
    out
}

pub(super) struct Live {
    invalid: Arc<AtomicBool>,
    report: Option<Report>,
    _subscription: gpui::Task<()>,
}
impl Live {
    fn current(&self) -> Option<&Report> {
        if self.invalid.load(Ordering::Acquire) {
            None
        } else {
            self.report.as_ref()
        }
    }
}
fn watch(
    source: &Source,
    invalid: Arc<AtomicBool>,
    mut events: mpsc::Sender<()>,
    never: &files::Never,
) -> Option<RecommendedWatcher> {
    source.check(never).ok()?;
    let file = source.file.then(|| source.root.clone());
    let handler = move |event: notify::Result<Event>| {
        if let Ok(e) = event {
            if matches!(e.kind, EventKind::Access(_)) {
                return;
            }
            if let Some(file) = &file
                && !e.need_rescan()
                && !e.paths.is_empty()
                && !e.paths.iter().any(|p| file == p || file.starts_with(p))
            {
                return;
            }
        }
        invalid.store(true, Ordering::Release);
        _ = events.try_send(());
    };
    let mut observer =
        RecommendedWatcher::new(handler, Config::default().with_follow_symlinks(false)).ok()?;
    observer
        .watch(
            source.folder(),
            if source.file {
                RecursiveMode::NonRecursive
            } else {
                RecursiveMode::Recursive
            },
        )
        .ok()?;
    Some(observer)
}

impl Agents {
    pub fn note_sources(&self, space: u64) -> &[Source] {
        let Ok(profile) = self.library_profile(space) else {
            return &[];
        };
        self.library
            .data()
            .ok()
            .and_then(|d| d.profiles.get(&profile))
            .map_or(&[], |b| b.links.as_slice())
    }
    pub fn inspect_letta(&self, id: String, cx: &gpui::App) -> gpui::Task<Result<Source, Error>> {
        cx.background_executor()
            .spawn(async move { letta::inspect(&id) })
    }
    pub fn inspect_source(
        &self,
        path: PathBuf,
        cx: &gpui::App,
    ) -> gpui::Task<Result<Source, Error>> {
        let task = self.tasks_dir();
        cx.background_executor()
            .spawn(async move { inspect(&path, &files::Never::here(Some(task))) })
    }
    pub fn change_source(
        &mut self,
        space: u64,
        owner: &str,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), Error> {
        if self.library_profile(space)? != owner {
            return Err(SCOPE);
        }
        let current = match &change {
            Change::Link(previous, _) => previous.as_ref(),
            Change::Access(s, _) | Change::Git(s, _) | Change::Detach(s) => Some(s),
        };
        if let Some(s) = current
            && IN_USE.lock().map_err(|_| BUSY)?.contains(&s.root)
        {
            return Err(BUSY);
        }
        let action = match &change {
            Change::Link(None, _) => "Linked notes for local search",
            Change::Link(Some(_), _) => "Updated linked notes location",
            Change::Access(_, false) => "Disabled linked notes",
            Change::Access(_, true) => "Enabled linked notes for local search",
            Change::Git(_, true) => "Connected linked notes to Git",
            Change::Git(_, false) => "Disconnected Git from linked notes",
            Change::Detach(_) => "Detached linked notes",
        };
        self.library.apply(|data| {
            apply(
                &mut data.profiles.entry(owner.to_owned()).or_default().links,
                change,
            )
        })?;
        let links = self.note_sources(space).to_vec();
        self.library.indexes.retain(|(which, id), _| {
            which != owner || links.iter().any(|s| s.id == *id && s.enabled)
        });
        self.note("Memories", 0, action, "", "");
        self.index_notes(space, None, cx);
        cx.notify();
        Ok(())
    }
    pub fn index_notes(&mut self, space: u64, rebuild: Option<&str>, cx: &mut Context<Self>) {
        if !self.memories_on(space) {
            return;
        }
        let Ok(owner) = self.library_profile(space) else {
            return;
        };
        for source in self
            .note_sources(space)
            .to_vec()
            .into_iter()
            .filter(|s| s.enabled)
        {
            let key = (owner.clone(), source.id.clone());
            if self.library.indexes.contains_key(&key)
                && !rebuild.is_some_and(|id| id == "*" || id == source.id)
            {
                continue;
            }
            let key_for_job = key.clone();
            let invalid = Arc::new(AtomicBool::new(false));
            let dirty = invalid.clone();
            let tasks = self.tasks_dir();
            let job = cx.spawn(async move |weak, cx| {
                let key = key_for_job;
                let (events, mut changes) = mpsc::channel(1);
                let source = Arc::new(source);
                let never = Arc::new(files::Never::here(Some(tasks)));
                let args = (source.clone(), dirty.clone(), never.clone());
                let observer = cx
                    .background_executor()
                    .spawn(async move { watch(&args.0, args.1, events, &args.2) })
                    .await;
                loop {
                    dirty.store(false, Ordering::Release);
                    let (root, policy) = (source.clone(), never.clone());
                    let mut report = cx
                        .background_executor()
                        .spawn(async move { scan(&root, &policy) })
                        .await;
                    report.watched = observer.is_some();
                    let moved = report.error == Some(MOVED);
                    if weak
                        .update(cx, |agents, cx| {
                            let Some(live) = agents
                                .library
                                .indexes
                                .get_mut(&key)
                                .filter(|live| Arc::ptr_eq(&live.invalid, &dirty))
                            else {
                                return false;
                            };
                            if !dirty.load(Ordering::Acquire) {
                                live.report = Some(report);
                            }
                            cx.notify();
                            true
                        })
                        .ok()
                        != Some(true)
                        || moved
                        || changes.next().await.is_none()
                    {
                        break;
                    }
                    if weak
                        .update(cx, |agents, cx| {
                            if let Some(live) = agents
                                .library
                                .indexes
                                .get_mut(&key)
                                .filter(|live| Arc::ptr_eq(&live.invalid, &dirty))
                            {
                                live.report = None;
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    while changes.try_recv().is_ok() {}
                }
            });
            self.library.indexes.insert(
                key,
                Live {
                    invalid,
                    report: None,
                    _subscription: job,
                },
            );
            cx.notify();
        }
    }
    pub fn source_report(&self, space: u64, id: &str) -> Option<&Report> {
        self.library
            .indexes
            .get(&(self.library_profile(space).ok()?, id.to_owned()))?
            .current()
    }
    pub fn linked_notes(&self, space: u64, query: &str, limit: usize) -> Vec<Pick> {
        let query = query.to_lowercase();
        let words = query.split_whitespace().collect::<Vec<_>>();
        let mut picks: Vec<_> = self
            .note_sources(space)
            .iter()
            .filter(|s| s.enabled)
            .filter_map(|s| self.source_report(space, &s.id))
            .flat_map(|r| &r.documents)
            .filter(|doc| words.iter().all(|w| doc.index.contains(w)))
            .take(limit)
            .map(|d| d.pick.clone())
            .collect();
        if picks.len() < limit {
            picks.extend(self.store_matches(space, &words, limit - picks.len()));
        }
        picks
    }
    fn linked_document(&self, space: u64, pick: &Pick) -> Result<(&Source, &Document), Error> {
        self.note_sources(space)
            .iter()
            .filter(|s| s.enabled)
            .find_map(|s| {
                let report = self.source_report(space, &s.id)?;
                report
                    .documents
                    .iter()
                    .find(|doc| doc.pick == *pick)
                    .map(|doc| (s, doc))
            })
            .ok_or(STALE)
    }
    pub(super) fn linked_text(&self, space: u64, pick: &Pick) -> Result<&str, Error> {
        if pick.store_note() {
            return self.store_text(space, pick);
        }
        self.linked_document(space, pick)
            .map(|(_, doc)| doc.text.as_str())
    }
    pub fn check_linked(
        &self,
        space: u64,
        picks: &[Pick],
        cx: &gpui::App,
    ) -> Option<gpui::Task<Result<(), Error>>> {
        for pick in picks.iter().filter(|p| p.store_note()) {
            if let Err(e) = self.store_text(space, pick) {
                return Some(gpui::Task::ready(Err(e)));
            }
        }
        let disk = |p: &&Pick| p.linked() && !p.store_note();
        if !picks.iter().any(|p| disk(&p)) {
            return None;
        }
        let task = self.tasks_dir();
        let selected = picks
            .iter()
            .filter(disk)
            .map(|p| {
                let (s, doc) = self.linked_document(space, p)?;
                Ok((s.clone(), doc.path.clone(), p.clone()))
            })
            .collect::<Result<Vec<_>, Error>>();
        Some(cx.background_executor().spawn(async move {
            let never = files::Never::here(Some(task));
            for (s, path, pick) in selected? {
                if s.check(&never).is_err()
                    || !read(&s, &path, &never).is_ok_and(|doc| doc.pick == pick)
                {
                    return Err(STALE);
                }
            }
            Ok(())
        }))
    }
}

const BUSY: Error = "A Git action is still running for this folder.";
static IN_USE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
    std::sync::LazyLock::new(Default::default);

struct Operation(PathBuf);
impl Operation {
    fn begin(source: &Source) -> Result<Self, Error> {
        if IN_USE.lock().map_err(|_| BUSY)?.insert(source.root.clone()) {
            Ok(Self(source.root.clone()))
        } else {
            Err(BUSY)
        }
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        if let Ok(mut active) = IN_USE.lock() {
            active.remove(&self.0);
        }
    }
}

fn access(source: &Source, links: &[Source], on: bool) -> Result<(), Error> {
    if !on {
        return Err(DISABLED);
    }
    if !source.git
        || source.file
        || source.letta.is_some()
        || !source.enabled
        || !links.contains(source)
    {
        return Err(STALE);
    }
    Ok(())
}

pub enum Step {
    Open(Source, Pick),
    Save(Source, write::Base, String),
    PlanCommit(Source, Pick),
    Commit(Source, git::Commit, String),
    Fetch(Source, git::Upstream),
    PlanUpdate(Source),
    Update(Source, git::Incoming),
    PlanPush(Source),
    Push(Source, git::Outgoing),
}
pub enum Done {
    Opened(write::Base, String),
    Saved(Pick),
    Commit(git::Commit),
    Committed,
    Fetched,
    Incoming(git::Incoming),
    Updated,
    Outgoing(git::Outgoing),
    Pushed,
}
impl Step {
    pub(crate) fn source(&self) -> &Source {
        match self {
            Self::Open(s, _)
            | Self::Save(s, ..)
            | Self::PlanCommit(s, _)
            | Self::Commit(s, ..)
            | Self::Fetch(s, _)
            | Self::PlanUpdate(s)
            | Self::Update(s, _)
            | Self::PlanPush(s)
            | Self::Push(s, _) => s,
        }
    }
    fn action(&self) -> Option<&'static str> {
        Some(match self {
            Self::Save(..) => "Saved your edit to a linked note",
            Self::Commit(..) => "Committed a linked note",
            Self::Fetch(..) => "Checked linked notes for Git updates",
            Self::Update(..) => "Fast-forwarded linked notes",
            Self::Push(..) => "Pushed linked notes",
            _ => return None,
        })
    }
    fn run(
        self,
        path: Option<PathBuf>,
        never: &files::Never,
        git: &git::Git,
    ) -> Result<Done, Error> {
        let source = self.source().clone();
        source.check(never)?;
        if !source.git || source.file {
            return Err(STALE);
        }
        let root = &source.root;
        Ok(match self {
            Self::Open(..) => {
                let (base, text) = write::open(&source, &path.ok_or(STALE)?, never, git)?;
                Done::Opened(base, text)
            }
            Self::Save(_, base, text) => {
                write::save(&source, never, git, &base, &text)?;
                Done::Saved(pick(&source, &root.join(&base.rel), &text)?)
            }
            Self::PlanCommit(..) => {
                let path = path.ok_or(STALE)?;
                let doc = read(&source, &path, never)?;
                let rel = path
                    .strip_prefix(root)
                    .map_err(|_| BLOCKED)?
                    .to_str()
                    .ok_or(BLOCKED)?;
                Done::Commit(git::plan_commit(git, root, rel, &doc.text)?)
            }
            Self::Commit(_, plan, message) => {
                let doc = read(&source, &root.join(&plan.rel), never).map_err(|_| write::EDITED)?;
                if doc.text != plan.after {
                    return Err(write::EDITED);
                }
                git::commit(git, root, &plan, &message)?;
                Done::Committed
            }
            Self::Fetch(_, up) => {
                git::fetch(git, root, &up)?;
                Done::Fetched
            }
            Self::PlanUpdate(_) => Done::Incoming(git::incoming(git, root)?),
            Self::Update(_, plan) => {
                git::update(git, root, &plan)?;
                Done::Updated
            }
            Self::PlanPush(_) => Done::Outgoing(git::outgoing(git, root)?),
            Self::Push(_, plan) => {
                git::push(git, root, &plan)?;
                Done::Pushed
            }
        })
    }
}

impl Agents {
    pub fn linked_git(
        &mut self,
        space: u64,
        owner: &str,
        step: Step,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<Done, Error>> {
        let checked = (|| {
            if self.library_profile(space)? != owner {
                return Err(SCOPE);
            }
            let source = step.source();
            access(source, self.note_sources(space), self.memories_on(space))?;
            let lease = Operation::begin(source)?;
            let path = match &step {
                Step::Open(_, pick) | Step::PlanCommit(_, pick) => {
                    let (owner, doc) = self.linked_document(space, pick)?;
                    if owner != source {
                        return Err(STALE);
                    }
                    Some(doc.path.clone())
                }
                _ => None,
            };
            Ok((path, lease))
        })();
        let (source, action, tasks, owner) = (
            step.source().clone(),
            step.action(),
            self.tasks_dir(),
            owner.to_owned(),
        );
        cx.spawn(async move |weak, cx| {
            let (path, lease) = checked?;
            let result = cx
                .background_executor()
                .spawn(async move {
                    let _lease = lease;
                    let never = files::Never::here(Some(tasks));
                    step.run(path, &never, &git::Git::find()?)
                })
                .await;
            weak.update(cx, |agents, cx| {
                if let (Ok(_), Some(action)) = (&result, action) {
                    agents.note("Memories", 0, action, "", "");
                }
                if agents.library_profile(space)? != owner {
                    return Err(SCOPE);
                }
                access(
                    &source,
                    agents.note_sources(space),
                    agents.memories_on(space),
                )?;
                if action.is_some() {
                    agents.index_notes(space, Some(&source.id), cx);
                    cx.notify();
                }
                result
            })
            .map_err(|_| STALE)?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Example(PathBuf, files::Never);
    impl Example {
        fn new() -> Self {
            let base = std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".cache"))
                .unwrap_or_else(std::env::temp_dir);
            let path = base
                .join(concat!(env!("PRODUCT_NAME"), "-linked-tests"))
                .join(format!("notes-{}", new_id().unwrap()));
            fs::create_dir_all(&path).unwrap();
            let root = path.canonicalize().unwrap();
            let never = files::Never::of(root.clone(), vec![root.join("profile")], None);
            fs::create_dir(root.join("notes")).unwrap();
            Self(root, never)
        }
        fn notes(&self) -> PathBuf {
            self.0.join("notes")
        }
        fn source(&self) -> Source {
            inspect(&self.notes(), &self.1).unwrap()
        }
    }
    impl Drop for Example {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_selected_plain_notes_are_read_and_the_index_is_not_saved() {
        let sample = Example::new();
        let root = sample.notes();
        fs::create_dir(root.join(".obsidian")).unwrap();
        fs::create_dir(root.join("People")).unwrap();
        for (path, text) in [
            (".obsidian/other.md", "skip"),
            ("People/Miya.md", "Oslo in May"),
            ("people.txt", "別のテスト"),
            ("passWords.md", "skip"),
            ("other.md", "api_key=example"),
            ("ignored.html", "skip"),
            ("binary.txt", "\0"),
        ] {
            fs::write(root.join(path), text).unwrap();
        }
        fs::write(root.join("huge.md"), vec![b'a'; 65537]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            fs::write(sample.0.join("outside.txt"), "unshared").unwrap();
            fs::hard_link(sample.0.join("outside.txt"), root.join("alias.md")).unwrap();
            symlink(sample.0.join("outside.txt"), root.join("reference.md")).unwrap();
            symlink(&root, root.join("back")).unwrap();
        }
        let source = sample.source();
        let first = scan(&source, &sample.1);
        assert!(first.vault && !first.full && first.error.is_none());
        assert_eq!(first.count(), 2);
        let pick = &first.documents[0].pick;
        assert!(pick.name.ends_with("People/Miya.md") && pick.linked());
        fs::write(root.join("People/Miya.md"), "Paris in June").unwrap();
        let next = scan(&source, &sample.1);
        assert_ne!(&next.documents[0].pick, pick);
        fs::remove_file(root.join("People/Miya.md")).unwrap();
        assert_eq!(scan(&source, &sample.1).count(), 1);
        let book = super::super::Book {
            links: vec![source],
            ..Default::default()
        };
        let stored = serde_json::to_string(&book).unwrap();
        assert!(!stored.contains("Miya") && !stored.contains("別のテスト"));
    }
    #[test]
    fn disabled_detached_and_old_grants_cannot_read_or_reappear() {
        let sample = Example::new();
        let original = sample.source();
        let path = sample.notes().join("week.md");
        fs::write(&path, "old").unwrap();
        let file = inspect(&path, &sample.1).unwrap();
        let mut grants = vec![];
        apply(&mut grants, Change::Link(None, file.clone())).unwrap();
        assert_eq!(
            apply(&mut grants, Change::Link(None, original.clone())),
            Err(DUPLICATE)
        );
        apply(&mut grants, Change::Access(file.clone(), false)).unwrap();
        assert_eq!(scan(&grants[0], &sample.1).error, Some(STALE));
        assert_eq!(
            apply(&mut grants, Change::Detach(file.clone())),
            Err(CHANGED)
        );
        let current = grants[0].clone();
        apply(&mut grants, Change::Access(current, true)).unwrap();
        let current = grants[0].clone();
        assert_ne!(current.id, file.id);
        apply(&mut grants, Change::Detach(current)).unwrap();
        assert!(grants.is_empty() && path.exists());
        fs::rename(sample.notes(), sample.0.join("moved")).unwrap();
        assert_eq!(scan(&original, &sample.1).error, Some(MOVED));
        assert!(valid(&[original.clone()]));
        #[cfg(unix)]
        {
            fs::create_dir(sample.notes()).unwrap();
            assert_eq!(scan(&original, &sample.1).error, Some(MOVED));
        }
    }
    #[test]
    fn protected_and_broad_roots_are_refused() {
        let sample = Example::new();
        let profile = sample.0.join("profile");
        fs::create_dir(&profile).unwrap();
        fs::write(profile.join("first.md"), "private").unwrap();
        for root in [&sample.0, &profile, &profile.join("first.md")] {
            assert_eq!(inspect(root, &sample.1), Err(BLOCKED));
        }
    }

    #[test]
    fn git_reviews_are_bound_to_one_live_grant_and_exclude_parallel_changes() {
        let Some(repo) = git::tests::Repo::new() else {
            return;
        };
        let (s, _) = connected(&repo);
        let mut links = vec![s.clone()];
        access(&s, &links, true).unwrap();
        assert_eq!(access(&s, &links, false), Err(DISABLED));
        let lease = Operation::begin(&s).unwrap();
        assert!(Operation::begin(&s).is_err());
        drop(lease);
        assert!(Operation::begin(&s).is_ok());
        for change in [
            Change::Git(s.clone(), false),
            Change::Access(s.clone(), false),
            Change::Detach(s.clone()),
        ] {
            links = vec![s.clone()];
            apply(&mut links, change).unwrap();
            assert_eq!(access(&s, &links, true), Err(STALE));
        }
    }

    fn connected(repo: &git::tests::Repo) -> (Source, files::Never) {
        let root = repo.notes("notes");
        let never = files::Never::of(repo.dir.clone(), vec![repo.dir.join("profile")], None);
        let mut source = inspect(&root, &never).unwrap();
        let mut links = vec![source.clone()];
        apply(&mut links, Change::Git(source.clone(), true)).unwrap();
        source = links.remove(0);
        assert!(source.git && valid(std::slice::from_ref(&source)));
        (source, never)
    }

    #[test]
    fn a_git_folder_reports_status_and_offers_git_only_after_opt_in() {
        let Some(repo) = git::tests::Repo::new() else {
            return;
        };
        let (source, never) = connected(&repo);
        let mut plain = source.clone();
        plain.git = false;
        let report = scan(&plain, &never);
        assert!(report.repo && report.git.is_none());
        fs::write(source.root.join("week.md"), "Monday\nTuesday\n").unwrap();
        let report = scan(&source, &never);
        let st = report.git.unwrap().unwrap();
        assert!(st.blocker().is_none() && st.note("week.md").is_some_and(|p| p.unstaged));
        let mut links = vec![source.clone()];
        apply(&mut links, Change::Access(source.clone(), false)).unwrap();
        assert!(!links[0].git, "turning access off also disconnects Git");
        let file = inspect(&source.root.join("week.md"), &never).unwrap();
        let mut links = vec![file.clone()];
        assert_eq!(apply(&mut links, Change::Git(file, true)), Err(BLOCKED));
    }

    #[test]
    fn edits_write_only_the_opened_note_after_rechecking_it_and_head() {
        let Some(repo) = git::tests::Repo::new() else {
            return;
        };
        let (source, never) = connected(&repo);
        let path = source.root.join("week.md");
        let (base, text) = write::open(&source, &path, &never, &repo.git).unwrap();
        assert_eq!(text, "Monday\n");
        assert_eq!(
            write::save(&source, &never, &repo.git, &base, "api_key=made-up"),
            Err(super::super::PRIVATE)
        );
        assert_eq!(
            write::save(&source, &never, &repo.git, &base, "Monday\n"),
            Err("Nothing changed.")
        );
        fs::write(&path, "Changed elsewhere\n").unwrap();
        assert_eq!(
            write::save(&source, &never, &repo.git, &base, "Mine\n"),
            Err(write::EDITED)
        );
        let (base, _) = write::open(&source, &path, &never, &repo.git).unwrap();
        fs::write(source.root.join("other.md"), "Committed elsewhere\n").unwrap();
        repo.sh(
            &source.root,
            &[
                "commit",
                "-qm",
                "Elsewhere",
                "--no-verify",
                "--",
                "other.md",
            ],
        );
        assert_eq!(
            write::save(&source, &never, &repo.git, &base, "Mine\n"),
            Err(write::EDITED),
            "HEAD moved"
        );
        let (base, _) = write::open(&source, &path, &never, &repo.git).unwrap();
        #[cfg(unix)]
        {
            fs::write(repo.dir.join("outside.md"), "Outside\n").unwrap();
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(repo.dir.join("outside.md"), &path).unwrap();
            assert_eq!(
                write::save(&source, &never, &repo.git, &base, "Mine\n"),
                Err(write::EDITED)
            );
            assert_eq!(
                fs::read_to_string(repo.dir.join("outside.md")).unwrap(),
                "Outside\n"
            );
            fs::remove_file(&path).unwrap();
            fs::write(&path, "Changed elsewhere\n").unwrap();
        }
        let (base, _) = write::open(&source, &path, &never, &repo.git).unwrap();
        write::save(&source, &never, &repo.git, &base, "Mine\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "Mine\n");
        assert_eq!(
            fs::read_dir(&source.root)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e
                    .file_name()
                    .to_string_lossy()
                    .contains(crate::product::PRODUCT))
                .count(),
            0
        );
        let done = Step::Commit(
            source.clone(),
            git::plan_commit(&repo.git, &source.root, "week.md", "Mine\n").unwrap(),
            "Mine".into(),
        );
        fs::write(&path, "Edited after review\n").unwrap();
        assert!(matches!(
            done.run(None, &never, &repo.git),
            Err(write::EDITED)
        ));
        fs::write(source.root.join(".git/MERGE_HEAD"), "0\n").unwrap();
        assert!(write::open(&source, &path, &never, &repo.git).is_err_and(|e| e.contains("merge")));
    }
}
