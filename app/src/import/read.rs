use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

use super::extensions::Extension;
use super::found::{Address, Failed, Found, FromProfile, Node, Page, Space, SpaceFrom, Tab};
use super::sources::{Family, Profile, Source};
use super::{chromium, firefox, safari};

pub const BAR_ROWS: usize = 12;

pub const HISTORY_DAYS: u64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Spaces,
    Favorites,
    Bookmarks,
    OpenTabs,
    ReadingList,
    History,
    Addresses,
    Extensions,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Spaces => "Spaces",
            Kind::Favorites => "Favorites",
            Kind::Bookmarks => "Bookmarks",
            Kind::OpenTabs => "Open tabs",
            Kind::Addresses => "Addresses",
            Kind::ReadingList => "Reading List",
            Kind::History => "History",
            Kind::Extensions => "Extensions",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReadError {
    NoAccess,
    Failed(String),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::NoAccess => f.write_str("the system doesn't let this app read them"),
            ReadError::Failed(error) => f.write_str(error),
        }
    }
}

impl From<std::io::Error> for ReadError {
    fn from(error: std::io::Error) -> ReadError {
        match error.kind() {
            std::io::ErrorKind::PermissionDenied => ReadError::NoAccess,
            _ => ReadError::Failed(error.to_string()),
        }
    }
}

impl From<rusqlite::Error> for ReadError {
    fn from(error: rusqlite::Error) -> ReadError {
        ReadError::Failed(error.to_string())
    }
}

impl From<String> for ReadError {
    fn from(error: String) -> ReadError {
        ReadError::Failed(error)
    }
}

pub fn kinds(source: &Source) -> &'static [Kind] {
    match (source.browser.family, super::sidebar::has(source)) {
        (Family::Chromium, true) if source.browser.name == "Arc" => &[
            Kind::Spaces,
            Kind::OpenTabs,
            Kind::Favorites,
            Kind::History,
            Kind::Addresses,
            Kind::Extensions,
        ],
        (Family::Chromium, true) => &[
            Kind::Spaces,
            Kind::OpenTabs,
            Kind::Favorites,
            Kind::Bookmarks,
            Kind::History,
            Kind::Addresses,
            Kind::Extensions,
        ],
        (Family::Firefox, true) => &[
            Kind::Spaces,
            Kind::OpenTabs,
            Kind::Favorites,
            Kind::Bookmarks,
            Kind::History,
        ],
        (Family::Safari, _) => &[Kind::Bookmarks, Kind::ReadingList, Kind::History],
        (Family::Firefox, false) => &[Kind::Bookmarks, Kind::History],
        (Family::Chromium, false) => &[
            Kind::Bookmarks,
            Kind::OpenTabs,
            Kind::History,
            Kind::Addresses,
            Kind::Extensions,
        ],
    }
}

pub fn has_any(source: &Source) -> bool {
    let files: &[&str] = match source.browser.family {
        Family::Chromium => &["Bookmarks", "History"],
        Family::Firefox => &["places.sqlite"],
        Family::Safari => return true,
    };
    super::sidebar::has(source)
        || (source.profiles.iter())
            .any(|profile| files.iter().any(|file| profile.path.join(file).is_file()))
}

pub fn read(source: &Source, picked: &[Kind], now: SystemTime) -> Result<Found, ReadError> {
    let mut found = Found::default();
    let wants = |kind| picked.contains(&kind);
    let sidebar = super::sidebar::has(source);
    let from_sidebar: Vec<Kind> = [Kind::Spaces, Kind::OpenTabs, Kind::Favorites]
        .into_iter()
        .filter(|kind| wants(*kind))
        .collect();
    let read_sidebar = match sidebar && !from_sidebar.is_empty() {
        false => None,
        true => match super::sidebar::read(source) {
            Ok(read) => read,
            Err(ReadError::NoAccess) => return Err(ReadError::NoAccess),
            Err(ReadError::Failed(error)) => {
                fail(&mut found, None, &from_sidebar, &error);
                None
            }
        },
    };
    if let Some(mut sidebar) = read_sidebar {
        keep_spaces(&mut sidebar, picked);
        found.spaces = sidebar.spaces;
        found.link_rules = sidebar.link_rules;
        found.link_otherwise = sidebar.link_otherwise;
        found.profiles = sidebar.profiles;
        found.left_out = sidebar.left_out;
        found.note = sidebar.note;
        if wants(Kind::Favorites) {
            found.favorites = sidebar.favorites;
        }
    }
    found.note = found.note.or_else(|| super::sidebar::note(source));
    let name = source.browser.name;
    let since = now
        .checked_sub(Duration::from_secs(HISTORY_DAYS * 24 * 60 * 60))
        .unwrap_or(UNIX_EPOCH);
    let picked: Vec<Kind> = (picked.iter().copied())
        .filter(|kind| !sidebar || *kind != Kind::OpenTabs)
        .collect();
    let family = source.browser.family;
    for profile in &source.profiles {
        let read = match read_profile(family, &profile.path, &picked, since) {
            Ok(read) => read,
            Err(ReadError::NoAccess) => return Err(ReadError::NoAccess),
            Err(ReadError::Failed(_)) => {
                let mut read = Read::default();
                for kinds in apart(&picked) {
                    match read_profile(family, &profile.path, &kinds, since) {
                        Ok(more) => read.add(more),
                        Err(ReadError::NoAccess) => return Err(ReadError::NoAccess),
                        Err(ReadError::Failed(error)) => {
                            fail(&mut found, Some(&profile.name), &kinds, &error)
                        }
                    }
                }
                read
            }
        };
        let from = from(profile);
        if !read.pinned.is_empty() || !read.today.is_empty() {
            found.spaces.push(Space {
                from: SpaceFrom::Bookmarks,
                name: if source.profiles.len() == 1 {
                    name.into()
                } else {
                    format!("{name} – {}", profile.name)
                },
                profile: from.clone(),
                icon: String::new(),
                theme: None,
                pinned: read.pinned,
                today: read.today,
            });
        }
        if !read.pages.is_empty() {
            found.history.push((from.clone(), read.pages));
        }
        if !read.addresses.is_empty() {
            found.addresses.push((from, read.addresses));
        }
        for extension in read.extensions {
            match found
                .extensions
                .iter_mut()
                .find(|each| each.id == extension.id)
            {
                Some(each) => each.pinned |= extension.pinned,
                None => found.extensions.push(extension),
            }
        }
    }
    Ok(found)
}

fn read_profile(
    family: Family,
    path: &Path,
    picked: &[Kind],
    since: SystemTime,
) -> Result<Read, ReadError> {
    match family {
        Family::Chromium => chromium::read(path, picked, since),
        Family::Firefox => firefox::read(path, picked, since),
        Family::Safari => safari::read(path, picked, since),
    }
}

fn apart(picked: &[Kind]) -> Vec<Vec<Kind>> {
    let together = [Kind::Bookmarks, Kind::ReadingList];
    let mut kinds: Vec<Vec<Kind>> = (picked.iter())
        .filter(|kind| !together.contains(kind))
        .map(|kind| vec![*kind])
        .collect();
    let shared: Vec<Kind> = (together.into_iter())
        .filter(|kind| picked.contains(kind))
        .collect();
    if !shared.is_empty() {
        kinds.insert(0, shared);
    }
    kinds
}

fn fail(found: &mut Found, profile: Option<&str>, kinds: &[Kind], error: &str) {
    for &kind in kinds {
        found.failed.push(Failed {
            profile: profile.map(str::to_string),
            kind,
            error: error.into(),
        });
    }
}

pub fn keep(found: &Found, source: &Source, picked: &[Kind]) -> Option<Found> {
    let wants = |kind| picked.contains(&kind);
    if source.browser.family == Family::Safari && wants(Kind::Bookmarks) != wants(Kind::ReadingList)
    {
        return None;
    }
    let mut found = found.clone();
    keep_spaces(&mut found, picked);
    if !wants(Kind::Favorites) {
        found.favorites.clear();
    }
    if !wants(Kind::History) {
        found.history.clear();
    }
    if !wants(Kind::Addresses) {
        found.addresses.clear();
    }
    if !wants(Kind::Extensions) {
        found.extensions.clear();
    }
    found.failed.retain(|failed| wants(failed.kind));
    Some(found)
}

fn keep_spaces(found: &mut Found, picked: &[Kind]) {
    let wants = |kind| picked.contains(&kind);
    let spaces = wants(Kind::Spaces);
    let bookmarks = wants(Kind::Bookmarks) || wants(Kind::ReadingList);
    for space in &mut found.spaces {
        let pinned = match space.from {
            SpaceFrom::Sidebar => spaces,
            SpaceFrom::Bookmarks => bookmarks,
        };
        if !pinned {
            space.pinned.clear();
        }
        if !wants(Kind::OpenTabs) {
            space.today.clear();
        }
    }
    found.spaces.retain(|space| match space.from {
        SpaceFrom::Sidebar => spaces || !space.today.is_empty(),
        SpaceFrom::Bookmarks => !space.pinned.is_empty() || !space.today.is_empty(),
    });
    if !spaces {
        found.link_rules.clear();
        found.link_otherwise = None;
    }
    if !(spaces || wants(Kind::OpenTabs) || wants(Kind::Favorites)) {
        found.left_out.clear();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub spaces: usize,
    pub pinned: usize,
    pub folders: usize,
    pub link_rules: usize,
    pub favorites: usize,
    pub bookmarks: usize,
    pub bookmark_folders: usize,
    pub open_tabs: usize,
    pub reading_list: usize,
    pub pages: usize,
    pub addresses: usize,
    pub extensions: usize,
}

fn count(nodes: &[Node], tally: &mut (usize, usize)) {
    for node in nodes {
        match node {
            Node::Tab(_) => tally.0 += 1,
            Node::Split(split) => tally.0 += split.tabs.len(),
            Node::Folder { children, .. } => {
                tally.1 += 1;
                count(children, tally);
            }
        }
    }
}

pub fn tally(found: &Found, source: &Source) -> Tally {
    let mut tally = Tally {
        link_rules: found.link_rules.len() + usize::from(found.link_otherwise.is_some()),
        favorites: found.favorites.iter().map(|(_, tabs)| tabs.len()).sum(),
        pages: found.history.iter().map(|(_, pages)| pages.len()).sum(),
        addresses: found.addresses.iter().map(|(_, each)| each.len()).sum(),
        extensions: found
            .extensions
            .iter()
            .filter(|each| !each.blocks_ads())
            .count(),
        ..Tally::default()
    };
    let safari = source.browser.family == Family::Safari;
    for space in &found.spaces {
        let mut pinned = &space.pinned[..];
        if safari
            && let Some((Node::Folder { name, children }, rest)) = pinned.split_last()
            && name == "Reading List"
        {
            tally.reading_list += children.len();
            pinned = rest;
        }
        let mut counted = (0, 0);
        count(pinned, &mut counted);
        match space.from {
            SpaceFrom::Sidebar => {
                tally.spaces += 1;
                (tally.pinned, tally.folders) =
                    (tally.pinned + counted.0, tally.folders + counted.1);
            }
            SpaceFrom::Bookmarks => {
                tally.bookmarks += counted.0;
                tally.bookmark_folders += counted.1;
            }
        }
        tally.open_tabs += space.today.len();
    }
    tally
}

pub fn bar_name(family: Family) -> &'static str {
    match family {
        Family::Chromium => "Bookmarks Bar",
        Family::Firefox => "Bookmarks Toolbar",
        Family::Safari => "Favorites Bar",
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Folder {
    profile: FromProfile,
    name: Option<String>,
    occurrence: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub folder: Folder,
    pub label: String,
    pub counts: (usize, usize),
}

fn identify(
    profile: &FromProfile,
    node: &Node,
    seen: &mut std::collections::HashMap<String, usize>,
) -> Folder {
    let (name, occurrence) = match node {
        Node::Folder { name, .. } => {
            let at = seen.entry(name.clone()).or_default();
            *at += 1;
            (Some(name.clone()), *at)
        }
        Node::Tab(_) | Node::Split(_) => (None, 0),
    };
    Folder {
        profile: profile.clone(),
        name,
        occurrence,
    }
}

pub fn folders(found: &Found, source: &Source) -> Vec<Choice> {
    let mut choices: Vec<Choice> = Vec::new();
    let bar = bar_name(source.browser.family);
    for space in &found.spaces {
        if space.from != SpaceFrom::Bookmarks {
            continue;
        }
        let mut seen = std::collections::HashMap::new();
        let mut bar_index: Option<usize> = None;
        let has_bar = space
            .pinned
            .iter()
            .any(|n| !matches!(n, Node::Folder { .. }));
        let mut nodes = &space.pinned[..];
        if source.browser.family == Family::Safari
            && matches!(nodes.last(),Some(Node::Folder{name,..}) if name=="Reading List")
        {
            nodes = &nodes[..nodes.len() - 1];
        }
        for node in nodes {
            let folder = identify(&space.profile, node, &mut seen);
            if folder.name.is_none() {
                if let Some(index) = bar_index {
                    count(std::slice::from_ref(node), &mut choices[index].counts);
                    continue;
                }
                bar_index = Some(choices.len());
            }
            let mut label = folder.name.as_deref().unwrap_or(bar).to_owned();
            if folder.name.as_deref() == Some(bar) && has_bar {
                label.push_str(" (folder)");
            }
            if folder.occurrence > 1 {
                label.push_str(&format!(" ({})", folder.occurrence));
            }
            if source.profiles.len() > 1 {
                label = format!("{} · {label}", space.name);
            }
            let mut counts = (0, 0);
            count(std::slice::from_ref(node), &mut counts);
            choices.push(Choice {
                folder,
                label,
                counts,
            });
        }
    }
    choices
}

pub fn leave_out(found: &mut Found, left_out: &std::collections::HashSet<Folder>) {
    if left_out.is_empty() {
        return;
    }
    for space in &mut found.spaces {
        if space.from != SpaceFrom::Bookmarks {
            continue;
        }
        let mut seen = std::collections::HashMap::new();
        space
            .pinned
            .retain(|node| !left_out.contains(&identify(&space.profile, node, &mut seen)));
    }
    found.spaces.retain(|space| {
        space.from == SpaceFrom::Sidebar || !space.pinned.is_empty() || !space.today.is_empty()
    });
}

#[derive(Default)]
pub struct Read {
    pub pinned: Vec<Node>,
    pub today: Vec<Tab>,
    pub pages: Vec<Page>,
    pub addresses: Vec<Address>,
    pub extensions: Vec<Extension>,
}

impl Read {
    fn add(&mut self, more: Read) {
        self.pinned.extend(more.pinned);
        self.today.extend(more.today);
        self.pages.extend(more.pages);
        self.addresses.extend(more.addresses);
        self.extensions.extend(more.extensions);
    }
}

pub(super) fn from(profile: &Profile) -> FromProfile {
    if profile.default {
        FromProfile::Default
    } else {
        FromProfile::Custom(profile.dir.clone())
    }
}

pub fn pinned(bar: Option<(String, Vec<Node>)>, folders: Vec<(String, Vec<Node>)>) -> Vec<Node> {
    let mut pinned = Vec::new();
    if let Some((name, children)) = bar.filter(|(_, children)| !children.is_empty()) {
        if children.len() <= BAR_ROWS {
            pinned = children;
        } else {
            pinned.push(Node::Folder { name, children });
        }
    }
    for (name, children) in folders {
        if !children.is_empty() {
            pinned.push(Node::Folder { name, children });
        }
    }
    pinned
}

pub fn folder_name(name: &str) -> String {
    match name.trim() {
        "" => "Folder".into(),
        name => name.into(),
    }
}

pub struct Copy {
    dir: PathBuf,
    pub path: PathBuf,
}

impl Copy {
    pub fn of(path: &Path) -> Result<Copy, ReadError> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ilo-import-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let copy = Copy {
            path: dir.join(path.file_name().unwrap_or_default()),
            dir,
        };
        std::fs::copy(path, &copy.path)?;
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        let wal = PathBuf::from(wal);
        if wal.is_file() {
            let mut to = copy.path.as_os_str().to_owned();
            to.push("-wal");
            std::fs::copy(&wal, to)?;
        }
        Ok(copy)
    }

    pub fn open(&self) -> Result<rusqlite::Connection, ReadError> {
        Ok(rusqlite::Connection::open(&self.path)?)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

pub fn micros(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_micros() as i64)
}
