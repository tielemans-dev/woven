use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::found::{
    FOUR_TAB_SPLIT, Found, FromProfile, Item, LIVE_FOLDER, NOT_WEB_PAGE, Node, Note,
    SEPARATE_CONTAINER, SPACE_ICON, SPLIT_TABS, Space, SpaceFrom, Split, TAB_GROUP, Tab,
    opens_here, quiet,
};
use super::read::{self, Copy, ReadError};
use super::sources::{Profile, Source};
use crate::theme::{MAX_COLORS, Theme};

pub const SESSIONS: &str = "zen-sessions.jsonlz4";
const CONTAINERS: &str = "containers.json";
pub const LARGEST: usize = 64 << 20;
pub const FOLDER_IN_ESSENTIALS: Item = Item {
    one: "a folder in Essentials",
    many: "folders in Essentials",
};
pub const BEFORE_1_18: &str = "Workspaces come from Zen 1.18 or later.";
const PAGE_STATE: [&[u8]; 3] = [b"\"formdata\"", b"\"storage\"", b"\"cookies\""];
const DEEPEST: usize = 64;

pub fn files(source: &Source) -> Vec<PathBuf> {
    (source.profiles.iter())
        .filter(|profile| profile.path.join(SESSIONS).is_file())
        .flat_map(|profile| [SESSIONS, CONTAINERS].map(|file| profile.path.join(file)))
        .filter(|path| path.is_file())
        .collect()
}

pub fn read(source: &Source) -> Result<Option<Found>, ReadError> {
    let mut found = Found::default();
    let (mut sessions, mut before_1_18) = (false, false);
    for profile in &source.profiles {
        let path = profile.path.join(SESSIONS);
        if !path.is_file() {
            before_1_18 |= profile.path.join("places.sqlite").is_file();
            continue;
        }
        sessions = true;
        let root = match open(&path) {
            Ok(root) => root,
            Err(ReadError::NoAccess) => return Err(ReadError::NoAccess),
            Err(_) => continue,
        };
        let containers = profile.path.join(CONTAINERS);
        let containers = (containers.is_file())
            .then(|| Copy::of(&containers).ok())
            .flatten()
            .and_then(|copy| std::fs::read_to_string(&copy.path).ok())
            .map(|json| container_names(&json))
            .unwrap_or_default();
        parse(&root, &containers, profile, &mut found);
    }
    if before_1_18 {
        found.note = Some(Note {
            said: BEFORE_1_18,
            action: None,
        });
    }
    Ok((sessions || before_1_18).then_some(found))
}

fn open(path: &Path) -> Result<Value, ReadError> {
    if path.metadata()?.len() > LARGEST as u64 {
        return Err(ReadError::Failed(format!("Zen's {SESSIONS} is too large")));
    }
    let copy = Copy::of(path)?;
    let json = without_page_state(&decode(&std::fs::read(&copy.path)?)?);
    serde_json::from_slice(&json).map_err(|error| ReadError::Failed(error.to_string()))
}

pub fn decode(frame: &[u8]) -> Result<Vec<u8>, ReadError> {
    let bad = |why: &str| ReadError::Failed(format!("Zen's {SESSIONS} {why}"));
    let rest = (frame.strip_prefix(b"mozLz40\0")).ok_or_else(|| bad("isn't a mozLz4 frame"))?;
    let (size, rest) = rest
        .split_first_chunk()
        .ok_or_else(|| bad("is cut short"))?;
    let size = u32::from_le_bytes(*size) as usize;
    if size > LARGEST {
        return Err(bad("is too large"));
    }
    block(rest, size).ok_or_else(|| bad("is cut short or damaged"))
}

fn block(src: &[u8], size: usize) -> Option<Vec<u8>> {
    fn length(src: &[u8], at: &mut usize, mut length: usize) -> Option<usize> {
        if length == 15 {
            loop {
                let more = *src.get(*at)?;
                *at += 1;
                length += usize::from(more);
                if more != 255 {
                    break;
                }
            }
        }
        Some(length)
    }
    let mut out = Vec::new();
    let mut at = 0;
    loop {
        let token = *src.get(at)?;
        at += 1;
        let literals = length(src, &mut at, usize::from(token >> 4))?;
        if out.len() + literals > size {
            return None;
        }
        out.extend_from_slice(src.get(at..at.checked_add(literals)?)?);
        at += literals;
        if at == src.len() {
            break;
        }
        let offset = usize::from(u16::from_le_bytes([*src.get(at)?, *src.get(at + 1)?]));
        at += 2;
        let matched = length(src, &mut at, usize::from(token & 15))? + 4;
        if offset == 0 || offset > out.len() || out.len() + matched > size {
            return None;
        }
        let from = out.len() - offset;
        for each in from..from + matched {
            out.push(out[each]);
        }
    }
    (out.len() == size).then_some(out)
}

pub fn without_page_state(json: &[u8]) -> Vec<u8> {
    fn string_end(json: &[u8], mut at: usize) -> usize {
        at += 1;
        while let Some(&byte) = json.get(at) {
            match byte {
                b'\\' => at += 2,
                b'"' => return at + 1,
                _ => at += 1,
            }
        }
        json.len()
    }
    fn space_end(json: &[u8], at: usize) -> usize {
        at + (json[at..].iter())
            .take_while(|byte| byte.is_ascii_whitespace())
            .count()
    }
    fn value_end(json: &[u8], mut at: usize) -> usize {
        let mut depth = 0usize;
        while let Some(&byte) = json.get(at) {
            match byte {
                b'"' => at = string_end(json, at),
                b'{' | b'[' => (depth, at) = (depth + 1, at + 1),
                b'}' | b']' if depth == 0 => return at,
                b'}' | b']' => (depth, at) = (depth - 1, at + 1),
                b',' if depth == 0 => return at,
                _ => {
                    at += 1;
                    continue;
                }
            }
            if depth == 0 {
                return at;
            }
        }
        json.len()
    }
    let mut out = Vec::with_capacity(json.len());
    let mut at = 0;
    while let Some(&byte) = json.get(at) {
        if byte != b'"' {
            out.push(byte);
            at += 1;
            continue;
        }
        let end = string_end(json, at);
        let key = &json[at..end];
        out.extend_from_slice(key);
        at = end;
        let colon = space_end(json, at);
        if PAGE_STATE.contains(&key) && json.get(colon) == Some(&b':') {
            out.extend_from_slice(b":null");
            at = value_end(json, space_end(json, colon + 1));
        }
    }
    out
}

pub fn container_names(json: &str) -> HashMap<u64, String> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return HashMap::new();
    };
    let named = |identity: &Value| -> Option<(u64, String)> {
        if identity.get("public").and_then(Value::as_bool) == Some(false) {
            return None;
        }
        let id = identity.get("userContextId")?.as_u64()?;
        let name = identity.get("name").and_then(Value::as_str).map(str::trim);
        let name = match (name.filter(|name| !name.is_empty()), identity.get("l10nId")) {
            (Some(name), _) => name,
            (None, Some(l10n)) => match l10n.as_str()? {
                "user-context-personal" => "Personal",
                "user-context-work" => "Work",
                "user-context-banking" => "Banking",
                "user-context-shopping" => "Shopping",
                _ => return None,
            },
            (None, None) => return None,
        };
        Some((id, name.into()))
    };
    objects(root.get("identities")).filter_map(named).collect()
}

fn objects(array: Option<&Value>) -> impl Iterator<Item = &Value> {
    (array.and_then(Value::as_array).into_iter().flatten()).filter(|each| each.is_object())
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

fn container(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

pub fn parse(
    root: &Value,
    containers: &HashMap<u64, String>,
    profile: &Profile,
    found: &mut Found,
) {
    let tabs: Vec<&Value> = objects(root.get("tabs"))
        .filter(|tab| !flag(tab, "zenIsGlance") && !flag(tab, "zenIsEmpty"))
        .collect();
    let folders: Vec<&Value> = objects(root.get("folders"))
        .filter(|folder| text(folder, "id").is_some())
        .collect();
    let splits: Vec<(Vec<&str>, bool)> = objects(root.get("splitViewData"))
        .map(|split| {
            let tabs = (split.get("tabs").and_then(Value::as_array).into_iter())
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            (tabs, text(split, "gridType") == Some("hsep"))
        })
        .collect();
    let by_id: HashMap<&str, usize> = (tabs.iter().enumerate())
        .filter_map(|(at, tab)| Some((text(tab, "zenSyncId")?, at)))
        .collect();
    let split_of: HashMap<&str, usize> = (splits.iter().enumerate())
        .flat_map(|(at, (tabs, _))| tabs.iter().map(move |tab| (*tab, at)))
        .collect();
    let mut split_group: HashMap<&str, usize> = HashMap::new();
    for (at, split) in objects(root.get("splitViewData")).enumerate() {
        let first = splits[at].0.first().and_then(|id| by_id.get(id));
        let group = text(split, "groupId").or_else(|| text(tabs[*first?], "groupId"));
        if let Some(group) = group {
            split_group.entry(group).or_insert(at);
        }
    }
    let mut zen = Zen {
        by_id,
        split_of,
        split_group,
        folder_by_id: (folders.iter())
            .filter_map(|folder| Some((text(folder, "id")?, *folder)))
            .collect(),
        tabs,
        folders,
        splits,
        containers,
        dir: &profile.dir,
        own: read::from(profile),
        found,
        space_container: 0,
    };
    let known: HashSet<&str> = (zen.folder_by_id.keys().copied())
        .chain(zen.split_group.keys().copied())
        .collect();
    let groups = objects(root.get("groups"))
        .filter(|group| text(group, "id").is_some_and(|id| !known.contains(id)))
        .count();
    zen.found.leave_out(TAB_GROUP, groups);
    let in_essentials = (zen.folders.iter())
        .filter(|folder| flag(folder, "essential") && !flag(folder, "splitViewGroup"))
        .count();
    zen.found.leave_out(FOLDER_IN_ESSENTIALS, in_essentials);
    zen.essentials();
    for space in objects(root.get("spaces")) {
        let space = zen.space(space);
        zen.found.spaces.push(space);
    }
}

struct Zen<'a> {
    tabs: Vec<&'a Value>,
    by_id: HashMap<&'a str, usize>,
    folders: Vec<&'a Value>,
    folder_by_id: HashMap<&'a str, &'a Value>,
    splits: Vec<(Vec<&'a str>, bool)>,
    split_of: HashMap<&'a str, usize>,
    split_group: HashMap<&'a str, usize>,
    containers: &'a HashMap<u64, String>,
    dir: &'a str,
    own: FromProfile,
    found: &'a mut Found,
    space_container: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Entry<'a> {
    Tab(usize),
    Split(usize),
    Folder(&'a str),
}

impl<'a> Zen<'a> {
    fn profile_of(&mut self, container: u64) -> FromProfile {
        let Some(name) = self.containers.get(&container).filter(|_| container != 0) else {
            return self.own.clone();
        };
        let key = format!("{}#{container}", self.dir);
        if !self.found.profiles.iter().any(|(each, _)| *each == key) {
            self.found.profiles.push((key.clone(), name.clone()));
        }
        FromProfile::Custom(key)
    }

    fn essentials(&mut self) {
        for tab in self.tabs.clone() {
            if !flag(tab, "zenEssential") {
                continue;
            }
            let Some(each) = self.tab(tab, true) else {
                continue;
            };
            let profile = self.profile_of(container(tab, "userContextId"));
            let favorites = &mut self.found.favorites;
            let at = match favorites.iter().position(|(each, _)| *each == profile) {
                Some(at) => at,
                None => {
                    favorites.push((profile, Vec::new()));
                    favorites.len() - 1
                }
            };
            let tabs = &mut favorites[at].1;
            if !tabs.iter().any(|tab| tab.url == each.url) {
                tabs.push(each);
            }
        }
    }

    fn space(&mut self, space: &'a Value) -> Space {
        let uuid = text(space, "uuid").unwrap_or_default();
        let name = text(space, "name").map(str::trim).unwrap_or_default();
        self.space_container = container(space, "containerTabId");
        let icon = text(space, "icon").map(str::trim).unwrap_or_default();
        let emoji = !icon.is_ascii() && !icon.contains(':') && !icon.contains('/');
        if !icon.is_empty() && !emoji {
            self.found.leave_out(SPACE_ICON, 1);
        }
        let profile = self.profile_of(self.space_container);
        let pinned = if uuid.is_empty() {
            Vec::new()
        } else {
            self.nodes(uuid, None, 0, &mut HashSet::new())
        };
        let today: Vec<&Value> = (self.tabs.iter().copied())
            .filter(|tab| !uuid.is_empty() && text(tab, "zenWorkspace") == Some(uuid))
            .filter(|tab| !flag(tab, "pinned") && !flag(tab, "zenEssential"))
            .collect();
        let today = today
            .into_iter()
            .filter_map(|tab| self.tab(tab, false))
            .collect();
        Space {
            from: SpaceFrom::Sidebar,
            name: if name.is_empty() { "Space" } else { name }.into(),
            profile,
            icon: if emoji { icon.into() } else { String::new() },
            theme: space.get("theme").and_then(theme),
            pinned,
            today,
        }
    }

    fn parent(&self, group: Option<&str>) -> Option<&'a str> {
        let (&id, &folder) = self.folder_by_id.get_key_value(group?)?;
        if !flag(folder, "splitViewGroup") {
            return Some(id);
        }
        let (&id, &folder) = self.folder_by_id.get_key_value(text(folder, "parentId")?)?;
        (!flag(folder, "splitViewGroup")).then_some(id)
    }

    fn nodes(
        &mut self,
        space: &str,
        within: Option<&'a str>,
        depth: usize,
        seen: &mut HashSet<&'a str>,
    ) -> Vec<Node> {
        if depth > DEEPEST || within.is_some_and(|id| !seen.insert(id)) {
            return Vec::new();
        }
        let mut entries: Vec<Entry<'a>> = Vec::new();
        for (at, &tab) in self.tabs.iter().enumerate() {
            let here = flag(tab, "pinned")
                && !flag(tab, "zenEssential")
                && text(tab, "zenWorkspace") == Some(space)
                && self.parent(text(tab, "groupId")) == within;
            if !here {
                continue;
            }
            let entry = match text(tab, "zenSyncId").and_then(|id| self.split_of.get(id)) {
                Some(&split) => Entry::Split(split),
                None => Entry::Tab(at),
            };
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
        let mut waiting: Vec<&'a Value> = (self.folders.iter().copied())
            .filter(|folder| !flag(folder, "splitViewGroup") && !flag(folder, "essential"))
            .filter(|folder| self.parent(text(folder, "parentId")) == within)
            .filter(|folder| within.is_some() || text(folder, "workspaceId") == Some(space))
            .collect();
        let live = waiting.len();
        waiting.retain(|folder| !flag(folder, "isLiveFolder"));
        self.found.leave_out(LIVE_FOLDER, live - waiting.len());
        let mut starts = 0;
        loop {
            let before = waiting.len();
            waiting.retain(|folder| {
                let id = text(folder, "id").unwrap_or_default();
                let after = folder.get("prevSiblingInfo");
                let anchor = after.and_then(|after| text(after, "id"));
                let at = match after.and_then(|after| text(after, "type")) {
                    Some("start") => {
                        starts += 1;
                        Some(starts - 1)
                    }
                    Some("tab") => entries
                        .iter()
                        .position(|entry| match *entry {
                            Entry::Tab(tab) => text(self.tabs[tab], "zenSyncId") == anchor,
                            Entry::Split(split) => {
                                anchor.is_some_and(|id| self.splits[split].0.contains(&id))
                            }
                            Entry::Folder(_) => false,
                        })
                        .map(|at| at + 1),
                    Some("group") => {
                        let anchor = anchor.map(|id| match self.split_group.get(id) {
                            Some(&split) => Entry::Split(split),
                            None => Entry::Folder(id),
                        });
                        (entries.iter())
                            .position(|entry| Some(*entry) == anchor)
                            .map(|at| at + 1)
                    }
                    _ => None,
                };
                match at {
                    Some(at) => {
                        entries.insert(at, Entry::Folder(id));
                        false
                    }
                    None => true,
                }
            });
            if waiting.is_empty() || waiting.len() == before {
                break;
            }
        }
        entries.extend((waiting.iter()).filter_map(|folder| text(folder, "id").map(Entry::Folder)));
        let mut nodes = Vec::new();
        for entry in entries {
            match entry {
                Entry::Tab(tab) => nodes.extend(self.tab(self.tabs[tab], true).map(Node::Tab)),
                Entry::Split(split) => nodes.extend(self.split(split)),
                Entry::Folder(id) => {
                    let name = self.folder_by_id.get(id).and_then(|f| text(f, "name"));
                    nodes.push(Node::Folder {
                        name: read::folder_name(name.unwrap_or_default()),
                        children: self.nodes(space, Some(id), depth + 1, seen),
                    });
                }
            }
        }
        nodes
    }

    fn split(&mut self, split: usize) -> Vec<Node> {
        let (ids, stacked) = self.splits[split].clone();
        let tabs: Vec<&Value> = (ids.iter())
            .filter_map(|id| Some(self.tabs[*self.by_id.get(id)?]))
            .collect();
        let tabs: Vec<Tab> = tabs
            .into_iter()
            .filter_map(|tab| self.tab(tab, true))
            .collect();
        if tabs.len() > SPLIT_TABS {
            self.found.leave_out(FOUR_TAB_SPLIT, 1);
        }
        if !(2..=SPLIT_TABS).contains(&tabs.len()) {
            return tabs.into_iter().map(Node::Tab).collect();
        }
        vec![Node::Split(Split {
            tabs,
            name: String::new(),
            icon: String::new(),
            stacked,
        })]
    }

    fn tab(&mut self, tab: &Value, pinned: bool) -> Option<Tab> {
        let entries = tab.get("entries").and_then(Value::as_array);
        let at = tab.get("index").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
        let entry = entries.and_then(|all| all.get(at - 1).or(all.last()));
        let first = (tab.pointer("/_zenPinnedInitialState/entry"))
            .filter(|first| pinned && text(first, "url").is_some_and(|url| !url.is_empty()));
        let shown = first.or(entry)?;
        let url = text(shown, "url").unwrap_or_default().trim();
        if quiet(url) {
            return None;
        }
        if !opens_here(url) {
            self.found.leave_out(NOT_WEB_PAGE, 1);
            return None;
        }
        if !flag(tab, "zenEssential") && container(tab, "userContextId") != self.space_container {
            self.found.leave_out(SEPARATE_CONTAINER, 1);
        }
        let label = text(tab, "zenStaticLabel").map(str::trim);
        let title = text(shown, "title").map(str::trim);
        let name = [label, title]
            .into_iter()
            .flatten()
            .find(|each| !each.is_empty());
        Some(Tab {
            url: url.into(),
            name: name.unwrap_or_default().into(),
        })
    }
}

fn theme(theme: &Value) -> Option<Theme> {
    let colors: Vec<&Value> = objects(theme.get("gradientColors")).collect();
    let primary = (colors.iter().find(|each| flag(each, "isPrimary"))).or(colors.first())?;
    let [red, green, blue] = primary.get("c")?.as_array()?.as_slice() else {
        return None;
    };
    let channel = |value: &Value| Some(value.as_f64()?.clamp(0., 255.).round() as u32);
    let color = channel(red)? << 16 | channel(green)? << 8 | channel(blue)?;
    let base = Theme::of_color(color).with_count(colors.len().min(MAX_COLORS));
    let unit = |key: &str| Some(theme.get(key)?.as_f64()?.clamp(0., 1.) as f32);
    Some(Theme {
        intensity: unit("opacity").unwrap_or(base.intensity),
        grain: unit("texture").unwrap_or(0.),
        ..base
    })
}

#[cfg(test)]
#[path = "zen_tests.rs"]
mod tests;
