use std::path::Path;
use std::time::SystemTime;

use plist::{Dictionary, Value};

use super::found::{Node, Page, Tab, opens_here};
use super::read::{Copy, micros};
use super::read::{Kind, Read, ReadError, folder_name, pinned};

const FROM_2001: f64 = 978_307_200.;

const BAR: &str = "BookmarksBar";
const MENU: &str = "BookmarksMenu";
const READING_LIST: &str = "com.apple.ReadingList";
const MARKUP_DEEPEST: usize = 256;

fn nests_too_deep(file: &[u8]) -> bool {
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(found) = file[at..].iter().position(|byte| *byte == b'<') {
        at += found;
        let tag = &file[at..];
        if tag.starts_with(b"<dict>") || tag.starts_with(b"<array>") {
            depth += 1;
            if depth > MARKUP_DEEPEST {
                return true;
            }
        } else if tag.starts_with(b"</dict>") || tag.starts_with(b"</array>") {
            depth = depth.saturating_sub(1);
        }
        at += 1;
    }
    false
}

pub fn read(path: &Path, picked: &[Kind], since: SystemTime) -> Result<Read, ReadError> {
    let wants = |kind| picked.contains(&kind);
    let there = |file: &Path| !matches!(file.try_exists(), Ok(false));
    let mut read = Read::default();
    let file = path.join("Bookmarks.plist");
    if (wants(Kind::Bookmarks) || wants(Kind::ReadingList)) && there(&file) {
        let file = std::fs::read(file)?;
        read.pinned = bookmarks(&file, wants(Kind::Bookmarks), wants(Kind::ReadingList))?;
    }
    let file = path.join("History.db");
    if wants(Kind::History) && there(&file) {
        read.pages = history(&file, since)?;
    }
    Ok(read)
}

pub fn bookmarks(file: &[u8], bookmarks: bool, reading_list: bool) -> Result<Vec<Node>, String> {
    if nests_too_deep(file) {
        return Err("the bookmarks are nested too deeply".into());
    }
    let root = Value::from_reader(std::io::Cursor::new(file)).map_err(|error| error.to_string())?;
    let root = root.as_dictionary().ok_or("no bookmarks in the file")?;
    let mut bar = None;
    let mut folders = Vec::new();
    let mut list = None;
    let mut loose = Vec::new();
    for child in children(root) {
        let title = text(child, "Title");
        match (title.as_str(), kind(child)) {
            (BAR, Some(List)) if bookmarks => {
                bar = Some(("Favorites Bar".to_string(), nodes(child, 0)))
            }
            (MENU, Some(List)) if bookmarks => loose.extend(nodes(child, 0)),
            (READING_LIST, Some(List)) if reading_list => {
                list = Some(("Reading List".to_string(), nodes(child, 0)))
            }
            (BAR | MENU | READING_LIST, _) => {}
            (_, Some(List)) if bookmarks => folders.extend(kept_folder(child, 0)),
            (_, Some(Leaf)) if bookmarks => loose.extend(tab(child).map(Node::Tab)),
            _ => {}
        }
    }
    let mut kept = pinned(bar, vec![("Bookmarks Menu".to_string(), loose)]);
    kept.extend(folders);
    kept.extend(pinned(None, list.into_iter().collect()));
    Ok(kept)
}

#[derive(Clone, Copy, PartialEq)]
enum Type {
    List,
    Leaf,
}
use Type::*;

fn kind(node: &Dictionary) -> Option<Type> {
    match node.get("WebBookmarkType")?.as_string()? {
        "WebBookmarkTypeList" => Some(List),
        "WebBookmarkTypeLeaf" => Some(Leaf),
        _ => None,
    }
}

fn children(node: &Dictionary) -> impl Iterator<Item = &Dictionary> {
    let children = node.get("Children").and_then(Value::as_array);
    children
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
}

fn text(node: &Dictionary, key: &str) -> String {
    let text = node.get(key).and_then(Value::as_string);
    text.unwrap_or_default().trim().into()
}

const DEEPEST: usize = 64;

fn nodes(folder: &Dictionary, depth: usize) -> Vec<Node> {
    if depth > DEEPEST {
        return Vec::new();
    }
    children(folder)
        .filter_map(|child| match kind(child)? {
            Leaf => tab(child).map(Node::Tab),
            List => kept_folder(child, depth),
        })
        .collect()
}

fn kept_folder(list: &Dictionary, depth: usize) -> Option<Node> {
    let made_empty = (list.get("Children").and_then(Value::as_array)).is_none_or(Vec::is_empty);
    let children = nodes(list, depth + 1);
    (!children.is_empty() || made_empty).then(|| Node::Folder {
        name: folder_name(&text(list, "Title")),
        children,
    })
}

fn tab(leaf: &Dictionary) -> Option<Tab> {
    let url = text(leaf, "URLString");
    let title = leaf
        .get("URIDictionary")
        .and_then(Value::as_dictionary)
        .map(|uri| text(uri, "title"))
        .unwrap_or_default();
    opens_here(&url).then_some(Tab { url, name: title })
}

pub fn history(path: &Path, since: SystemTime) -> Result<Vec<Page>, ReadError> {
    let copy = Copy::of(path)?;
    let db = copy.open()?;
    let mut query = db.prepare(
        "SELECT i.url, v.title, i.visit_count, MAX(v.visit_time) AS last FROM history_items i \
         JOIN history_visits v ON v.history_item = i.id WHERE v.visit_time > ?1 \
         GROUP BY i.id ORDER BY last DESC",
    )?;
    let since = micros(since) as f64 / 1e6 - FROM_2001;
    let rows = query.query_map([since], |row| {
        Ok(Page {
            url: row.get(0)?,
            title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            visits: row.get::<_, i64>(2)?.max(1) as u32,
            typed: 0,
            last_visit: ((row.get::<_, f64>(3)? + FROM_2001) * 1e6) as i64,
        })
    })?;
    let mut pages = Vec::new();
    for page in rows {
        let page = page?;
        if opens_here(&page.url) {
            pages.push(page);
        }
    }
    Ok(pages)
}
