use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::found::{
    Found, FromProfile, Item, LIVE_FOLDER, NOT_WEB_PAGE, Node, SPACE_ICON, SPLIT_TABS, Space,
    SpaceFrom, Split, Tab, opens_here, quiet,
};
use super::read::{Copy, ReadError, folder_name};
use super::sources::Source;
use crate::theme::{Appearance, MAX_COLORS, Place, Texture, Theme, place_of};

pub const TOP_APPS_FOLDER: Item = Item {
    one: "a folder in Top Apps",
    many: "folders in Top Apps",
};
pub const STACKED_SPLIT: Item = Item {
    one: "a stacked split",
    many: "stacked splits",
};

pub fn files(source: &Source) -> Vec<PathBuf> {
    let Some(session) = session(&source.dir) else {
        return Vec::new();
    };
    std::iter::once(session).chain(live(&source.dir)).collect()
}

fn session(dir: &Path) -> Option<PathBuf> {
    let linux = dir.join(LINUX_SESSION);
    if linux.is_file() {
        return Some(linux);
    }
    let beside = dir.parent()?.join("session.json");
    beside.is_file().then_some(beside)
}

const LINUX_SESSION: &str = "Default/Ardia/linux-session.json";

fn live(dir: &Path) -> Vec<PathBuf> {
    if !dir.join(LINUX_SESSION).is_file() {
        let beside = dir.parent().map(|parent| parent.join("live.json"));
        return beside.into_iter().filter(|path| path.is_file()).collect();
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("Ardia/live.canonical.json"))
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
}

pub fn read(source: &Source) -> Result<Option<Found>, ReadError> {
    let Some(path) = session(&source.dir) else {
        return Ok(None);
    };
    let copy = Copy::of(&path)?;
    let json = std::fs::read_to_string(&copy.path)?;
    let folders = live(&source.dir)
        .iter()
        .filter_map(|path| Copy::of(path).ok())
        .filter_map(|copy| std::fs::read_to_string(&copy.path).ok())
        .map(|json| live_folders(&json))
        .sum();
    let profile = |dir: &str| {
        (source.profiles.iter())
            .find(|profile| profile.dir == dir)
            .map_or_else(|| FromProfile::of(dir), super::read::from)
    };
    Ok(Some(parse(&json, folders, &profile)?))
}

pub fn live_folders(json: &str) -> usize {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return 0;
    };
    let count = |value: &Value| rows(value.get("folders")).count();
    let nested = || {
        root.as_object()
            .into_iter()
            .flat_map(|object| object.values())
    };
    match count(&root) {
        0 => nested().map(count).sum(),
        count => count,
    }
}

pub fn parse(
    json: &str,
    live_folders: usize,
    profile_of: &dyn Fn(&str) -> FromProfile,
) -> Result<Found, String> {
    let root: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    if !root.is_object() {
        return Err("Ardia's session isn't an object".into());
    }
    let session = Session::of(&root);
    let mut found = Found::default();
    for &id in &session.order {
        let profile = session.profiles[id];
        let from = profile_of(&chromium_folder(id, profile));
        let pins = session.pins(id);
        let mut space = Space {
            from: SpaceFrom::Sidebar,
            name: match text(profile, "name").trim() {
                "" => "Space".into(),
                name => name.into(),
            },
            profile: from.clone(),
            icon: String::new(),
            theme: theme(profile),
            pinned: Vec::new(),
            today: session.today(id),
        };
        if let Some(icon) = profile.get("icon").and_then(Value::as_str) {
            match space_icon(icon) {
                Some(icon) => space.icon = icon,
                None => found.leave_out(SPACE_ICON, 1),
            }
        }
        space.pinned = pins.rows(&mut found);
        let tiles = pins.tiles(&mut found);
        found.spaces.push(space);
        if tiles.is_empty() {
            continue;
        }
        let at = match found.favorites.iter().position(|(each, _)| *each == from) {
            Some(at) => at,
            None => {
                found.favorites.push((from, Vec::new()));
                found.favorites.len() - 1
            }
        };
        let favorites = &mut found.favorites[at].1;
        for tile in tiles {
            if !favorites.iter().any(|each| each.url == tile.url) {
                favorites.push(tile);
            }
        }
    }
    found.leave_out(LIVE_FOLDER, live_folders);
    Ok(found)
}

fn chromium_folder(id: &str, profile: &Value) -> String {
    let data = profile
        .get("dataId")
        .and_then(Value::as_str)
        .filter(|data| !data.is_empty())
        .unwrap_or(id);
    match data {
        "default" => "Default".into(),
        data => format!("Profile {data}"),
    }
}

fn private(id: &str) -> bool {
    id.starts_with("incognito:")
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn rows(value: Option<&Value>) -> Box<dyn Iterator<Item = &Value> + '_> {
    match value {
        Some(Value::Array(list)) => Box::new(list.iter().filter(|each| each.is_object())),
        Some(Value::Object(map)) => Box::new(map.values().filter(|each| each.is_object())),
        _ => Box::new(std::iter::empty()),
    }
}

fn strings(value: Option<&Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

struct Session<'a> {
    profiles: HashMap<&'a str, &'a Value>,
    order: Vec<&'a str>,
    windows: Vec<&'a Value>,
    tabs: HashMap<&'a str, &'a Value>,
    groups: HashMap<&'a str, &'a Value>,
    splits: Vec<&'a Value>,
    parked: Option<&'a serde_json::Map<String, Value>>,
}

impl<'a> Session<'a> {
    fn of(root: &'a Value) -> Session<'a> {
        let mut profiles = HashMap::new();
        match root.get("profiles") {
            Some(Value::Object(map)) => {
                for (id, profile) in map.iter().filter(|(_, each)| each.is_object()) {
                    let id = profile.get("id").and_then(Value::as_str).unwrap_or(id);
                    profiles.insert(id, profile);
                }
            }
            list => {
                for profile in rows(list) {
                    if let Some(id) = profile.get("id").and_then(Value::as_str) {
                        profiles.insert(id, profile);
                    }
                }
            }
        }
        profiles.retain(|id, _| !private(id));
        let mut order: Vec<&str> = Vec::new();
        let mut rest: Vec<&str> = profiles.keys().copied().collect();
        rest.sort();
        for id in strings(root.get("profileOrder")).chain(rest) {
            if profiles.contains_key(id) && !order.contains(&id) {
                order.push(id);
            }
        }
        let open = |window: &&Value| {
            text(window, "kind") != "private"
                && window.get("incognito").and_then(Value::as_bool) != Some(true)
                && window.get("originalProfileId").is_none()
                && !private(text(window, "profileId"))
        };
        let listed: Vec<&Value> = rows(root.get("windows")).filter(open).collect();
        let mut windows: Vec<&Value> = Vec::new();
        for id in strings(root.get("windowOrder")) {
            if let Some(window) = listed.iter().find(|window| text(window, "id") == id)
                && !windows.iter().any(|each| std::ptr::eq(*each, *window))
            {
                windows.push(window);
            }
        }
        for window in listed {
            if !windows.iter().any(|each| std::ptr::eq(*each, window)) {
                windows.push(window);
            }
        }
        let by_id = |key: &str| -> HashMap<&'a str, &'a Value> {
            rows(root.get(key))
                .filter(|each| !private(text(each, "profileId")))
                .filter_map(|each| Some((each.get("id")?.as_str()?, each)))
                .collect()
        };
        Session {
            profiles,
            order,
            windows,
            tabs: by_id("tabs"),
            groups: by_id("groups"),
            splits: rows(root.get("splits")).collect(),
            parked: root.get("parkedPins").and_then(Value::as_object),
        }
    }

    fn window_tabs(&self, window: &'a Value) -> impl Iterator<Item = (&'a str, &'a Value)> + '_ {
        strings(window.get("tabIds"))
            .filter_map(|id| Some((id, *self.tabs.get(id)?)))
            .filter(move |(_, tab)| {
                let on = tab.get("windowId").and_then(Value::as_str);
                on.is_none_or(|on| on == text(window, "id"))
            })
    }

    fn pins(&self, profile: &str) -> Pins<'a> {
        if let Some(parked) = self.parked.and_then(|parked| parked.get(profile))
            && parked.is_object()
        {
            return Pins::parked(parked);
        }
        let pinned = |window: &'a Value| {
            self.window_tabs(window)
                .any(|(_, tab)| text(tab, "profileId") == profile && pin(tab).is_some())
        };
        let window = (self.windows.iter())
            .find(|window| text(window, "profileId") == profile && pinned(window))
            .or_else(|| self.windows.iter().find(|window| pinned(window)));
        match window {
            Some(window) => self.window_pins(window, profile),
            None => Pins::default(),
        }
    }

    fn window_pins(&self, window: &'a Value, profile: &str) -> Pins<'a> {
        let id = text(window, "id");
        let tabs: Vec<(&'a str, &'a Value)> = self
            .window_tabs(window)
            .filter(|(_, tab)| text(tab, "profileId") == profile && pin(tab).is_some())
            .collect();
        let mut group_of = HashMap::new();
        let mut groups = HashMap::new();
        for (group_id, group) in &self.groups {
            let here = group.get("windowId").and_then(Value::as_str);
            if here.is_some_and(|here| here != id)
                || text(group, "profileId") != profile
                || group.get("pinned").and_then(Value::as_bool) != Some(true)
            {
                continue;
            }
            groups.insert(*group_id, *group);
            for tab in strings(group.get("tabIds")) {
                group_of.insert(tab, *group_id);
            }
        }
        let splits = (self.splits.iter())
            .filter(|split| text(split, "windowId") == id)
            .copied()
            .collect();
        Pins {
            tabs,
            group_of,
            groups,
            splits,
        }
    }

    fn today(&self, profile: &str) -> Vec<Tab> {
        let mut today = Vec::new();
        for window in &self.windows {
            for (_, tab) in self.window_tabs(window) {
                if text(tab, "profileId") != profile || pin(tab).is_some() {
                    continue;
                }
                let url = text(tab, "url");
                if quiet(url) || !opens_here(url) {
                    continue;
                }
                today.push(Tab {
                    url: url.into(),
                    name: text(tab, "customTitle").trim().into(),
                });
            }
        }
        today
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pin<'a> {
    Row,
    Tile(Option<&'a str>),
}

fn pin(tab: &Value) -> Option<Pin<'_>> {
    match tab.get("pin") {
        Some(pin @ Value::Object(_)) => match text(pin, "as") {
            "row" => Some(Pin::Row),
            "tile" => Some(Pin::Tile(pin.pointer("/folder/id").and_then(Value::as_str))),
            _ => None,
        },
        Some(_) => None,
        None if tab.get("pinned").and_then(Value::as_bool) == Some(true) => {
            if tab.get("pinnedAsRow").and_then(Value::as_bool) == Some(true) {
                Some(Pin::Row)
            } else {
                Some(Pin::Tile(
                    tab.pointer("/tileFolder/id").and_then(Value::as_str),
                ))
            }
        }
        None => None,
    }
}

fn pinned_tab(tab: &Value) -> Option<Tab> {
    let url = ["pinnedUrl", "url"]
        .iter()
        .map(|key| text(tab, key))
        .find(|url| !url.is_empty())?;
    Some(Tab {
        url: url.into(),
        name: text(tab, "customTitle").trim().into(),
    })
}

const DEEPEST: usize = 64;

#[derive(Default)]
struct Pins<'a> {
    tabs: Vec<(&'a str, &'a Value)>,
    group_of: HashMap<&'a str, &'a str>,
    groups: HashMap<&'a str, &'a Value>,
    splits: Vec<&'a Value>,
}

enum Entry<'a> {
    Tab(Tab),
    Split(Split),
    Group(&'a str),
}

impl<'a> Pins<'a> {
    fn parked(parked: &'a Value) -> Pins<'a> {
        let mut pins = Pins::default();
        for tab in rows(parked.get("tabs")) {
            let Some(id) = tab.get("id").and_then(Value::as_str) else {
                continue;
            };
            if private(text(tab, "profileId")) || pin(tab).is_none() {
                continue;
            }
            pins.tabs.push((id, tab));
            if let Some(group) = tab.get("groupId").and_then(Value::as_str) {
                pins.group_of.insert(id, group);
            }
        }
        for group in rows(parked.get("groups")) {
            if let Some(id) = group.get("id").and_then(Value::as_str) {
                pins.groups.insert(id, group);
            }
        }
        pins.splits = rows(parked.get("splits")).collect();
        pins
    }

    fn each(&self, wanted: impl Fn(Pin) -> bool) -> Vec<(&'a str, &'a Value)> {
        let mut seen = HashSet::new();
        (self.tabs.iter().copied())
            .filter(|(_, tab)| pin(tab).is_some_and(&wanted))
            .filter(|(_, tab)| match tab.get("pinKey").and_then(Value::as_str) {
                Some(key) => seen.insert(key),
                None => true,
            })
            .collect()
    }

    fn tiles(&self, found: &mut Found) -> Vec<Tab> {
        let tiles = self.each(|pin| matches!(pin, Pin::Tile(_)));
        let folders: HashSet<&str> = (tiles.iter())
            .filter_map(|(_, tab)| match pin(tab) {
                Some(Pin::Tile(folder)) => folder,
                _ => None,
            })
            .collect();
        found.leave_out(TOP_APPS_FOLDER, folders.len());
        let tiles: Vec<Tab> = tiles
            .iter()
            .filter_map(|(_, tab)| pinned_tab(tab))
            .collect();
        let pages = tiles.len();
        let tiles: Vec<Tab> = tiles
            .into_iter()
            .filter(|tab| opens_here(&tab.url))
            .collect();
        found.leave_out(NOT_WEB_PAGE, pages - tiles.len());
        tiles
    }

    fn rows(&self, found: &mut Found) -> Vec<Node> {
        let rows = self.each(|pin| pin == Pin::Row);
        let mut tabs: HashMap<&str, Tab> = HashMap::new();
        let mut order: Vec<&str> = Vec::new();
        for (id, tab) in &rows {
            match pinned_tab(tab).filter(|tab| opens_here(&tab.url)) {
                Some(tab) => {
                    tabs.insert(id, tab);
                    order.push(id);
                }
                None => found.leave_out(NOT_WEB_PAGE, 1),
            }
        }
        let mut split_of: HashMap<&str, usize> = HashMap::new();
        let mut splits: Vec<(Vec<&str>, bool)> = Vec::new();
        for split in &self.splits {
            let (ids, stacked_slot) = slots(split);
            let ids: Vec<&str> = (ids.into_iter())
                .filter(|id| tabs.contains_key(id) && !split_of.contains_key(id))
                .collect();
            if ids.len() < 2 {
                continue;
            }
            if stacked_slot {
                found.leave_out(STACKED_SPLIT, 1);
            }
            let stacked = !stacked_slot && text(split, "orientation") == "vertical";
            for id in &ids {
                split_of.insert(id, splits.len());
            }
            splits.push((ids, stacked));
        }
        let mut root: Vec<Entry> = Vec::new();
        let mut kids: HashMap<&str, Vec<Entry>> = HashMap::new();
        let mut placed: HashSet<&str> = HashSet::new();
        let mut done: HashSet<usize> = HashSet::new();
        for id in order {
            let entry = match split_of.get(id) {
                Some(&at) if !done.insert(at) => continue,
                Some(&at) => {
                    let (ids, stacked) = &splits[at];
                    let mut tabs: Vec<Tab> = ids.iter().filter_map(|id| tabs.remove(id)).collect();
                    let after = tabs.split_off(tabs.len().min(SPLIT_TABS));
                    let split = Entry::Split(Split {
                        tabs,
                        name: String::new(),
                        icon: String::new(),
                        stacked: *stacked,
                    });
                    let chain = self.chain(id);
                    self.place(split, &chain, &mut root, &mut kids, &mut placed);
                    for tab in after {
                        self.place(Entry::Tab(tab), &chain, &mut root, &mut kids, &mut placed);
                    }
                    continue;
                }
                None => match tabs.remove(id) {
                    Some(tab) => Entry::Tab(tab),
                    None => continue,
                },
            };
            let chain = self.chain(id);
            self.place(entry, &chain, &mut root, &mut kids, &mut placed);
        }
        self.nodes(root, &mut kids, 0)
    }

    fn chain(&self, tab: &str) -> Vec<&'a str> {
        let mut chain = Vec::new();
        let mut at = self.group_of.get(tab).copied();
        while let Some(id) = at {
            let Some(group) = self.groups.get(id) else {
                break;
            };
            if chain.contains(&id) || chain.len() > DEEPEST {
                break;
            }
            chain.push(id);
            at = group.get("parentId").and_then(Value::as_str);
        }
        chain.reverse();
        chain
    }

    fn place(
        &self,
        entry: Entry<'a>,
        chain: &[&'a str],
        root: &mut Vec<Entry<'a>>,
        kids: &mut HashMap<&'a str, Vec<Entry<'a>>>,
        placed: &mut HashSet<&'a str>,
    ) {
        let mut parent: Option<&'a str> = None;
        for group in chain {
            if placed.insert(group) {
                let list = match parent {
                    Some(parent) => kids.entry(parent).or_default(),
                    None => &mut *root,
                };
                list.push(Entry::Group(group));
            }
            parent = Some(group);
        }
        match parent {
            Some(parent) => kids.entry(parent).or_default().push(entry),
            None => root.push(entry),
        }
    }

    fn nodes(
        &self,
        entries: Vec<Entry<'a>>,
        kids: &mut HashMap<&'a str, Vec<Entry<'a>>>,
        depth: usize,
    ) -> Vec<Node> {
        let mut nodes = Vec::new();
        for entry in entries {
            match entry {
                Entry::Tab(tab) => nodes.push(Node::Tab(tab)),
                Entry::Split(split) if split.tabs.len() < 2 => {
                    nodes.extend(split.tabs.into_iter().map(Node::Tab));
                }
                Entry::Split(split) => nodes.push(Node::Split(split)),
                Entry::Group(id) => {
                    let children = kids.remove(id).unwrap_or_default();
                    if depth > DEEPEST {
                        continue;
                    }
                    let name = self.groups.get(id).map_or("", |group| text(group, "name"));
                    nodes.push(Node::Folder {
                        name: folder_name(name),
                        children: self.nodes(children, kids, depth + 1),
                    });
                }
            }
        }
        nodes
    }
}

fn slots(split: &Value) -> (Vec<&str>, bool) {
    if split.get("slots").is_none() {
        return (
            strings(split.get("tabIds").or(split.get("ids"))).collect(),
            false,
        );
    }
    let mut ids = Vec::new();
    let mut stacked = false;
    for slot in rows(split.get("slots")) {
        if let Some(id) = slot.get("tabId").and_then(Value::as_str) {
            ids.push(id);
        } else if slot.get("stack").is_some() {
            stacked = true;
            ids.extend(strings(slot.get("stack")));
        }
    }
    (ids, stacked)
}

fn space_icon(icon: &str) -> Option<String> {
    let icon = icon.trim();
    let Some(symbol) = icon.strip_prefix("symbol:") else {
        return (!icon.is_empty() && icon.chars().count() <= 16).then(|| icon.into());
    };
    let symbol = symbol.strip_suffix(".fill").unwrap_or(symbol);
    let ours = match symbol {
        "star" | "bookmark" | "heart" | "flag" | "bolt" | "triangle" | "asterisk" | "bell"
        | "lightbulb" | "folder" | "tray" | "calendar" | "envelope" | "book" | "terminal"
        | "square" | "circle" | "moon" | "leaf" | "cloud" | "gift" | "dumbbell" | "airplane"
        | "video" | "bandage" | "baseball" | "map" | "receipt" => symbol,
        "square.on.circle" | "shapes" => "shapes",
        "square.grid.2x2" => "squares",
        "circle.grid.3x3" | "square.grid.3x3" => "dots",
        "square.3.layers.3d" | "square.stack.3d.up" => "layers",
        "cylinder" | "cylinder.split.1x2" | "externaldrive" => "database",
        "tray.2" | "tray.full" => "trays",
        "square.on.square" | "doc.on.doc" => "two-squares",
        "checkmark.square" => "checkbox",
        "doc" | "doc.text" => "page",
        "books.vertical" | "book.closed" => "book",
        "bubble.left" | "bubble.left.and.bubble.right" | "message" => "chat",
        "person.2" | "person.3" => "people",
        "wrench" | "hammer" | "wrench.and.screwdriver" => "tools",
        "oval" => "egg",
        "moon.stars" => "moon",
        "sun.max" => "sun",
        "globe" | "globe.americas" | "globe.europe.africa" | "globe.asia.australia" => "planet",
        "pawprint" => "paw",
        "basket" | "cart" | "bag" => "basket",
        "bed.double" => "bed",
        "fork.knife" => "fork-knife",
        "figure.run" | "figure.strengthtraining.traditional" => "dumbbell",
        "music.note" | "music.note.list" => "music",
        "paintpalette" | "paintbrush" => "palette",
        "chevron.left.forwardslash.chevron.right" => "code",
        "flame" => "campfire",
        "hand.thumbsup" => "thumbs-up",
        "tram" | "train.side.front.car" => "train",
        _ => return None,
    };
    let known = crate::space_icon::GLYPHS
        .iter()
        .position(|(each, _)| *each == ours)?;
    Some(crate::space_icon::glyph(known))
}

fn theme(profile: &Value) -> Option<Theme> {
    let Some(theme) = profile.get("theme").filter(|theme| theme.is_object()) else {
        return swatch(text(profile, "color")).map(Theme::of_color);
    };
    let main = look(theme)?;
    let dark = theme.get("dark").and_then(look);
    let appearance = match text(theme, "mode") {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::Automatic,
    };
    Some(match (appearance, dark) {
        (Appearance::Automatic, Some(dark)) => Theme {
            dark: Some(dark.look()),
            ..main
        },
        (Appearance::Dark, Some(dark)) => Theme { appearance, ..dark },
        _ => Theme { appearance, ..main },
    })
}

fn swatch(name: &str) -> Option<u32> {
    Some(match name {
        "plum" => 0x8e4b7d,
        "blue" => 0x3b82f6,
        "purple" => 0x8b5cf6,
        "pink" => 0xec4899,
        "red" => 0xef4444,
        "orange" => 0xf97316,
        "yellow" => 0xeab308,
        "green" => 0x22c55e,
        _ => return None,
    })
}

fn look(look: &Value) -> Option<Theme> {
    let colors: Vec<u32> = rows(look.get("stops"))
        .filter_map(|stop| color(stop.get("color")?))
        .take(MAX_COLORS)
        .collect();
    let main = *colors.first()?;
    let factor = |key: &str| {
        look.get(key)
            .and_then(Value::as_f64)
            .map(|value| value.clamp(0., 1.) as f32)
    };
    let theme = Theme::of_color(main).with_count(colors.len());
    Some(Theme {
        intensity: factor("intensity").unwrap_or(theme.intensity),
        grain: factor("grain").unwrap_or(0.),
        texture: match text(look, "texture") {
            "sand" => Texture::Dust,
            "denim" => Texture::Weave,
            "tweed" => Texture::Fleck,
            _ => Texture::Noise,
        },
        third: colors.get(2).copied(),
        places: places(&theme, &colors),
        ..theme
    })
}

fn places(theme: &Theme, colors: &[u32]) -> Option<[Place; 2]> {
    let place = |index: usize| match colors.get(index) {
        Some(&color) => {
            let at = Theme::of_color(color);
            place_of(theme.x, theme.y, at.x, at.y)
        }
        None => theme.place(index),
    };
    (theme.count > 1).then(|| [place(1), place(2)])
}

fn color(color: &Value) -> Option<u32> {
    let channel = |key: &str| {
        let value = color.get(key)?.as_f64()?;
        Some((value.clamp(0., 1.) * 255.).round() as u32)
    };
    Some(channel("r")? << 16 | channel("g")? << 8 | channel("b")?)
}

#[cfg(test)]
#[path = "ardia_tests.rs"]
mod tests;
