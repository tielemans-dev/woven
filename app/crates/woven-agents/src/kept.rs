use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::runner::Cli;
use super::task::Road;
use super::tier::Tier;

pub mod cards;
pub mod log;
pub mod transcript;
pub mod unkept;

use cards::CardId;

pub const FOLDER: &str = "Kept tasks";
const INDEX: &str = "index.json";
const SET_ASIDE: &str = "index.json.unreadable";
const KEEP_NOTHING: &str = "--no-session-persistence";
const REMOVING: Duration = Duration::from_secs(30);
pub const AT_ONCE: usize = 4;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Id(String);

impl Id {
    pub fn new() -> Self {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).expect("the system has no random numbers");
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Id(format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        ))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let shaped = text.len() == 36
            && text.bytes().enumerate().all(|(at, byte)| match at {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
            });
        shaped.then(|| Id(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for Id {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Id(…)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    Nothing,
    New(Id),
    Resume(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nowhere {
    Deleted,
    NoSpace,
}

pub fn decide() -> Keep {
    Keep::New(Id::new())
}

const PROJECT_NAME_MAX: usize = 200;

pub fn project_name(dir: &Path) -> Option<String> {
    let mut name = String::new();
    for each in dir.to_str()?.chars() {
        match each.is_ascii_alphanumeric() {
            true => name.push(each),
            false => name.extend(std::iter::repeat_n('-', each.len_utf16())),
        }
    }
    (name.len() <= PROJECT_NAME_MAX).then_some(name)
}

pub fn claude_args(mut args: Vec<String>, keep: &Keep) -> Vec<String> {
    let (flag, id) = match keep {
        Keep::Nothing => return args,
        Keep::New(id) => ("--session-id", id),
        Keep::Resume(id) => ("--resume", id),
    };
    let kept = [flag.to_string(), id.as_str().to_string()];
    match args.iter().position(|arg| arg == KEEP_NOTHING) {
        Some(at) => _ = args.splice(at..=at, kept),
        None => args.extend(kept),
    }
    args
}

pub fn comes_back(ended: Tier) -> Tier {
    ended
}

pub const NO_CONVERSATION: &str = "No conversation found";

pub fn gone(said: &str) -> bool {
    said.contains(NO_CONVERSATION)
}

pub fn without(said: &str, id: &Id) -> String {
    said.replace(id.as_str(), "…")
}

pub fn gone_words(agent: &str) -> String {
    format!("{agent} no longer has this conversation.")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Stopped,
    Failed,
    Limit,
}

impl End {
    pub const ALL: [End; 4] = [End::Done, End::Stopped, End::Failed, End::Limit];

    pub fn id(self) -> &'static str {
        match self {
            End::Done => "done",
            End::Stopped => "stopped",
            End::Failed => "failed",
            End::Limit => "limit",
        }
    }
}

const TITLE: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    pub title: String,
    pub end: End,
    pub at: u64,
}

impl Past {
    pub fn under_way(title: String, at: u64) -> Past {
        let end = End::Failed;
        Past { title, end, at }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Labels {
    pub saved: bool,
    pub listed: bool,
    pub pinned: bool,
    pub unread: bool,
    pub renamed: bool,
    pub restricted: bool,
    pub explicit_return: bool,
    pub project: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub labels: Labels,
    pub task: Option<String>,
    pub road: Road,
    pub id: Id,
    pub card: CardId,
    pub past: Option<Past>,
    pub profile: String,
    pub nowhere: Option<Nowhere>,
    pub gone: bool,
    pub resumed: Vec<(usize, Tier)>,
    pub left: Vec<String>,
    projects: Vec<PathBuf>,
    removing: bool,
    stuck: bool,
}

#[derive(Debug, Default)]
pub struct Kept {
    records: Vec<Record>,
    removed_from: Vec<String>,
    unreadable: bool,
}

impl Kept {
    pub fn count(&self) -> usize {
        self.records.len()
    }

    pub fn goes(record: &Record, working: &[String], profile: Option<&str>) -> bool {
        let at_work = (record.task.as_ref()).is_some_and(|task| working.contains(task));
        !at_work && profile.is_none_or(|profile| record.profile == profile)
    }

    pub fn removable(&self, working: &[String], profile: Option<&str>) -> usize {
        (self.records.iter())
            .filter(|record| Self::goes(record, working, profile))
            .count()
    }

    pub fn stuck(&self) -> usize {
        (self.records.iter()).filter(|record| record.stuck).count()
    }

    pub fn of(&self, task: &str) -> Option<&Record> {
        (self.records.iter())
            .find(|record| record.task.as_deref() == Some(task) && !record.removing)
    }

    pub fn had(&self, task: &str) -> bool {
        self.removed_from.iter().any(|each| each == task)
    }

    pub fn forget(&mut self, task: &str) {
        self.removed_from.retain(|each| each != task);
    }

    pub fn of_mut(&mut self, task: &str) -> Option<&mut Record> {
        (self.records.iter_mut())
            .find(|record| record.task.as_deref() == Some(task) && !record.removing)
    }

    fn hold_for(
        &mut self,
        task: Option<&str>,
        road: Road,
        id: Id,
        card: CardId,
        profile: &str,
        past: Option<Past>,
    ) {
        self.records.push(Record {
            labels: Labels::default(),
            task: task.map(String::from),
            road,
            id,
            card,
            past,
            profile: profile.to_string(),
            nowhere: None,
            gone: false,
            resumed: Vec::new(),
            left: Vec::new(),
            projects: Vec::new(),
            removing: false,
            stuck: false,
        });
    }

    pub fn hold(&mut self, task: &str, road: impl Into<Road>, id: Id, profile: &str, at: u64) {
        let under_way = Past::under_way(String::new(), at);
        self.hold_for(
            Some(task),
            road.into(),
            id,
            CardId::new(),
            profile,
            Some(under_way),
        );
    }

    pub fn saved(&self, id: &Id) -> bool {
        self.records.iter().any(|r| &r.id == id && r.labels.saved)
    }

    pub fn left(&self) -> Vec<(Id, Road, Past)> {
        let mut left: Vec<_> = (self.records.iter().rev())
            .filter(|record| record.task.is_none() && !record.removing)
            .filter_map(|record| {
                Some((record.id.clone(), record.road.clone(), record.past.clone()?))
            })
            .collect();
        left.sort_by_key(|(.., past)| std::cmp::Reverse(past.at));
        left
    }

    pub fn give(&mut self, id: &Id, task: &str) {
        for record in self.records.iter_mut().filter(|record| record.id == *id) {
            record.task = Some(task.to_string());
        }
    }

    pub fn listed(&self) -> impl Iterator<Item = &str> {
        (self.records.iter())
            .filter(|record| record.past.is_some() && !record.gone && !record.removing)
            .filter_map(|record| record.task.as_deref())
    }

    pub fn removing(&mut self, which: impl Fn(&Record) -> bool) -> Vec<(Id, Road)> {
        let removed_from = &mut self.removed_from;
        (self.records.iter_mut())
            .filter(|record| !record.removing && which(record))
            .map(|record| {
                record.removing = true;
                record.stuck = false;
                removed_from.extend(record.task.take());
                (record.id.clone(), record.road.clone())
            })
            .collect()
    }

    pub fn made(&mut self, task: &str, project: &Path) {
        let Some(record) = self.of_mut(task).filter(|_| is_project(project)) else {
            return;
        };
        if !record.projects.iter().any(|each| each == project) {
            record.projects.push(project.to_path_buf());
        }
    }

    pub fn switch(&mut self, task: &str, road: Road, id: Id) -> Option<(Id, Road, Vec<PathBuf>)> {
        let record = self.of_mut(task)?;
        Some((
            std::mem::replace(&mut record.id, id),
            std::mem::replace(&mut record.road, road),
            std::mem::take(&mut record.projects),
        ))
    }

    pub fn projects_of(&self, id: &Id) -> Vec<PathBuf> {
        (self.records.iter())
            .find(|record| record.id == *id)
            .map(|record| record.projects.clone())
            .unwrap_or_default()
    }

    pub fn card_of(&self, id: &Id) -> Option<CardId> {
        (self.records.iter())
            .find(|record| record.id == *id)
            .map(|record| record.card.clone())
    }

    pub fn cards(&self) -> Vec<CardId> {
        (self.records.iter())
            .filter(|record| record.past.is_some() && !record.removing)
            .map(|record| record.card.clone())
            .collect()
    }

    pub fn came_clean(&mut self, place: &str) -> Option<Option<String>> {
        let record = (self.records.iter_mut())
            .find(|record| record.left.iter().any(|each| each == place))?;
        record.left.retain(|each| each != place);
        Some(record.task.clone())
    }

    pub fn removed(&mut self, id: &Id, removed: bool) {
        match removed {
            true => self.records.retain(|record| record.id != *id),
            false => {
                for record in self.records.iter_mut().filter(|record| record.id == *id) {
                    record.removing = false;
                    record.stuck = true;
                }
            }
        }
    }

    pub fn read(&mut self, root: &Path) -> bool {
        let Ok(saved) = std::fs::read(root.join(INDEX)) else {
            return false;
        };
        let Ok(Value::Array(saved)) = serde_json::from_slice::<Value>(&saved) else {
            let aside = root.join(SET_ASIDE);
            let set = !aside.exists() && std::fs::rename(root.join(INDEX), aside).is_ok();
            self.unreadable = !set;
            log!("browser: the file of kept threads won't read, and is kept as it was");
            return false;
        };
        for each in &saved {
            let text = |key: &str| each.get(key).and_then(Value::as_str);
            let id = text("id").and_then(Id::parse);
            let cli =
                text("cli").and_then(|cli| Cli::ALL.into_iter().find(|each| each.id() == cli));
            let looped = (text("account").zip(text("model")))
                .filter(|(account, model)| !format!("{account}{model}").contains(char::is_control))
                .map(|(account, model)| Road::Loop {
                    account: account.into(),
                    model: model.into(),
                });
            let (Some(id), Some(road)) = (id, cli.map(Road::Program).or(looped)) else {
                continue;
            };
            if self.records.iter().any(|record| record.id == id) {
                continue;
            }
            let profile = text("profile").filter(|name| !name.contains(['/', '\\']));
            let card = text("card").and_then(CardId::parse).unwrap_or_default();
            self.hold_for(None, road, id, card, profile.unwrap_or_default(), None);
            if let Some(record) = self.records.last_mut() {
                let mark = |key: &str| each.get(key).and_then(Value::as_bool).unwrap_or_default();
                record.labels = Labels {
                    explicit_return: mark("explicit_return"),
                    saved: mark("saved") || mark("listed") || mark("pinned"),
                    listed: mark("listed"),
                    pinned: mark("pinned"),
                    unread: mark("unread"),
                    renamed: mark("renamed"),
                    restricted: mark("restricted"),
                    project: text("workspace")
                        .filter(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_owned),
                };
                record.projects = (each.get("projects").and_then(Value::as_array).into_iter())
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(PathBuf::from)
                    .filter(|path| is_project(path))
                    .collect();
            }
            let end =
                text("state").and_then(|end| End::ALL.into_iter().find(|each| each.id() == end));
            let at = each.get("ended").and_then(Value::as_u64);
            if let (Some(end), Some(at), Some(record)) = (end, at, self.records.last_mut()) {
                let title: String = (text("title").unwrap_or_default().chars())
                    .filter(|each| !each.is_control())
                    .take(TITLE)
                    .collect();
                record.past = Some(Past { title, end, at });
                let left = (each
                    .get("left")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten())
                .filter_map(Value::as_str)
                .filter(|name| super::wall::leftovers::is_name(name));
                record.left = left.map(String::from).collect();
            }
        }
        true
    }

    pub fn sweeps(&self, root: &Path) -> bool {
        !self.unreadable && !root.join(SET_ASIDE).exists()
    }

    pub fn write(&self, root: &Path) {
        if self.unreadable {
            return;
        }
        if self.records.is_empty() {
            _ = std::fs::remove_file(root.join(INDEX));
            _ = std::fs::remove_dir(root);
            return;
        }
        let saved: Vec<Value> = (self.records.iter())
            .map(|record| {
                let mut row = match &record.road {
                    Road::Program(cli) => json!({ "id": record.id.as_str(), "cli": cli.id() }),
                    Road::Loop { account, model } => {
                        json!({ "id": record.id.as_str(), "account": account, "model": model })
                    }
                };
                let projects: Vec<_> = (record.projects.iter())
                    .filter_map(|path| path.to_str())
                    .collect();
                if !projects.is_empty() {
                    row["projects"] = json!(projects);
                }
                let listed = record.task.is_some() && !record.gone && !record.removing;
                if let Some(past) = record.past.as_ref().filter(|_| listed) {
                    row["title"] = json!(past.title);
                    row["state"] = json!(past.end.id());
                    row["ended"] = json!(past.at);
                    row["profile"] = json!(record.profile);
                    row["card"] = json!(record.card.as_str());
                    for (key, on) in [
                        ("saved", record.labels.saved),
                        ("listed", record.labels.listed),
                        ("pinned", record.labels.pinned),
                        ("unread", record.labels.unread),
                        ("renamed", record.labels.renamed),
                        ("restricted", record.labels.restricted),
                        ("explicit_return", record.labels.explicit_return),
                    ] {
                        if on {
                            row[key] = json!(true);
                        }
                    }
                    if let Some(project) = &record.labels.project {
                        row["workspace"] = json!(project);
                    }
                    if !record.left.is_empty() {
                        row["left"] = json!(record.left);
                    }
                }
                row
            })
            .collect();
        _ = std::fs::create_dir_all(root);
        _ = super::clients::write_private(
            &root.join(INDEX),
            Value::from(saved).to_string().as_bytes(),
        );
    }
}

pub fn folder(root: &Path, id: &Id) -> PathBuf {
    root.join(id.as_str())
}

fn own_folder(root: &Path, id: &Id) -> Option<PathBuf> {
    let id = Id::parse(id.as_str())?;
    let folder = folder(root, &id);
    _ = std::fs::create_dir_all(&folder);
    let (root, folder) = (root.canonicalize().ok()?, folder.canonicalize().ok()?);
    (folder.parent() == Some(root.as_path()) && folder.is_dir()).then_some(folder)
}

pub fn is_project(path: &Path) -> bool {
    let (Some(projects), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return false;
    };
    let kept = project_name(Path::new(FOLDER)).unwrap_or_default();
    let named = (name.len().checked_sub(36)).is_some_and(|at| {
        name.is_char_boundary(at)
            && Id::parse(&name[at..]).is_some()
            && name[..at].ends_with(&format!("-{kept}-"))
    });
    path.is_absolute()
        && named
        && projects
            .file_name()
            .is_some_and(|each| each == super::wall::rules::PROJECTS_NAME)
        && !(path.to_str().unwrap_or_default().split(['/', '\\']))
            .any(|each| each == ".." || each == ".")
}

pub fn remove_projects(projects: &[PathBuf], root: &Path, id: &Id) -> bool {
    let mut gone = true;
    for project in projects.iter().filter(|project| is_project(project)) {
        let removed = match std::fs::symlink_metadata(project) {
            Ok(found) if found.is_dir() => std::fs::remove_dir_all(project).is_ok(),
            Ok(_) => std::fs::remove_file(project).is_ok(),
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        };
        gone &= removed;
    }
    if !gone {
        return false;
    }
    let Some(folder) = own_folder(root, id) else {
        return false;
    };
    std::fs::remove_dir_all(&folder).is_ok() || !folder.exists()
}

pub fn remove(cli: Cli, program: &Path, path: Option<&str>, root: &Path, id: &Id) -> bool {
    let Some(folder) = own_folder(root, id) else {
        return false;
    };
    let removed = match cli {
        Cli::Claude => claude_remove(program, path, root, &folder),
        Cli::Agy => true,
    };
    removed && (std::fs::remove_dir_all(&folder).is_ok() || !folder.exists())
}

fn claude_remove(program: &Path, path: Option<&str>, root: &Path, folder: &Path) -> bool {
    let mut command = crate::child::command(program);
    command
        .arg("purge")
        .arg(folder)
        .arg("--yes")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let Ok(mut child) = crate::child::spawn_low(&mut command) else {
        return false;
    };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < REMOVING => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                _ = child.kill();
                _ = child.wait();
                return false;
            }
        }
    };
    matches!(status.code(), Some(0 | 1))
}

pub fn remove_each<T: Send>(
    all: Vec<T>,
    at_once: usize,
    remove: impl Fn(&T) -> bool + Sync,
) -> Vec<(T, bool)> {
    let threads = at_once.clamp(1, all.len().max(1));
    let next = std::sync::Mutex::new(all.into_iter());
    let ended = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let work = || loop {
                let Some(each) = next.lock().unwrap().next() else {
                    break;
                };
                let removed = remove(&each);
                ended.lock().unwrap().push((each, removed));
            };
            _ = (std::thread::Builder::new().name("kept removal".into())).spawn_scoped(scope, work);
        }
    });
    let mut ended = ended.into_inner().unwrap();
    for each in next.into_inner().unwrap() {
        let removed = remove(&each);
        ended.push((each, removed));
    }
    ended
}

#[cfg(test)]
mod tests;
