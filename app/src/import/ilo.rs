use std::collections::HashMap;
use std::path::PathBuf;

use base64::Engine;
use serde_json::Value;

use super::found::{Found, FromProfile, Node, Space, SpaceFrom, Tab};
use super::read::ReadError;
use super::sources::Source;

pub const SESSION: &str = "Spaces.json";

pub fn files(source: &Source) -> Vec<PathBuf> {
    let path = source.dir.join(SESSION);
    (path.is_file()).then_some(path).into_iter().collect()
}

pub fn read(source: &Source) -> Result<Option<Found>, ReadError> {
    let Some(path) = files(source).into_iter().next() else {
        return Ok(None);
    };
    Ok(Some(parse(&std::fs::read_to_string(path)?)?))
}

pub fn parse(json: &str) -> Result<Found, String> {
    let root: Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let spaces =
        (root.get("spaces").and_then(Value::as_array)).ok_or("no Spaces in ilo's session")?;
    let mut favorites = tabs(root.get("favorites"));
    let mut found = Found::default();
    for space in spaces.iter().filter(|space| space.get("agent").is_none()) {
        for tab in tabs(space.get("favorites")) {
            if !favorites.iter().any(|kept| kept.url == tab.url) {
                favorites.push(tab);
            }
        }
        let name = (space.get("name").and_then(Value::as_str)).unwrap_or_default();
        let pinned = pinned(space.get("pinned"));
        let today = tabs(space.get("today"));
        if pinned.is_empty() && today.is_empty() {
            continue;
        }
        found.spaces.push(Space {
            from: SpaceFrom::Sidebar,
            name: match name.trim() {
                "" => "ilo".into(),
                name => name.into(),
            },
            profile: FromProfile::Default,
            icon: String::new(),
            theme: None,
            pinned,
            today,
        });
    }
    if !favorites.is_empty() {
        found.favorites.push((FromProfile::Default, favorites));
    }
    Ok(found)
}

fn tabs(list: Option<&Value>) -> Vec<Tab> {
    (list.and_then(Value::as_array).into_iter().flatten())
        .filter_map(tab)
        .collect()
}

fn tab(saved: &Value) -> Option<Tab> {
    let history: Vec<Option<(String, String)>> = (saved.get("history").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .map(|entry| entry.as_str().and_then(navigation))
        .collect();
    let current = (saved.get("current").and_then(Value::as_u64)).unwrap_or(0) as usize;
    let shown = (history.get(current).or(history.last())).cloned().flatten();
    let pinned = (saved.get("pinned_url").and_then(Value::as_str)).map(String::from);
    let url = pinned
        .clone()
        .or_else(|| shown.as_ref().map(|(url, _)| url.clone()))?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    let custom = (saved.get("name").and_then(Value::as_str))
        .filter(|name| !name.trim().is_empty())
        .map(String::from);
    let name = custom.unwrap_or_else(|| match (pinned, shown) {
        (Some(pinned), shown) if shown.as_ref().is_none_or(|(at, _)| !same_page(at, &pinned)) => {
            (history.iter().flatten())
                .find(|(at, title)| same_page(at, &pinned) && !title.trim().is_empty())
                .map(|(_, title)| title.clone())
                .unwrap_or_else(|| site(&pinned))
        }
        (_, shown) => shown.map(|(_, title)| title).unwrap_or_default(),
    });
    Some(Tab { url, name })
}

fn page(url: &str) -> &str {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    url[..end].trim_end_matches('/')
}

fn same_page(a: &str, b: &str) -> bool {
    page(a).eq_ignore_ascii_case(page(b))
}

fn site(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split(':').next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

enum Row {
    Tab(Tab),
    Folder(String),
}

fn pinned(list: Option<&Value>) -> Vec<Node> {
    let mut folders: HashMap<String, (String, Vec<Row>)> = HashMap::new();
    let mut top: Vec<Row> = Vec::new();
    let rows = list.and_then(Value::as_array).into_iter().flatten();
    let mut placed: Vec<(Option<String>, Row)> = Vec::new();
    for (at, saved) in rows.enumerate() {
        let parent = saved
            .get("parent")
            .and_then(Value::as_str)
            .map(String::from);
        match saved.get("folder").and_then(Value::as_str) {
            Some(name) => {
                let id = (saved.get("id").and_then(Value::as_str).map(String::from))
                    .unwrap_or_else(|| format!("#{at}"));
                folders.insert(id.clone(), (name.into(), Vec::new()));
                placed.push((parent, Row::Folder(id)));
            }
            None => {
                if let Some(tab) = tab(saved) {
                    placed.push((parent, Row::Tab(tab)));
                }
            }
        }
    }
    for (parent, row) in placed {
        match parent.and_then(|parent| folders.get_mut(&parent)) {
            Some((_, children)) => children.push(row),
            None => top.push(row),
        }
    }
    nodes(top, &mut folders, 0)
}

fn nodes(
    rows: Vec<Row>,
    folders: &mut HashMap<String, (String, Vec<Row>)>,
    depth: usize,
) -> Vec<Node> {
    (rows.into_iter())
        .filter_map(|row| match row {
            Row::Tab(tab) => Some(Node::Tab(tab)),
            Row::Folder(id) if depth < 8 => {
                let (name, children) = folders.remove(&id)?;
                Some(Node::Folder {
                    name,
                    children: nodes(children, folders, depth + 1),
                })
            }
            Row::Folder(_) => None,
        })
        .collect()
}

pub fn navigation(saved: &str) -> Option<(String, String)> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(saved)
        .ok()?;
    let mut at = 4;
    let int = |at: &mut usize| -> Option<i32> {
        let read = i32::from_le_bytes(bytes.get(*at..*at + 4)?.try_into().ok()?);
        *at += 4;
        Some(read)
    };
    int(&mut at)?;
    let length = usize::try_from(int(&mut at)?).ok()?;
    let url = String::from_utf8(bytes.get(at..at + length)?.to_vec()).ok()?;
    at += length.next_multiple_of(4);
    let units = usize::try_from(int(&mut at)?).ok()?;
    let title: Vec<u16> = (bytes.get(at..at + units * 2)?.chunks_exact(2))
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Some((url, String::from_utf16_lossy(&title)))
}

#[cfg(test)]
pub fn pickled(url: &str, title: &str) -> String {
    let mut payload = Vec::new();
    let pad = |payload: &mut Vec<u8>| {
        while payload.len() % 4 != 0 {
            payload.push(0);
        }
    };
    payload.extend(0i32.to_le_bytes());
    payload.extend((url.len() as i32).to_le_bytes());
    payload.extend(url.as_bytes());
    pad(&mut payload);
    let title: Vec<u16> = title.encode_utf16().collect();
    payload.extend((title.len() as i32).to_le_bytes());
    for unit in title {
        payload.extend(unit.to_le_bytes());
    }
    pad(&mut payload);
    payload.extend(0i32.to_le_bytes());
    let mut pickle = (payload.len() as u32).to_le_bytes().to_vec();
    pickle.extend(payload);
    base64::engine::general_purpose::STANDARD.encode(pickle)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_navigation_pickles() {
        let saved = pickled("https://example.com/a", "Exämple ✓");
        assert_eq!(
            navigation(&saved),
            Some(("https://example.com/a".into(), "Exämple ✓".into()))
        );
        assert_eq!(navigation("not base64!"), None);
        assert_eq!(navigation(""), None);
    }

    #[test]
    fn a_wandered_pin_is_named_for_its_home_not_the_page_it_shows() {
        let video = "https://www.youtube.com/watch?v=abc";
        let trivia = "Can 20 Marvel Nerds Beat Me at Marvel Trivia? - YouTube";
        let wandered = |history: Vec<String>| {
            let current = history.len() - 1;
            json!({"history": history, "current": current,
                   "pinned_url": "https://www.youtube.com/"})
        };
        let from_history = wandered(vec![
            pickled("https://www.youtube.com/", "YouTube"),
            pickled(video, trivia),
        ]);
        assert_eq!(tab(&from_history).unwrap().name, "YouTube");
        assert_eq!(tab(&from_history).unwrap().url, "https://www.youtube.com/");
        let no_home = wandered(vec![pickled(video, trivia)]);
        assert_eq!(tab(&no_home).unwrap().name, "youtube.com");
        let at_home = wandered(vec![
            pickled(video, trivia),
            pickled("https://www.youtube.com", "YouTube"),
        ]);
        assert_eq!(tab(&at_home).unwrap().name, "YouTube");
        let mut named = no_home.clone();
        named["name"] = json!("Videos");
        assert_eq!(tab(&named).unwrap().name, "Videos");
        let session = json!({"favorites": [no_home], "spaces": []}).to_string();
        assert_eq!(
            parse(&session).unwrap().favorites[0].1[0].name,
            "youtube.com"
        );
    }

    #[test]
    fn reads_spaces_pins_folders_today_and_favorites() {
        let history = |url: &str, title: &str| json!([pickled(url, title)]);
        let session = json!({
            "favorites": [
                {"history": history("https://mail.example/", "Mail"), "current": 0,
                 "pinned_url": "https://mail.example/"},
            ],
            "spaces": [
                {
                    "name": "Studio",
                    "pinned": [
                        {"folder": "Work", "open": true, "id": "f1"},
                        {"history": history("https://docs.example/x", "Doc X"), "current": 0,
                         "pinned_url": "https://docs.example/", "name": "Docs", "parent": "f1"},
                        {"folder": "Deep", "open": false, "id": "f2", "parent": "f1"},
                        {"history": history("https://deep.example/", "Deep"), "current": 0,
                         "pinned_url": "https://deep.example/", "parent": "f2"},
                        {"history": history("https://top.example/", "Top"), "current": 0,
                         "pinned_url": "https://top.example/"},
                    ],
                    "today": [
                        {"history": json!([pickled("https://a.example/", "A"),
                                           pickled("https://b.example/", "B")]), "current": 1},
                        {"history": history("chrome://settings", "Settings"), "current": 0},
                    ],
                    "favorites": [
                        {"history": history("https://cal.example/", "Calendar"), "current": 0,
                         "pinned_url": "https://cal.example/"},
                    ],
                },
                {"name": "Claude", "pinned": [],
                 "today": [{"history": history("https://agent.example/", "Agent"), "current": 0}],
                 "agent": {"id": "a", "name": "Claude"}},
                {"name": "Empty", "pinned": [], "today": []},
            ],
        })
        .to_string();
        let found = parse(&session).unwrap();
        assert_eq!(found.spaces.len(), 1, "no agent or empty Spaces");
        let studio = &found.spaces[0];
        assert_eq!(studio.name, "Studio");
        let tab = |url: &str, name: &str| {
            Node::Tab(Tab {
                url: url.into(),
                name: name.into(),
            })
        };
        assert_eq!(
            studio.pinned,
            [
                Node::Folder {
                    name: "Work".into(),
                    children: vec![
                        tab("https://docs.example/", "Docs"),
                        Node::Folder {
                            name: "Deep".into(),
                            children: vec![tab("https://deep.example/", "Deep")],
                        },
                    ],
                },
                tab("https://top.example/", "Top"),
            ]
        );
        assert_eq!(
            studio.today,
            [Tab {
                url: "https://b.example/".into(),
                name: "B".into()
            }]
        );
        let names: Vec<&str> = (found.favorites[0].1.iter())
            .map(|tab| tab.name.as_str())
            .collect();
        assert_eq!(names, ["Mail", "Calendar"]);
        assert!(parse("{}").is_err());
    }
}
