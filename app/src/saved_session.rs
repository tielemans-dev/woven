use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use woven_session::backups;
pub use woven_session::backups::label;
use woven_session::spaces::{
    self, Agent, Archived, Bounds, ClosedWindow, Folder, Node, Session, Space, Tab, Window,
};

use crate::{bc, log, profile_dir};

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn file(dir: &Path) -> PathBuf {
    dir.join(spaces::FILE)
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

static READING: Mutex<Option<JoinHandle<Option<Session>>>> = Mutex::new(None);

pub fn start_reading() {
    let path = file(Path::new(&profile_dir()));
    let reading = std::thread::Builder::new()
        .name("session read".into())
        .spawn(move || read(&path));
    *lock(&READING) = reading.ok();
}

pub fn read(path: &Path) -> Option<Session> {
    let text = std::fs::read_to_string(path).ok()?;
    let session = Session::parse(&text);
    if session.is_none() {
        log!("browser: {} has no Spaces to restore", spaces::FILE);
    }
    session
}

pub fn take_read() -> Option<Session> {
    let reading = lock(&READING).take();
    let session = match reading {
        Some(reading) => reading.join().ok().flatten(),
        None => read(&file(Path::new(&profile_dir()))),
    };
    if let Some(session) = &session {
        *lock(&LATEST) = Some((Arc::new(session.clone()), None));
    }
    session
}

static LATEST: Mutex<Option<(Arc<Session>, Option<String>)>> = Mutex::new(None);

struct Writer {
    written: u64,
    given: u64,
    backups: BTreeMap<String, Vec<i64>>,
}

static WRITER: Mutex<Writer> = Mutex::new(Writer {
    written: 0,
    given: 0,
    backups: BTreeMap::new(),
});

pub struct Write {
    turn: u64,
    session: Arc<Session>,
    start: String,
}

pub fn took(session: Session, start: String) -> Write {
    let session = Arc::new(session);
    *lock(&LATEST) = Some((session.clone(), Some(start.clone())));
    let mut writer = lock(&WRITER);
    writer.given += 1;
    Write {
        turn: writer.given,
        session,
        start,
    }
}

pub type Backups = Vec<(String, Vec<i64>)>;

pub fn write(job: Write, dir: &Path) -> Backups {
    let mut writer = lock(&WRITER);
    if job.turn <= writer.written {
        return Vec::new();
    }
    writer.written = job.turn;
    if let Err(error) = woven_session::write_file(&file(dir), &job.session.to_text()) {
        log!("browser: couldn't keep the Spaces: {error}");
    }
    let now = now();
    let mut taken = Vec::new();
    for name in job.session.sidebar_profiles(&job.start) {
        let profile = dir.join(&name);
        let newest = writer.backups.get(&name).and_then(|times| times.first());
        if !profile.is_dir() || newest.is_some_and(|it| (now - it).abs() < backups::GAP_MS) {
            continue;
        }
        let sidebar = job.session.sidebar(&name, &job.start);
        let kept = backups::back_up(&backups::folder(&profile), Some(&sidebar), now, false);
        writer.backups.insert(name.clone(), kept.clone());
        taken.push((name, kept));
    }
    taken
}

pub fn list_backups(profile: &Path) -> Vec<i64> {
    backups::back_up(&backups::folder(profile), None, now(), false)
}

pub fn take_backup(profile: &Path, time: i64) -> (Option<Session>, Vec<i64>) {
    let name = (profile.file_name().and_then(|it| it.to_str())).unwrap_or_default();
    let folder = backups::folder(profile);
    let read = backups::read(&folder, time);
    let now_sidebar = (lock(&LATEST).as_ref())
        .map(|(session, start)| session.sidebar(name, start.as_deref().unwrap_or_default()));
    let kept = backups::back_up(&folder, now_sidebar.as_ref(), now(), true);
    lock(&WRITER).backups.insert(name.to_owned(), kept.clone());
    (read, kept)
}

pub struct ForCore {
    session: bc::bc_saved_session,
    _texts: Vec<CString>,
    _pages: Vec<Vec<*const c_char>>,
    _tabs: Vec<Vec<bc::bc_saved_tab>>,
    _folders: Vec<Vec<bc::bc_saved_folder>>,
    _saved: Vec<Box<bc::bc_saved_tab>>,
    _spaces: Vec<bc::bc_saved_space>,
    _windows: Vec<bc::bc_saved_window>,
    _archive: Vec<bc::bc_saved_archived>,
    _closed: Vec<bc::bc_saved_closed_window>,
}

#[derive(Default)]
struct Keep {
    texts: Vec<CString>,
    pages: Vec<Vec<*const c_char>>,
    tabs: Vec<Vec<bc::bc_saved_tab>>,
    folders: Vec<Vec<bc::bc_saved_folder>>,
    saved: Vec<Box<bc::bc_saved_tab>>,
}

impl Keep {
    fn text(&mut self, text: &str) -> *const c_char {
        if text.is_empty() {
            return std::ptr::null();
        }
        let text = CString::new(text.replace('\0', "")).unwrap_or_default();
        let pointer = text.as_ptr();
        self.texts.push(text);
        pointer
    }

    fn node(&mut self, node: &Node) -> bc::bc_saved_node {
        bc::bc_saved_node {
            id: self.text(&node.id),
            position: self.text(&node.position),
        }
    }

    fn tab(&mut self, tab: &Tab) -> bc::bc_saved_tab {
        let pages: Vec<*const c_char> = tab.history.iter().map(|page| self.text(page)).collect();
        let history = pages.as_ptr();
        let history_count = pages.len();
        self.pages.push(pages);
        bc::bc_saved_tab {
            history,
            history_count,
            current: tab.current,
            pinned_url: self.text(&tab.pinned_url),
            seen: tab.seen,
            name: self.text(&tab.name),
            icon: self.text(&tab.icon),
            split: tab.split,
            stacked: tab.stacked,
            split_name: self.text(&tab.split_name),
            split_icon: self.text(&tab.split_icon),
            share: tab.share,
            expanded: tab.expanded,
            focused: tab.focused,
            muted: tab.muted,
            folder: tab.folder,
            node: self.node(&tab.node),
            profile: self.text(&tab.profile),
            site: tab.site,
            session_storage: self.text(&tab.session_storage),
        }
    }

    fn tabs(&mut self, tabs: &[Tab]) -> (*const bc::bc_saved_tab, usize) {
        let list: Vec<bc::bc_saved_tab> = tabs.iter().map(|tab| self.tab(tab)).collect();
        let kept = (list.as_ptr(), list.len());
        self.tabs.push(list);
        kept
    }

    fn folders(&mut self, folders: &[Folder]) -> (*const bc::bc_saved_folder, usize) {
        let list: Vec<bc::bc_saved_folder> = (folders.iter())
            .map(|folder| bc::bc_saved_folder {
                name: self.text(&folder.name),
                icon: self.text(&folder.icon),
                open: folder.open,
                live: folder.live,
                folder: folder.folder,
                at: folder.at,
                node: self.node(&folder.node),
            })
            .collect();
        let kept = (list.as_ptr(), list.len());
        self.folders.push(list);
        kept
    }

    fn space(&mut self, space: &Space) -> bc::bc_saved_space {
        let (pinned, pinned_count) = self.tabs(&space.pinned);
        let (folders, folders_count) = self.folders(&space.folders);
        let (today, today_count) = self.tabs(&space.today);
        let (today_folders, today_folders_count) = self.folders(&space.today_folders);
        let (favorites, favorites_count) = self.tabs(&space.favorites);
        let agent = space.agent.as_ref();
        bc::bc_saved_space {
            name: self.text(&space.name),
            node: self.node(&space.node),
            has_color: space.color.is_some(),
            color: space.color.unwrap_or(0),
            icon: self.text(&space.icon),
            theme: self.text(&space.theme),
            touched: space.touched,
            pinned_open: space.pinned_open,
            profile: self.text(&space.profile),
            agent_id: agent.map_or(std::ptr::null(), |it| self.text(&it.id)),
            agent_name: agent.map_or(std::ptr::null(), |it| self.text(&it.name)),
            pinned,
            pinned_count,
            folders,
            folders_count,
            today,
            today_count,
            today_folders,
            today_folders_count,
            favorites,
            favorites_count,
            shown: space.shown,
            shown_favorite: space.shown_favorite,
            shown_own_favorite: space.shown_own_favorite,
        }
    }
}

impl ForCore {
    pub fn new(from: &Session) -> ForCore {
        let mut keep = Keep::default();
        let (favorites, favorites_count) = keep.tabs(&from.favorites);
        let spaces: Vec<_> = from.spaces.iter().map(|space| keep.space(space)).collect();
        let windows: Vec<_> = (from.windows.iter())
            .map(|window| bc::bc_saved_window {
                space: window.space,
                x: window.bounds.x,
                y: window.bounds.y,
                width: window.bounds.width,
                height: window.bounds.height,
                sidebar_width: window.sidebar_width,
                kept: keep.text(&window.kept),
                fullscreen: window.fullscreen,
                maximized: window.maximized,
            })
            .collect();
        let archive: Vec<_> = (from.archive.iter())
            .map(|row| {
                let saved = row.saved.as_ref().map(|tab| Box::new(keep.tab(tab)));
                let pointer = saved
                    .as_deref()
                    .map_or(std::ptr::null(), |it| it as *const _);
                keep.saved.extend(saved);
                bc::bc_saved_archived {
                    url: keep.text(&row.url),
                    title: keep.text(&row.title),
                    archived: row.archived,
                    little: row.little,
                    space: keep.text(&row.space),
                    reopens: row.reopens,
                    profile: keep.text(&row.profile),
                    saved: pointer,
                    index: row.index,
                }
            })
            .collect();
        let closed: Vec<_> = (from.closed_windows.iter())
            .map(|window| bc::bc_saved_closed_window {
                closed: window.closed,
                space: keep.text(&window.space),
                tab: keep.text(&window.tab),
                x: window.bounds.x,
                y: window.bounds.y,
                width: window.bounds.width,
                height: window.bounds.height,
                sidebar_width: window.sidebar_width,
                fullscreen: window.fullscreen,
                maximized: window.maximized,
                profile: keep.text(&window.profile),
            })
            .collect();
        let session = bc::bc_saved_session {
            favorites,
            favorites_count,
            spaces: spaces.as_ptr(),
            spaces_count: spaces.len(),
            windows: windows.as_ptr(),
            windows_count: windows.len(),
            archive: archive.as_ptr(),
            archive_count: archive.len(),
            closed_windows: closed.as_ptr(),
            closed_windows_count: closed.len(),
            favorites_scope: from.favorites_scope,
            kept: keep.text(&from.kept),
            last_id: from.last_id,
            start_profile: std::ptr::null(),
        };
        ForCore {
            session,
            _texts: keep.texts,
            _pages: keep.pages,
            _tabs: keep.tabs,
            _folders: keep.folders,
            _saved: keep.saved,
            _spaces: spaces,
            _windows: windows,
            _archive: archive,
            _closed: closed,
        }
    }

    pub fn get(&self) -> &bc::bc_saved_session {
        &self.session
    }
}

fn text(text: *const c_char) -> String {
    match text.is_null() {
        true => String::new(),
        false => unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned(),
    }
}

fn each<'a, T>(items: *const T, count: usize) -> &'a [T] {
    match items.is_null() || count == 0 {
        true => &[],
        false => unsafe { std::slice::from_raw_parts(items, count) },
    }
}

fn node(from: &bc::bc_saved_node) -> Node {
    Node {
        id: text(from.id),
        position: text(from.position),
    }
}

fn tab(from: &bc::bc_saved_tab) -> Tab {
    Tab {
        history: each(from.history, from.history_count)
            .iter()
            .map(|page| text(*page))
            .collect(),
        current: from.current,
        pinned_url: text(from.pinned_url),
        seen: from.seen,
        name: text(from.name),
        icon: text(from.icon),
        split: from.split,
        stacked: from.stacked,
        split_name: text(from.split_name),
        split_icon: text(from.split_icon),
        share: from.share,
        expanded: from.expanded,
        focused: from.focused,
        muted: from.muted,
        folder: from.folder,
        node: node(&from.node),
        profile: text(from.profile),
        site: from.site,
        session_storage: text(from.session_storage),
    }
}

fn tabs(items: *const bc::bc_saved_tab, count: usize) -> Vec<Tab> {
    each(items, count).iter().map(tab).collect()
}

fn folders(items: *const bc::bc_saved_folder, count: usize) -> Vec<Folder> {
    (each(items, count).iter())
        .map(|from| Folder {
            name: text(from.name),
            icon: text(from.icon),
            open: from.open,
            live: from.live,
            folder: from.folder,
            at: from.at,
            node: node(&from.node),
        })
        .collect()
}

pub fn from_core(from: &bc::bc_saved_session) -> (Session, String) {
    let spaces = (each(from.spaces, from.spaces_count).iter())
        .map(|space| Space {
            name: text(space.name),
            node: node(&space.node),
            color: space.has_color.then_some(space.color),
            icon: text(space.icon),
            theme: text(space.theme),
            touched: space.touched,
            profile: text(space.profile),
            agent: Some(text(space.agent_id))
                .filter(|id| !id.is_empty())
                .map(|id| Agent {
                    id,
                    name: text(space.agent_name),
                }),
            pinned_open: space.pinned_open,
            pinned: tabs(space.pinned, space.pinned_count),
            folders: folders(space.folders, space.folders_count),
            today: tabs(space.today, space.today_count),
            today_folders: folders(space.today_folders, space.today_folders_count),
            favorites: tabs(space.favorites, space.favorites_count),
            shown: space.shown,
            shown_favorite: space.shown_favorite,
            shown_own_favorite: space.shown_own_favorite,
        })
        .collect();
    let bounds = |x, y, width, height| Bounds::new(x, y, width, height);
    let session = Session {
        favorites: tabs(from.favorites, from.favorites_count),
        spaces,
        windows: (each(from.windows, from.windows_count).iter())
            .map(|window| Window {
                space: window.space,
                bounds: bounds(window.x, window.y, window.width, window.height),
                sidebar_width: window.sidebar_width,
                kept: text(window.kept),
                fullscreen: window.fullscreen,
                maximized: window.maximized,
            })
            .collect(),
        archive: (each(from.archive, from.archive_count).iter())
            .map(|row| Archived {
                url: text(row.url),
                title: text(row.title),
                archived: row.archived,
                little: row.little,
                space: text(row.space),
                reopens: row.reopens,
                profile: text(row.profile),
                saved: (!row.saved.is_null()).then(|| tab(unsafe { &*row.saved })),
                index: row.index,
            })
            .collect(),
        closed_windows: (each(from.closed_windows, from.closed_windows_count).iter())
            .map(|window| ClosedWindow {
                closed: window.closed,
                space: text(window.space),
                tab: text(window.tab),
                bounds: bounds(window.x, window.y, window.width, window.height),
                sidebar_width: window.sidebar_width,
                fullscreen: window.fullscreen,
                maximized: window.maximized,
                profile: text(window.profile),
            })
            .collect(),
        favorites_scope: from.favorites_scope,
        kept: text(from.kept),
        last_id: from.last_id,
    };
    (session, text(from.start_profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_crosses_to_the_core_and_back_as_it_was() {
        let text = r#"{
          "favorites": [{"history": ["YQ==", "Yg=="], "current": 1, "site": 3}],
          "spaces": [{
            "name": "Home", "id": "6ba7b810-9dad-41d1-80b4-00c04fd430c8", "position": "AA",
            "color": 255, "agent": {"id": "claude", "name": "Claude"},
            "pinned": [{"folder": "F", "live": "pull-requests"},
                       {"history": ["Yw=="], "pinned_url": "https://a.example/"}],
            "today": [{"history": ["ZA=="], "seen": 5.5, "split": true, "split_name": "S",
                       "today_folder": 0}],
            "today_folders": [{"folder": "Read", "open": false}],
            "favorites": [{"history": ["ZQ=="]}], "shown_own_favorite": 0,
            "shown": 1, "shown_favorite": 0
          }],
          "windows": [{"space": 0, "bounds": [1, 2, 3, 4], "kept": "k", "maximized": true}],
          "kept": "session",
          "archive": [{"url": "https://b.example/", "title": "B", "archived": 9,
                       "saved": {"history": ["Zg=="]}, "index": 2, "reopens": true}],
          "closed_windows": [{"closed": 7, "space": "s", "tab": "t", "bounds": [5, 6, 7, 8]}],
          "last_id": "99",
          "settings": {"favorites_scope": "space"}
        }"#;
        let session = Session::parse(text).unwrap();
        let for_core = ForCore::new(&session);
        let (back, start) = from_core(for_core.get());
        assert_eq!(back, session);
        assert_eq!(start, "");
    }
}
