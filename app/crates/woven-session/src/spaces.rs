use std::collections::HashMap;

use serde_json::{Map, Value, json};

pub use crate::settings::SPACES_FILE as FILE;

pub const FAVORITES_EVERY: i32 = 0;
pub const FAVORITES_PROFILE: i32 = 1;
pub const FAVORITES_SPACE: i32 = 2;

pub const LIVE_PULL_REQUESTS: i32 = 1;

pub const KEPT_MOST: usize = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub id: String,
    pub position: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub history: Vec<String>,
    pub current: i32,
    pub pinned_url: String,
    pub seen: f64,
    pub name: String,
    pub icon: String,
    pub split: bool,
    pub stacked: bool,
    pub split_name: String,
    pub split_icon: String,
    pub share: f64,
    pub expanded: bool,
    pub focused: bool,
    pub muted: bool,
    pub folder: i32,
    pub node: Node,
    pub profile: String,
    pub site: i32,
    pub session_storage: String,
}

impl Default for Tab {
    fn default() -> Self {
        Tab {
            history: Vec::new(),
            current: 0,
            pinned_url: String::new(),
            seen: 0.,
            name: String::new(),
            icon: String::new(),
            split: false,
            stacked: false,
            split_name: String::new(),
            split_icon: String::new(),
            share: 0.,
            expanded: false,
            focused: false,
            muted: false,
            folder: -1,
            node: Node::default(),
            profile: String::new(),
            site: 0,
            session_storage: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub icon: String,
    pub open: bool,
    pub live: i32,
    pub folder: i32,
    pub at: usize,
    pub node: Node,
}

impl Default for Folder {
    fn default() -> Self {
        Folder {
            name: String::new(),
            icon: String::new(),
            open: true,
            live: 0,
            folder: -1,
            at: 0,
            node: Node::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub name: String,
    pub node: Node,
    pub color: Option<u32>,
    pub icon: String,
    pub theme: String,
    pub touched: bool,
    pub profile: String,
    pub agent: Option<Agent>,
    pub pinned_open: bool,
    pub pinned: Vec<Tab>,
    pub folders: Vec<Folder>,
    pub today: Vec<Tab>,
    pub today_folders: Vec<Folder>,
    pub favorites: Vec<Tab>,
    pub shown: i32,
    pub shown_favorite: i32,
    pub shown_own_favorite: i32,
}

impl Default for Space {
    fn default() -> Self {
        Space {
            name: String::new(),
            node: Node::default(),
            color: None,
            icon: String::new(),
            theme: String::new(),
            touched: true,
            profile: String::new(),
            agent: None,
            pinned_open: true,
            pinned: Vec::new(),
            folders: Vec::new(),
            today: Vec::new(),
            today_folders: Vec::new(),
            favorites: Vec::new(),
            shown: -1,
            shown_favorite: -1,
            shown_own_favorite: -1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Bounds {
        let size = |at: i32, size: i32| match at > 0 {
            true => size.clamp(0, i32::MAX - at),
            false => size.max(0),
        };
        Bounds {
            x,
            y,
            width: size(x, width),
            height: size(y, height),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    fn read(value: Option<&Value>) -> Bounds {
        let Some(list) = value.and_then(Value::as_array).filter(|it| it.len() == 4) else {
            return Bounds::default();
        };
        let numbers: Vec<i32> = list.iter().filter_map(whole).collect();
        match numbers[..] {
            [x, y, width, height] => Bounds::new(x, y, width, height),
            _ => Bounds::default(),
        }
    }

    fn write(&self, to: &mut Map<String, Value>) {
        if !self.is_empty() {
            to.insert(
                "bounds".into(),
                json!([self.x, self.y, self.width, self.height]),
            );
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub space: i32,
    pub bounds: Bounds,
    pub sidebar_width: f64,
    pub kept: String,
    pub fullscreen: bool,
    pub maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Archived {
    pub url: String,
    pub title: String,
    pub archived: f64,
    pub little: bool,
    pub space: String,
    pub reopens: bool,
    pub profile: String,
    pub saved: Option<Tab>,
    pub index: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClosedWindow {
    pub closed: f64,
    pub space: String,
    pub tab: String,
    pub bounds: Bounds,
    pub sidebar_width: f64,
    pub fullscreen: bool,
    pub maximized: bool,
    pub profile: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub favorites: Vec<Tab>,
    pub spaces: Vec<Space>,
    pub windows: Vec<Window>,
    pub archive: Vec<Archived>,
    pub closed_windows: Vec<ClosedWindow>,
    pub favorites_scope: i32,
    pub kept: String,
    pub last_id: u64,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            favorites: Vec::new(),
            spaces: Vec::new(),
            windows: Vec::new(),
            archive: Vec::new(),
            closed_windows: Vec::new(),
            favorites_scope: FAVORITES_PROFILE,
            kept: String::new(),
            last_id: 0,
        }
    }
}

fn whole(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|it| i32::try_from(it).ok())
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn flag(object: &Map<String, Value>, key: &str) -> Option<bool> {
    object.get(key).and_then(Value::as_bool)
}

fn int(object: &Map<String, Value>, key: &str) -> Option<i32> {
    object.get(key).and_then(whole)
}

fn number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    object.get(key).and_then(Value::as_f64)
}

pub fn kept(text: &str) -> String {
    match text.len() > KEPT_MOST {
        true => String::new(),
        false => text.to_owned(),
    }
}

fn scope_name(scope: i32) -> &'static str {
    match scope {
        FAVORITES_EVERY => "every",
        FAVORITES_SPACE => "space",
        _ => "profile",
    }
}

fn scope_from(name: &str) -> i32 {
    match name {
        "every" => FAVORITES_EVERY,
        "space" => FAVORITES_SPACE,
        _ => FAVORITES_PROFILE,
    }
}

impl Node {
    fn read(object: &Map<String, Value>) -> Node {
        Node {
            id: text(object, "id").unwrap_or_default(),
            position: text(object, "position").unwrap_or_default(),
        }
    }

    pub fn is_valid(&self) -> bool {
        !self.id.is_empty() && !self.position.is_empty()
    }

    fn write(&self, to: &mut Map<String, Value>) {
        if self.is_valid() {
            to.insert("id".into(), self.id.as_str().into());
            to.insert("position".into(), self.position.as_str().into());
        }
    }
}

impl Tab {
    pub fn read(value: &Value) -> Option<Tab> {
        let object = value.as_object()?;
        let history = object.get("history")?.as_array()?;
        let history: Vec<String> = (history.iter())
            .map(|page| page.as_str().map(str::to_owned))
            .collect::<Option<_>>()?;
        let current = int(object, "current").unwrap_or(0);
        if current < 0 || current as usize >= history.len() {
            return None;
        }
        let split = flag(object, "split").unwrap_or(false);
        let in_split = |key| text(object, key).filter(|_| split).unwrap_or_default();
        Some(Tab {
            history,
            current,
            pinned_url: text(object, "pinned_url").unwrap_or_default(),
            seen: number(object, "seen").unwrap_or(0.),
            name: text(object, "name").unwrap_or_default(),
            icon: text(object, "icon").unwrap_or_default(),
            split,
            stacked: split && flag(object, "stacked").unwrap_or(false),
            split_name: in_split("split_name"),
            split_icon: in_split("split_icon"),
            share: number(object, "share").unwrap_or(0.),
            expanded: flag(object, "expanded").unwrap_or(false),
            focused: flag(object, "focused").unwrap_or(false),
            muted: flag(object, "muted").unwrap_or(false),
            folder: -1,
            node: Node::default(),
            profile: text(object, "profile").unwrap_or_default(),
            site: int(object, "site").unwrap_or(0).max(0),
            session_storage: text(object, "session_storage").unwrap_or_default(),
        })
    }

    fn write(&self) -> Map<String, Value> {
        let mut to = Map::new();
        to.insert("history".into(), json!(self.history));
        to.insert("current".into(), self.current.into());
        let mut put = |key: &str, on: bool, value: Value| {
            if on {
                to.insert(key.into(), value);
            }
        };
        put(
            "pinned_url",
            !self.pinned_url.is_empty(),
            json!(self.pinned_url),
        );
        put("seen", self.seen != 0., json!(self.seen));
        put("name", !self.name.is_empty(), json!(self.name));
        put("icon", !self.icon.is_empty(), json!(self.icon));
        put("split", self.split, json!(true));
        put("stacked", self.stacked, json!(true));
        put(
            "split_name",
            !self.split_name.is_empty(),
            json!(self.split_name),
        );
        put(
            "split_icon",
            !self.split_icon.is_empty(),
            json!(self.split_icon),
        );
        put("share", self.share != 0., json!(self.share));
        put("expanded", self.expanded, json!(true));
        put("muted", self.muted, json!(true));
        put("focused", self.focused, json!(true));
        put("profile", !self.profile.is_empty(), json!(self.profile));
        put("site", self.site != 0, json!(self.site));
        let storage = &self.session_storage;
        put("session_storage", !storage.is_empty(), json!(storage));
        self.node.write(&mut to);
        to
    }
}

fn read_tabs(list: Option<&Value>) -> (Vec<Tab>, Vec<i32>) {
    let mut tabs = Vec::new();
    let mut at = Vec::new();
    for value in list.and_then(Value::as_array).into_iter().flatten() {
        let tab = Tab::read(value);
        at.push(tab.as_ref().map_or(-1, |_| tabs.len() as i32));
        tabs.extend(tab);
    }
    (tabs, at)
}

fn write_tabs(tabs: &[Tab]) -> Vec<Value> {
    tabs.iter().map(|tab| Value::Object(tab.write())).collect()
}

fn moved(index: i32, at: &[i32]) -> i32 {
    usize::try_from(index)
        .ok()
        .and_then(|index| at.get(index).copied())
        .unwrap_or(-1)
}

fn folder_row(folder: &Folder) -> Map<String, Value> {
    let mut row = Map::new();
    row.insert("folder".into(), folder.name.as_str().into());
    row.insert("open".into(), folder.open.into());
    if !folder.icon.is_empty() {
        row.insert("icon".into(), folder.icon.as_str().into());
    }
    folder.node.write(&mut row);
    row
}

fn write_parent(folders: &[Folder], folder: i32, to: &mut Map<String, Value>) {
    let parent = usize::try_from(folder).ok().and_then(|at| folders.get(at));
    if let Some(parent) = parent.filter(|it| !it.node.id.is_empty()) {
        to.insert("parent".into(), parent.node.id.as_str().into());
    }
}

fn folder_of(
    row: &Map<String, Value>,
    folder_ids: &HashMap<String, i32>,
    holders: &mut Vec<i32>,
) -> i32 {
    if let Some(parent) = text(row, "parent") {
        return folder_ids.get(&parent).copied().unwrap_or(-1);
    }
    let depth = int(row, "depth").unwrap_or(0).max(0) as usize;
    holders.truncate(depth);
    holders.last().copied().unwrap_or(-1)
}

pub fn is_uuid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
        })
}

impl Space {
    fn read(value: &Value, favorites: &[i32]) -> Option<Space> {
        let object = value.as_object()?;
        let name = text(object, "name")?;
        let today = object.get("today")?.as_array()?;
        let mut space = Space {
            name,
            node: Node::read(object),
            color: int(object, "color").map(|it| (it as u32) & 0xff_ffff),
            icon: text(object, "icon").unwrap_or_default(),
            theme: text(object, "theme").unwrap_or_default(),
            touched: !flag(object, "untouched").unwrap_or(false),
            profile: text(object, "profile").unwrap_or_default(),
            pinned_open: flag(object, "pinned_open").unwrap_or(true),
            ..Space::default()
        };
        let agent = object.get("agent").and_then(Value::as_object);
        let agent_id = agent
            .and_then(|it| text(it, "id"))
            .filter(|it| !it.is_empty());
        if let (Some(id), Some(name)) = (agent_id, agent.and_then(|it| text(it, "name"))) {
            space.agent = Some(Agent { id, name });
        }
        for row in (object.get("today_folders").and_then(Value::as_array))
            .into_iter()
            .flatten()
        {
            let row = row.as_object();
            let named = row.and_then(|row| Some((row, text(row, "folder")?)));
            space.today_folders.push(match named {
                Some((row, name)) => Folder {
                    name,
                    icon: text(row, "icon").unwrap_or_default(),
                    open: flag(row, "open").unwrap_or(true),
                    node: Node::read(row),
                    ..Folder::default()
                },
                None => Folder::default(),
            });
        }
        let shown = int(object, "shown").unwrap_or(-1);
        space.shown_favorite = moved(int(object, "shown_favorite").unwrap_or(-1), favorites);
        let (own, own_at) = read_tabs(object.get("favorites"));
        space.favorites = own;
        space.shown_own_favorite = moved(int(object, "shown_own_favorite").unwrap_or(-1), &own_at);
        let mut index = 0;
        let mut kept = 0;
        let mut folder_ids: HashMap<String, i32> = HashMap::new();
        let mut holders: Vec<i32> = Vec::new();
        let pinned = object.get("pinned").and_then(Value::as_array);
        for (rows, is_pinned) in [
            (pinned.map_or(&[][..], Vec::as_slice), true),
            (today, false),
        ] {
            for row in rows {
                let object = row.as_object();
                let folder = object.and_then(|it| text(it, "folder"));
                if let (Some(object), Some(name), true) = (object, folder, is_pinned) {
                    let read = Folder {
                        name,
                        icon: text(object, "icon").unwrap_or_default(),
                        open: flag(object, "open").unwrap_or(true),
                        live: match text(object, "live").as_deref() {
                            Some("pull-requests") => LIVE_PULL_REQUESTS,
                            _ => 0,
                        },
                        folder: folder_of(object, &folder_ids, &mut holders),
                        at: space.pinned.len(),
                        node: Node::read(object),
                    };
                    let at = space.folders.len() as i32;
                    if is_uuid(&read.node.id) {
                        folder_ids.insert(read.node.id.clone(), at);
                    }
                    space.folders.push(read);
                    holders.push(at);
                    continue;
                }
                let tab = Tab::read(row);
                if index == shown && tab.is_some() {
                    space.shown = kept;
                }
                index += 1;
                let (Some(mut tab), Some(object)) = (tab, object) else {
                    continue;
                };
                tab.folder = match is_pinned {
                    true => folder_of(object, &folder_ids, &mut holders),
                    false => int(object, "today_folder")
                        .filter(|at| {
                            usize::try_from(*at)
                                .ok()
                                .and_then(|at| space.today_folders.get(at))
                                .is_some_and(|it| !it.name.is_empty())
                        })
                        .unwrap_or(-1),
                };
                tab.node = Node::read(object);
                match is_pinned {
                    true => space.pinned.push(tab),
                    false => space.today.push(tab),
                }
                kept += 1;
            }
        }
        Some(space)
    }

    fn write(&self) -> Value {
        let mut pinned: Vec<Value> = (self.pinned.iter())
            .map(|tab| {
                let mut row = tab.write();
                write_parent(&self.folders, tab.folder, &mut row);
                Value::Object(row)
            })
            .collect();
        for folder in self.folders.iter().rev() {
            let mut row = folder_row(folder);
            if folder.live == LIVE_PULL_REQUESTS {
                row.insert("live".into(), "pull-requests".into());
            }
            write_parent(&self.folders, folder.folder, &mut row);
            pinned.insert(folder.at.min(pinned.len()), Value::Object(row));
        }
        let today: Vec<Value> = (self.today.iter())
            .map(|tab| {
                let mut row = tab.write();
                if tab.folder >= 0 {
                    row.insert("today_folder".into(), tab.folder.into());
                }
                Value::Object(row)
            })
            .collect();
        let mut to = Map::new();
        to.insert("name".into(), self.name.as_str().into());
        to.insert("pinned".into(), pinned.into());
        to.insert("today".into(), today.into());
        to.insert("shown".into(), self.shown.into());
        self.node.write(&mut to);
        if !self.today_folders.is_empty() {
            let rows = self
                .today_folders
                .iter()
                .map(|it| Value::Object(folder_row(it)));
            to.insert("today_folders".into(), rows.collect::<Vec<_>>().into());
        }
        if self.shown_favorite >= 0 {
            to.insert("shown_favorite".into(), self.shown_favorite.into());
        }
        if !self.favorites.is_empty() {
            to.insert("favorites".into(), write_tabs(&self.favorites).into());
            if self.shown_own_favorite >= 0 {
                to.insert("shown_own_favorite".into(), self.shown_own_favorite.into());
            }
        }
        if let Some(color) = self.color {
            to.insert("color".into(), (color as i32).into());
        }
        if !self.icon.is_empty() {
            to.insert("icon".into(), self.icon.as_str().into());
        }
        if !self.theme.is_empty() {
            to.insert("theme".into(), self.theme.as_str().into());
        }
        if !self.pinned_open {
            to.insert("pinned_open".into(), false.into());
        }
        if !self.touched {
            to.insert("untouched".into(), true.into());
        }
        if !self.profile.is_empty() {
            to.insert("profile".into(), self.profile.as_str().into());
        }
        if let Some(agent) = &self.agent {
            to.insert("agent".into(), json!({"id": agent.id, "name": agent.name}));
        }
        Value::Object(to)
    }
}

impl Window {
    fn write(&self) -> Value {
        let mut to = Map::new();
        to.insert("space".into(), self.space.into());
        self.bounds.write(&mut to);
        if self.sidebar_width > 0. {
            to.insert("sidebar_width".into(), self.sidebar_width.into());
        }
        if !self.kept.is_empty() {
            to.insert("kept".into(), self.kept.as_str().into());
        }
        if self.fullscreen {
            to.insert("fullscreen".into(), true.into());
        }
        if self.maximized {
            to.insert("maximized".into(), true.into());
        }
        Value::Object(to)
    }
}

fn write_closed(reopens: bool, profile: &str, to: &mut Map<String, Value>) {
    if reopens {
        to.insert("reopens".into(), true.into());
    }
    if !profile.is_empty() {
        to.insert("profile".into(), profile.into());
    }
}

impl Archived {
    fn read(value: &Value) -> Option<Archived> {
        let object = value.as_object()?;
        let saved = object.get("saved").and_then(Tab::read);
        Some(Archived {
            url: text(object, "url")?,
            title: text(object, "title")?,
            archived: number(object, "archived")?,
            little: flag(object, "little").unwrap_or(false),
            space: text(object, "space").unwrap_or_default(),
            reopens: flag(object, "reopens").unwrap_or(false),
            profile: text(object, "profile").unwrap_or_default(),
            index: match saved {
                Some(_) => int(object, "index").unwrap_or(0).max(0) as usize,
                None => 0,
            },
            saved,
        })
    }

    fn write(&self) -> Value {
        let mut to = Map::new();
        to.insert("url".into(), self.url.as_str().into());
        to.insert("title".into(), self.title.as_str().into());
        to.insert("archived".into(), self.archived.into());
        to.insert("little".into(), self.little.into());
        if !self.space.is_empty() {
            to.insert("space".into(), self.space.as_str().into());
        }
        write_closed(self.reopens, &self.profile, &mut to);
        if let Some(saved) = &self.saved {
            to.insert("saved".into(), Value::Object(saved.write()));
            to.insert("index".into(), (self.index as i32).into());
        }
        Value::Object(to)
    }
}

impl ClosedWindow {
    pub fn read(value: &Value) -> Option<ClosedWindow> {
        let object = value.as_object()?;
        Some(ClosedWindow {
            space: text(object, "space")?,
            closed: number(object, "closed")?,
            tab: text(object, "tab").unwrap_or_default(),
            bounds: Bounds::read(object.get("bounds")),
            sidebar_width: number(object, "sidebar_width").unwrap_or(0.),
            fullscreen: flag(object, "fullscreen").unwrap_or(false),
            maximized: flag(object, "maximized").unwrap_or(false),
            profile: text(object, "profile").unwrap_or_default(),
        })
    }

    pub fn write(&self) -> Value {
        let mut to = Map::new();
        to.insert("closed".into(), self.closed.into());
        to.insert("space".into(), self.space.as_str().into());
        if !self.tab.is_empty() {
            to.insert("tab".into(), self.tab.as_str().into());
        }
        self.bounds.write(&mut to);
        if self.sidebar_width > 0. {
            to.insert("sidebar_width".into(), self.sidebar_width.into());
        }
        if self.fullscreen {
            to.insert("fullscreen".into(), true.into());
        }
        if self.maximized {
            to.insert("maximized".into(), true.into());
        }
        write_closed(true, &self.profile, &mut to);
        Value::Object(to)
    }
}

impl Session {
    pub fn parse(text: &str) -> Option<Session> {
        let root: Value = serde_json::from_str(text).ok()?;
        Session::from_json(&root)
    }

    pub fn from_json(root: &Value) -> Option<Session> {
        let root = root.as_object()?;
        let spaces = root.get("spaces")?.as_array()?;
        let mut session = Session::default();
        let (favorites, favorites_at) = read_tabs(root.get("favorites"));
        session.favorites = favorites;
        session.spaces = (spaces.iter())
            .filter_map(|space| Space::read(space, &favorites_at))
            .collect();
        if session.spaces.is_empty() {
            return None;
        }
        let last_space = session.spaces.len() as i32 - 1;
        session.windows = match root.get("windows").and_then(Value::as_array) {
            Some(windows) => (windows.iter())
                .filter_map(Value::as_object)
                .map(|window| Window {
                    space: int(window, "space").unwrap_or(0).clamp(0, last_space),
                    bounds: Bounds::read(window.get("bounds")),
                    sidebar_width: number(window, "sidebar_width").unwrap_or(0.),
                    kept: text(window, "kept").map(|it| kept(&it)).unwrap_or_default(),
                    fullscreen: flag(window, "fullscreen").unwrap_or(false),
                    maximized: flag(window, "maximized").unwrap_or(false),
                })
                .collect(),
            None => vec![Window {
                space: int(root, "shown").unwrap_or(0).clamp(0, last_space),
                sidebar_width: number(root, "sidebar_width").unwrap_or(0.),
                fullscreen: flag(root, "fullscreen").unwrap_or(false),
                ..Window::default()
            }],
        };
        session.kept = text(root, "kept").map(|it| kept(&it)).unwrap_or_default();
        session.archive = (root
            .get("archive")
            .and_then(Value::as_array)
            .into_iter()
            .flatten())
        .filter_map(Archived::read)
        .collect();
        session.closed_windows = (root.get("closed_windows").and_then(Value::as_array))
            .into_iter()
            .flatten()
            .filter_map(ClosedWindow::read)
            .collect();
        session.last_id = (text(root, "last_id").and_then(|it| it.parse().ok())).unwrap_or(0);
        let settings = root.get("settings").and_then(Value::as_object);
        if let Some(scope) = settings.and_then(|it| text(it, "favorites_scope")) {
            session.favorites_scope = scope_from(&scope);
        }
        Some(session)
    }

    pub fn to_json(&self) -> Value {
        let mut root = Map::new();
        root.insert("favorites".into(), write_tabs(&self.favorites).into());
        let spaces = self.spaces.iter().map(Space::write);
        root.insert("spaces".into(), spaces.collect::<Vec<_>>().into());
        let windows = self.windows.iter().map(Window::write);
        root.insert("windows".into(), windows.collect::<Vec<_>>().into());
        if !self.kept.is_empty() {
            root.insert("kept".into(), self.kept.as_str().into());
        }
        let archive = self.archive.iter().map(Archived::write);
        root.insert("archive".into(), archive.collect::<Vec<_>>().into());
        let closed = self.closed_windows.iter().map(ClosedWindow::write);
        root.insert("closed_windows".into(), closed.collect::<Vec<_>>().into());
        root.insert("last_id".into(), self.last_id.to_string().into());
        let scope = json!({"favorites_scope": scope_name(self.favorites_scope)});
        root.insert("settings".into(), scope);
        Value::Object(root)
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(&self.to_json()).unwrap_or_default()
    }

    pub fn sidebar(&self, dir: &str, start: &str) -> Session {
        let of = |profile: &str| match profile.is_empty() {
            true => start == dir,
            false => profile == dir,
        };
        let mut sidebar = Session::default();
        let mut at = Vec::new();
        for favorite in &self.favorites {
            let kept = of(&favorite.profile);
            at.push(if kept {
                sidebar.favorites.len() as i32
            } else {
                -1
            });
            if kept {
                sidebar.favorites.push(favorite.clone());
            }
        }
        for space in self
            .spaces
            .iter()
            .filter(|it| it.agent.is_none() && of(&it.profile))
        {
            let mut space = space.clone();
            if space.shown_favorite >= 0 {
                space.shown_favorite = moved(space.shown_favorite, &at);
            }
            sidebar.spaces.push(space);
        }
        sidebar
    }

    pub fn sidebar_profiles(&self, start: &str) -> Vec<String> {
        let mut dirs: Vec<String> = (self.spaces.iter())
            .filter(|space| space.agent.is_none())
            .map(|space| match space.profile.is_empty() {
                true => start.to_owned(),
                false => space.profile.clone(),
            })
            .filter(|dir| !dir.is_empty())
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }
}

#[cfg(test)]
mod tests;
