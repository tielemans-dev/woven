use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::found::{Found, FromProfile, Node, Page, Tab};
use super::read::{self, Kind};
use super::sources::{BROWSERS, Os, Profile, Roots, Source};
use super::{arc, ardia, chromium, firefox, html, safari, session, sources, zen};

const SMALL_STACK: usize = 512 << 10;
const FROM_1601: i64 = 11_644_473_600_000_000;

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import")
}

fn fixture(path: &str) -> String {
    fs::read_to_string(here().join(path)).unwrap()
}

fn quietly<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name(what.into())
        .stack_size(SMALL_STACK)
        .spawn(work)
        .unwrap()
        .join()
        .unwrap_or_else(|_| panic!("{what} panicked"))
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ilo-adversarial-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn put(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                into.insert(path.clone(), Vec::new());
                walk(&path, into);
            } else {
                into.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(dir, &mut files);
    files
}

fn garbage(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    (0..len)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u8
        })
        .collect()
}

fn corrupt_files(valid: &[u8]) -> Vec<Vec<u8>> {
    let mut files = vec![
        Vec::new(),
        vec![0],
        vec![0; 4096],
        vec![0xff; 4096],
        garbage(1, 1),
        garbage(100, 2),
        garbage(70_000, 3),
        valid.iter().take(valid.len() / 2).copied().collect(),
        valid
            .iter()
            .take(valid.len().saturating_sub(1))
            .copied()
            .collect(),
        valid.iter().take(16).copied().collect(),
    ];
    let mut flipped = valid.to_vec();
    for at in (0..flipped.len()).step_by(7) {
        flipped[at] ^= 0x5a;
    }
    files.push(flipped);
    files
}

const HOSTILE_STRINGS: [&str; 16] = [
    "",
    " ",
    "../../etc/passwd",
    "..\\..\\windows\\system32",
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "file:///etc/passwd",
    "vbscript:msgbox(1)",
    "http://a\0b/",
    "http://exa\u{7}mple.com/\r\nSet-Cookie: x=1",
    "https://\u{202e}moc.elpmaxe",
    "\u{feff}\u{0}\u{1b}[2J",
    "%00%2e%2e%2f",
    "\u{fffd}\u{fffd}\u{d7ff}\u{10ffff}",
    "x",
];

fn hostile_strings() -> Vec<String> {
    let mut strings: Vec<String> = HOSTILE_STRINGS
        .iter()
        .map(|each| each.to_string())
        .collect();
    strings.push(format!("https://example.com/{}", "a".repeat(2 << 20)));
    strings.push("é".repeat(1 << 20));
    strings
}

fn hostile_numbers() -> Vec<Value> {
    vec![
        json!(-1),
        json!(0),
        json!(i64::MIN),
        json!(i64::MAX),
        json!(u64::MAX),
        json!(-1.5),
        json!(1e308),
        json!(-1e308),
        json!(f64::MIN_POSITIVE),
        Value::Null,
        json!(true),
        json!([]),
        json!({}),
    ]
}

fn leaves(value: &Value, at: &mut Vec<String>, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, each) in map {
                at.push(key.replace('~', "~0").replace('/', "~1"));
                leaves(each, at, out);
                at.pop();
            }
        }
        Value::Array(list) => {
            for (n, each) in list.iter().enumerate() {
                at.push(n.to_string());
                leaves(each, at, out);
                at.pop();
            }
        }
        _ => out.push(format!("/{}", at.join("/"))),
    }
}

fn replace_all(value: &Value, with: &dyn Fn(&Value) -> Option<Value>) -> Value {
    if let Some(replaced) = with(value) {
        return replaced;
    }
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, each)| (key.clone(), replace_all(each, with)))
                .collect(),
        ),
        Value::Array(list) => {
            Value::Array(list.iter().map(|each| replace_all(each, with)).collect())
        }
        other => other.clone(),
    }
}

fn mutations(valid: &Value) -> Vec<Value> {
    let mut all = Vec::new();
    for string in hostile_strings() {
        let string = Value::String(string);
        all.push(replace_all(valid, &|each| {
            each.is_string().then(|| string.clone())
        }));
    }
    for number in hostile_numbers() {
        all.push(replace_all(valid, &|each| {
            each.is_number().then(|| number.clone())
        }));
    }
    all.push(replace_all(valid, &|each| {
        each.is_string().then(|| Value::Null)
    }));
    let mut pointers = Vec::new();
    leaves(valid, &mut Vec::new(), &mut pointers);
    for pointer in pointers {
        for with in [Value::Null, json!(""), json!([]), json!({})] {
            let mut each = valid.clone();
            *each.pointer_mut(&pointer).unwrap() = with;
            all.push(each);
        }
        let mut removed = valid.clone();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        match removed.pointer_mut(parent) {
            Some(Value::Object(map)) => {
                map.remove(&key.replace("~1", "/").replace("~0", "~"));
            }
            Some(Value::Array(list)) => {
                list.remove(key.parse().unwrap());
            }
            _ => {}
        }
        all.push(removed);
    }
    all
}

fn json_texts(valid: &str) -> Vec<String> {
    let mut texts = vec![
        String::new(),
        "\0".into(),
        "null".into(),
        "true".into(),
        "12".into(),
        "\"text\"".into(),
        "[]".into(),
        "{}".into(),
        "{".into(),
        "[[[[".into(),
        "{\"a\":".into(),
        "\u{feff}{}".into(),
        "[".repeat(100_000),
        "{\"a\":".repeat(100_000),
        format!("{{\"k\":{}}}", "1".repeat(100_000)),
    ];
    for bytes in corrupt_files(valid.as_bytes()) {
        texts.push(String::from_utf8_lossy(&bytes).into_owned());
    }
    texts
}

fn web_only(nodes: &[Node]) {
    for node in nodes {
        match node {
            Node::Tab(tab) => web_page(&tab.url),
            Node::Folder { children, .. } => web_only(children),
            Node::Split(split) => split.tabs.iter().for_each(|tab| web_page(&tab.url)),
        }
    }
}

fn web_page(url: &str) {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    assert!(
        matches!(scheme.as_deref(), Some("http" | "https" | "file")),
        "a {url:.60?} came through"
    );
    assert!(
        !url.chars().any(char::is_control),
        "a URL with a control character came through: {url:.60?}"
    );
}

fn web_found(found: &Found) {
    let tabs = |tabs: &[Tab]| tabs.iter().for_each(|tab| web_page(&tab.url));
    for space in &found.spaces {
        web_only(&space.pinned);
        tabs(&space.today);
    }
    for (_, nodes) in &found.favorites {
        tabs(nodes);
    }
    for (_, pages) in &found.history {
        pages.iter().for_each(|page| web_page(&page.url));
    }
}

fn web_pages(pages: &[Page]) {
    pages.iter().for_each(|page| web_page(&page.url));
}

#[test]
fn chromium_bookmarks_survive_hostile_json() {
    let valid = fixture("fixture-ardia/.config/ardia/Default/Bookmarks");
    let mut texts = json_texts(&valid);
    texts.extend(
        mutations(&serde_json::from_str(&valid).unwrap())
            .iter()
            .map(Value::to_string),
    );
    quietly("chromium bookmarks", move || {
        for text in texts {
            if let Ok(nodes) = chromium::bookmarks(&text) {
                web_only(&nodes);
            }
        }
    });
}

#[test]
fn chromium_bookmarks_pass_on_only_web_addresses_even_when_huge() {
    let urls: Vec<Value> = hostile_strings()
        .into_iter()
        .map(|url| json!({"type": "url", "name": url.clone(), "url": url}))
        .collect();
    let doc = json!({"roots": {"bookmark_bar": {"name": "Bar", "children": urls}}}).to_string();
    let nodes = quietly("chromium urls", move || chromium::bookmarks(&doc).unwrap());
    web_only(&nodes);
    assert!(!nodes.is_empty());
}

#[test]
fn deep_nesting_does_not_overflow_any_reader() {
    for depth in [65, 130, 600, 5000] {
        let chrome = format!(
            "{{\"roots\":{{\"bookmark_bar\":{{\"children\":[{}{{\"type\":\"url\",\"name\":\"deep\",\"url\":\"https://deep.example/\"}}{}]}}}}}}",
            "{\"type\":\"folder\",\"name\":\"f\",\"children\":[".repeat(depth),
            "]}".repeat(depth)
        );

        let netscape = format!(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL>{}<DT><A HREF=\"https://deep.example/\">deep</A>{}</DL>",
            "<DT><H3>f</H3><DL>".repeat(depth),
            "</DL>".repeat(depth)
        );

        let xml_plist = format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Children</key><array>{}{}</array></dict></plist>",
            "<dict><key>WebBookmarkType</key><string>WebBookmarkTypeList</string><key>Title</key><string>BookmarksBar</string><key>Children</key><array>"
                .repeat(depth),
            "</array></dict>".repeat(depth)
        );

        let mut items = vec![json!({"id": "root", "childrenIds": ["f0"]})];
        for n in 0..depth {
            let next = if n + 1 == depth {
                "tab".to_string()
            } else {
                format!("f{}", n + 1)
            };
            items.push(
                json!({"id": format!("f{n}"), "title": "f", "data": {"list": {}},
                "childrenIds": [next]}),
            );
        }
        items.push(json!({"id": "tab", "title": "t", "data": {"tab": {"savedURL": "https://deep.example/"}}}));
        let arc_doc = json!({"sidebar": {"containers": [{"spaces": [{"id": "s", "title": "S",
            "containerIDs": ["pinned", "root", "unpinned", "root"]}], "items": items}]}})
        .to_string();

        quietly("deep nesting", move || {
            if let Ok(nodes) = chromium::bookmarks(&chrome) {
                web_only(&nodes);
            }
            if let Ok(nodes) = html::bookmarks(&netscape) {
                web_only(&nodes);
            }
            if let Ok(nodes) = safari::bookmarks(xml_plist.as_bytes(), true, true) {
                web_only(&nodes);
            }
            if let Ok(found) = arc::parse(&arc_doc, None) {
                web_found(&found);
            }
        });
    }
}

#[test]
fn deeply_nested_binary_plist_does_not_overflow() {
    let mut bytes = b"bplist00".to_vec();
    for _ in 0..20_000 {
        bytes.push(0xA1);
        bytes.push(0);
    }
    bytes.extend(garbage(64, 9));
    quietly("binary plist", move || {
        let _ = safari::bookmarks(&bytes, true, true);
    });
}

#[test]
fn arc_survives_hostile_sidebars() {
    let valid = fixture("fixture/Library/Application Support/Arc/StorableSidebar.json");
    let routing = fixture("fixture/Library/Application Support/Arc/StorableLinkRouting.json");
    let mut texts = json_texts(&valid);
    texts.extend(
        mutations(&serde_json::from_str(&valid).unwrap())
            .iter()
            .map(Value::to_string),
    );
    let mut routings = json_texts(&routing);
    routings.extend(
        mutations(&serde_json::from_str(&routing).unwrap())
            .iter()
            .map(Value::to_string),
    );
    quietly("arc", move || {
        for text in &texts {
            if let Ok(found) = arc::parse(text, Some(&routing)) {
                web_found(&found);
            }
        }
        for text in &routings {
            if let Ok(found) = arc::parse(&valid, Some(text)) {
                web_found(&found);
            }
        }
    });
}

#[test]
fn arc_folders_that_contain_themselves_end() {
    let doc = json!({"sidebar": {"containers": [{"spaces": [{"id": "s", "title": "S",
    "containerIDs": ["pinned", "a", "unpinned", "a"]}],
    "items": [
        {"id": "a", "title": "a", "data": {"list": {}}, "childrenIds": ["b", "a"]},
        {"id": "b", "title": "b", "data": {"list": {}}, "childrenIds": ["a", "b", "t"]},
        {"id": "t", "title": "t", "data": {"tab": {"savedURL": "https://cycle.example/"}}}
    ]}]}})
    .to_string();
    let found = quietly("arc cycle", move || arc::parse(&doc, None).unwrap());
    web_found(&found);
}

#[test]
fn ardia_survives_hostile_sessions() {
    let valid = fixture("fixture-ardia/.config/ardia/Default/Ardia/linux-session.json");
    let live = fixture("fixture-ardia/.config/ardia/Default/Ardia/live.canonical.json");
    let mut texts = json_texts(&valid);
    texts.extend(
        mutations(&serde_json::from_str(&valid).unwrap())
            .iter()
            .map(Value::to_string),
    );
    let mut lives = json_texts(&live);
    lives.extend(
        mutations(&serde_json::from_str(&live).unwrap())
            .iter()
            .map(Value::to_string),
    );
    quietly("ardia", move || {
        let profile_of = |dir: &str| FromProfile::of(dir);
        for text in &texts {
            if let Ok(found) = ardia::parse(text, 0, &profile_of) {
                web_found(&found);
            }
        }
        for text in &lives {
            let folders = ardia::live_folders(text);
            if let Ok(found) = ardia::parse(&valid, folders, &profile_of) {
                web_found(&found);
            }
        }
    });
}

fn zen_profile() -> Profile {
    Profile {
        dir: "made-up.Default".into(),
        name: "Default".into(),
        path: PathBuf::from("/nonexistent/zen"),
        default: true,
    }
}

#[test]
fn zen_survives_hostile_sessions_and_containers() {
    let valid = fixture("fixture-zen/sessions.json");
    let containers = fs::read_to_string(
        here().join(
            "fixture-zen/Library/Application Support/zen/Profiles/made-up.Default (release)/containers.json",
        ),
    )
    .unwrap();
    let mut docs: Vec<Value> = mutations(&serde_json::from_str(&valid).unwrap());
    docs.extend(
        ["null", "[]", "{}", "12", "\"x\""].map(|text| serde_json::from_str(text).unwrap()),
    );
    let mut names = json_texts(&containers);
    names.extend(
        mutations(&serde_json::from_str(&containers).unwrap())
            .iter()
            .map(Value::to_string),
    );
    quietly("zen", move || {
        for name in &names {
            let _ = zen::container_names(name);
        }
        let named = zen::container_names(&containers);
        for doc in &docs {
            let mut found = Found::default();
            zen::parse(doc, &named, &zen_profile(), &mut found);
            web_found(&found);
        }
    });
}

#[test]
fn zen_folders_that_contain_themselves_or_nest_deeply_end() {
    let mut folders = vec![
        json!({"id": "loop", "parentId": "loop", "name": "loop"}),
        json!({"id": "a", "parentId": "b", "name": "a"}),
        json!({"id": "b", "parentId": "a", "name": "b"}),
    ];
    for n in 0..2000 {
        folders
            .push(json!({"id": format!("d{n}"), "parentId": format!("d{}", n + 1), "name": "d"}));
    }
    let tabs: Vec<Value> = ["loop", "a", "b", "d0", "d1999"]
        .iter()
        .map(|folder| {
            json!({"entries": [{"url": "https://zen.example/", "title": "t"}], "index": 1,
            "groupId": folder, "zenWorkspace": "ws", "pinned": true})
        })
        .collect();
    let doc = json!({"spaces": [{"uuid": "ws", "name": "W"}], "tabs": tabs, "folders": folders});
    quietly("zen folders", move || {
        let mut found = Found::default();
        zen::parse(&doc, &Default::default(), &zen_profile(), &mut found);
        web_found(&found);
    });
}

#[test]
fn zen_frames_survive_corruption() {
    let valid = fs::read(
        here().join("fixture-zen/Library/Application Support/zen/Profiles/made-up.Default (release)/zen-sessions.jsonlz4"),
    )
    .unwrap();
    let mut frames = corrupt_files(&valid);
    for size in [0u32, 1, u32::MAX, i32::MAX as u32, zen::LARGEST as u32 + 1] {
        let mut frame = b"mozLz40\0".to_vec();
        frame.extend(size.to_le_bytes());
        for block in [
            &[][..],
            &[0xf0][..],
            &[0xff, 0xff, 0xff][..],
            &[0x0f, 0xff, 0xff][..],
            &[0x10, b'a', 0, 0][..],
            &[0x10, b'a', 0xff, 0xff][..],
            &[0xf0, 0xff, 0xff, 0xff, 0xff][..],
        ] {
            let mut each = frame.clone();
            each.extend(block);
            frames.push(each);
        }
        frames.push(frame);
    }
    frames.push(b"mozLz40\0".to_vec());
    frames.push(b"mozLz40".to_vec());
    let mut page_state = Vec::new();
    for text in [
        &b"\"formdata\""[..],
        b"\"formdata\":",
        b"\"formdata\":{",
        b"\"storage\" : [\"",
        b"\"cookies\":\"\\",
        b"\"cookies\":\"\\\"",
        b"\"formdata\":{\"a\":[{\"b\":\"}]",
        b"\\",
        b"\"",
        b"\"formdata\"   ",
    ] {
        page_state.push(text.to_vec());
    }
    page_state.extend(corrupt_files(&valid));
    quietly("zen frames", move || {
        for frame in &frames {
            let _ = zen::decode(frame);
        }
        for text in &page_state {
            let _ = zen::without_page_state(text);
        }
    });
}

#[test]
fn zen_frame_cannot_claim_more_than_it_holds() {
    let mut frame = b"mozLz40\0".to_vec();
    frame.extend((zen::LARGEST as u32).to_le_bytes());
    frame.extend([0x10, b'a', 1, 0]);
    let start = std::time::Instant::now();
    assert!(zen::decode(&frame).is_err());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn session_files_survive_corruption() {
    let mut files = corrupt_files(b"SNSS\x03\0\0\0\x05\0\x06\x01\0\0\0\0");
    let mut header = b"SNSS\x03\0\0\0".to_vec();
    for size in [0u16, 1, 2, 3, 0xffff] {
        for id in 0..40u8 {
            let mut each = header.clone();
            each.extend(size.to_le_bytes());
            each.push(id);
            each.extend(garbage(
                usize::from(size).saturating_sub(1).min(64),
                u64::from(id),
            ));
            files.push(each);
        }
    }
    header.extend(garbage(200_000, 5));
    files.push(header);
    quietly("session", move || {
        for file in &files {
            if let Some(tabs) = session::parse(file) {
                tabs.iter().for_each(|tab| web_page(&tab.url));
            }
        }
    });
}

#[test]
fn netscape_html_survives_hostile_text() {
    let valid = "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><H3>Bar</H3><DL>\
        <DT><A HREF=\"https://example.com/\" ADD_DATE=\"-1\">E</A></DL></DL>";
    let mut texts: Vec<String> = json_texts(valid);
    for string in hostile_strings() {
        texts.push(format!(
            "<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><DT><A HREF=\"{string}\">{string}</A><DT><H3>{string}</H3><DL><DT><A HREF='{string}'>x</A></DL></DL>"
        ));
    }
    for tail in [
        "<",
        "<A",
        "<A HREF=",
        "<A HREF=\"",
        "<!--",
        "<DL><DT><H3>",
        "</DL></DL></DL>",
        "<A HREF=\"x\" HREF=\"y\">",
    ] {
        texts.push(format!("<!DOCTYPE NETSCAPE-Bookmark-file-1>{tail}"));
    }
    texts.push(format!(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>{}",
        "<DT><A HREF=\"https://e.example/\">e</A>".repeat(50_000)
    ));
    quietly("html", move || {
        for text in &texts {
            if let Ok(nodes) = html::bookmarks(text) {
                web_only(&nodes);
            }
        }
    });
}

#[test]
fn safari_plists_survive_corruption_and_hostile_values() {
    let valid = fs::read(here().join("fixture/Library/Safari/Bookmarks.plist")).unwrap_or_default();
    let mut files = corrupt_files(&valid);
    for string in hostile_strings() {
        let escaped = string
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('\0', "");
        files.push(format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Children</key><array>\
             <dict><key>Title</key><string>BookmarksBar</string><key>WebBookmarkType</key><string>WebBookmarkTypeList</string>\
             <key>Children</key><array><dict><key>WebBookmarkType</key><string>WebBookmarkTypeLeaf</string>\
             <key>URLString</key><string>{escaped}</string><key>URIDictionary</key><dict><key>title</key><string>{escaped}</string></dict></dict>\
             </array></dict></array></dict></plist>"
        ).into_bytes());
    }
    quietly("safari", move || {
        for file in &files {
            for (marks, list) in [(true, true), (true, false), (false, true), (false, false)] {
                if let Ok(nodes) = safari::bookmarks(file, marks, list) {
                    web_only(&nodes);
                }
            }
        }
    });
}

fn sqlite(path: &Path, setup: &str) {
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(setup).unwrap();
}

const CHROMIUM_HISTORY: &str = "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, \
    visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);";
const FIREFOX_PLACES: &str =
    "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, \
    visit_count INTEGER, typed INTEGER, last_visit_date INTEGER, hidden INTEGER, guid TEXT);
    CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, type INTEGER, parent INTEGER, title TEXT, \
    fk INTEGER, position INTEGER, guid TEXT);";
const SAFARI_HISTORY: &str = "CREATE TABLE history_items(id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
    CREATE TABLE history_visits(id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);";

fn times() -> Vec<String> {
    [
        "NULL",
        "0",
        "-1",
        "9223372036854775807",
        "-9223372036854775808",
        "1e999",
        "-1e999",
        "CAST('nan' AS REAL)",
        "'text'",
        "x'00ff'",
        "1.5",
        "4611686018427387904",
    ]
    .iter()
    .map(|time| time.to_string())
    .collect()
}

fn texts() -> Vec<String> {
    let mut texts: Vec<String> = hostile_strings()
        .iter()
        .map(|text| format!("'{}'", text.replace('\'', "''").replace('\0', "")))
        .collect();
    texts.extend(
        [
            "NULL",
            "CAST(x'ff00fe' AS TEXT)",
            "x'c328'",
            "123",
            "''",
            "char(0)",
        ]
        .map(String::from),
    );
    texts
}

#[test]
fn sqlite_readers_survive_hostile_rows() {
    let dir = Scratch::new("rows");
    let now = SystemTime::now();
    let chromium_db = dir.0.join("History");
    let firefox_db = dir.0.join("places.sqlite");
    let safari_db = dir.0.join("History.db");
    sqlite(&chromium_db, CHROMIUM_HISTORY);
    sqlite(&firefox_db, FIREFOX_PLACES);
    sqlite(&safari_db, SAFARI_HISTORY);
    let mut all_chromium = Vec::new();
    for (n, time) in times().iter().enumerate() {
        for (m, text) in texts().iter().enumerate() {
            let visits = [
                "NULL",
                "-5",
                "9223372036854775807",
                "-9223372036854775808",
                "3",
            ][(n + m) % 5];
            let id = n * 100 + m;
            let insert = |db: &str, sql: String| {
                let db = rusqlite::Connection::open(dir.0.join(db)).unwrap();
                db.execute_batch(&sql).unwrap();
            };
            insert(
                "History",
                format!(
                    "INSERT INTO urls VALUES({id}, {text}, {text}, {visits}, {visits}, {time}, 0);"
                ),
            );
            insert("places.sqlite", format!(
                "INSERT INTO moz_places VALUES({id}, {text}, {text}, {visits}, {visits}, {time}, 0, {text});
                 INSERT INTO moz_bookmarks VALUES({id}, 1, {parent}, {text}, {id}, {n}, {text});",
                parent = (id + 1) % 7));
            insert(
                "History.db",
                format!(
                    "INSERT INTO history_items VALUES({id}, {text}, {visits});
                 INSERT INTO history_visits VALUES({id}, {id}, {time}, {text});"
                ),
            );
            all_chromium.push(id);
        }
    }
    assert!(!all_chromium.is_empty());
    let before = snapshot(&dir.0);
    let roots = [(chromium_db, 0), (firefox_db, 1), (safari_db, 2)];
    quietly("sqlite rows", move || {
        for (path, which) in roots {
            for since in [
                now,
                SystemTime::UNIX_EPOCH,
                now.checked_add(Duration::from_secs(1 << 40))
                    .unwrap_or(now + Duration::from_secs(1 << 30)),
            ] {
                let pages = match which {
                    0 => chromium::history(&path, since),
                    1 => {
                        let db = rusqlite::Connection::open(&path).unwrap();
                        let _ = firefox::bookmarks(&db).map(|nodes| web_only(&nodes));
                        firefox::history(&db, since).map_err(Into::into)
                    }
                    _ => safari::history(&path, since),
                };
                if let Ok(pages) = pages {
                    web_pages(&pages);
                }
            }
        }
    });
    assert_eq!(snapshot(&dir.0), before, "reading changed the source");
}

#[test]
fn chromium_history_with_the_largest_and_smallest_times_does_not_overflow() {
    let dir = Scratch::new("times");
    let db = dir.0.join("History");
    sqlite(&db, CHROMIUM_HISTORY);
    sqlite(
        &db,
        &format!(
            "INSERT INTO urls VALUES(1, 'https://a.example/', 'a', 1, 0, {}, 0),
         (2, 'https://b.example/', 'b', 1, 0, {}, 0),
         (3, 'https://c.example/', 'c', 1, 0, {}, 0);",
            i64::MAX,
            i64::MIN + 1,
            FROM_1601 + 1
        ),
    );
    let pages = quietly("chromium times", move || {
        chromium::history(&db, SystemTime::UNIX_EPOCH)
    })
    .unwrap();
    assert!(pages.iter().any(|page| page.url == "https://a.example/"));
    assert!(pages.iter().any(|page| page.url == "https://c.example/"));
}

#[test]
fn sqlite_readers_survive_corrupt_files() {
    let dir = Scratch::new("corrupt");
    let valid = dir.0.join("valid.db");
    sqlite(
        &valid,
        &format!(
            "{CHROMIUM_HISTORY}{FIREFOX_PLACES}{SAFARI_HISTORY}
        INSERT INTO urls VALUES(1, 'https://a.example/', 'a', 1, 0, 1, 0);"
        ),
    );
    let bytes = fs::read(&valid).unwrap();
    let mut files = corrupt_files(&bytes);
    files.push(b"SQLite format 3\0".to_vec());
    let mut header_only = bytes[..100].to_vec();
    header_only.extend(vec![0; 4096]);
    files.push(header_only);
    let mut cases = Vec::new();
    for (n, file) in files.iter().enumerate() {
        for name in ["History", "places.sqlite", "History.db", "Web Data"] {
            cases.push((dir.put(&format!("case{n}/{name}"), file), name));
        }
    }
    let before = snapshot(&dir.0);
    quietly("sqlite files", move || {
        let now = SystemTime::now();
        for (path, name) in cases {
            match name {
                "History" => drop(chromium::history(&path, now)),
                "Web Data" => drop(chromium::addresses(&path)),
                "History.db" => drop(safari::history(&path, now)),
                _ => {
                    let profile = path.parent().unwrap();
                    drop(firefox::read(
                        profile,
                        &[Kind::Bookmarks, Kind::History],
                        now,
                    ));
                }
            }
        }
    });
    assert_eq!(snapshot(&dir.0), before, "reading changed the source");
}

#[test]
fn chromium_addresses_survive_hostile_rows() {
    let dir = Scratch::new("addresses");
    let db = dir.0.join("Web Data");
    let tables = [
        "address_type_tokens",
        "local_addresses_type_tokens",
        "contact_info_type_tokens",
    ];
    for table in tables {
        sqlite(
            &db,
            &format!(
                "CREATE TABLE {table}(guid TEXT, type INTEGER, value TEXT, verification_status INTEGER);"
            ),
        );
        for (n, text) in texts().iter().enumerate() {
            let status = ["NULL", "-1", "9223372036854775807", "'x'"][n % 4];
            sqlite(
                &db,
                &format!("INSERT INTO {table} VALUES({text}, {n}, {text}, {status});"),
            );
        }
    }
    let before = snapshot(&dir.0);
    let path = db.clone();
    quietly("addresses", move || drop(chromium::addresses(&path)));
    assert_eq!(snapshot(&dir.0), before);
}

fn source(name: &str, dir: &Path, profiles: &[(&str, &Path)]) -> Source {
    Source {
        browser: BROWSERS.iter().find(|each| each.name == name).unwrap(),
        dir: dir.to_path_buf(),
        install: None,
        profiles: profiles
            .iter()
            .enumerate()
            .map(|(n, (dir, path))| Profile {
                dir: (*dir).into(),
                name: (*dir).into(),
                path: path.to_path_buf(),
                default: n == 0,
            })
            .collect(),
        used: None,
    }
}

fn all_kinds() -> Vec<Kind> {
    vec![
        Kind::Spaces,
        Kind::OpenTabs,
        Kind::Favorites,
        Kind::Bookmarks,
        Kind::ReadingList,
        Kind::History,
        Kind::Addresses,
        Kind::Extensions,
    ]
}

fn read_profiles_of(file: &[u8], tag: &str) {
    let scratch = Scratch::new(tag);
    let root = &scratch.0;
    let chrome = root.join("chrome");
    for name in [
        "Bookmarks",
        "History",
        "Web Data",
        "Preferences",
        "Sessions/Session_13300000000000000",
        "Extensions/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/1.0_0/manifest.json",
        if cfg!(windows) {
            "Extensions/not-an-id!/1/manifest.json"
        } else {
            "Extensions/not-an-id\u{7}/1/manifest.json"
        },
    ] {
        scratch.put(&format!("chrome/{name}"), file);
    }
    let firefox = root.join("firefox");
    scratch.put("firefox/places.sqlite", file);
    scratch.put("firefox/places.sqlite-wal", file);
    let safari = root.join("safari");
    scratch.put("safari/Bookmarks.plist", file);
    scratch.put("safari/History.db", file);
    let arc_support = root.join("Arc");
    scratch.put("Arc/StorableSidebar.json", file);
    scratch.put("Arc/StorableLinkRouting.json", file);
    scratch.put("Arc/User Data/Default/Bookmarks", file);
    let zen = root.join("zen");
    scratch.put("zen/zen-sessions.jsonlz4", file);
    scratch.put("zen/containers.json", file);
    let ardia = root.join("ardia");
    scratch.put("ardia/Default/Ardia/linux-session.json", file);
    scratch.put("ardia/Default/Ardia/live.canonical.json", file);
    scratch.put("ardia/Default/Bookmarks", file);
    let dia = root.join("Dia");
    scratch.put("Dia/Default/Bookmarks", file);
    scratch.put("Dia/Default/tabs.db", file);

    let sources = vec![
        source("Chrome", &chrome, &[("Default", &chrome)]),
        source("Firefox", &firefox, &[("p", &firefox)]),
        source("Safari", &safari, &[("Safari", &safari)]),
        source(
            "Arc",
            &arc_support.join("User Data"),
            &[("Default", &arc_support.join("User Data/Default"))],
        ),
        source("Zen", &zen, &[("zen", &zen)]),
        source("Ardia", &ardia, &[("Default", &ardia.join("Default"))]),
        source("Dia", &dia, &[("Default", &dia.join("Default"))]),
    ];
    let before = snapshot(root);
    quietly(tag, move || {
        let now = SystemTime::now();
        for source in &sources {
            let kinds: Vec<Kind> = all_kinds();
            if let Ok(found) = read::read(source, &kinds, now) {
                web_found(&found);
                let _ = read::folders(&found, source);
            }
            let _ = read::has_any(source);
            let _ = super::sidebar::note(source);
        }
    });
    assert_eq!(
        snapshot(root),
        before,
        "reading changed a source profile ({tag})"
    );
}

#[test]
fn readers_leave_corrupt_profiles_untouched() {
    let mut files = vec![
        Vec::new(),
        vec![0],
        vec![0; 4096],
        b"{}".to_vec(),
        b"null".to_vec(),
        b"SQLite format 3\0".to_vec(),
        b"SNSS".to_vec(),
        b"mozLz40\0\xff\xff\xff\xff".to_vec(),
        b"bplist00".to_vec(),
        garbage(1000, 11),
        garbage(300_000, 12),
        "[".repeat(100_000).into_bytes(),
        vec![0xff, 0xfe, 0xfd],
    ];
    files.push(
        json!({"roots": {"bookmark_bar": {"children": [
            {"type": "url", "url": "javascript:alert(1)", "name": "x\0y"}]}}})
        .to_string()
        .into_bytes(),
    );
    for (n, file) in files.iter().enumerate() {
        read_profiles_of(file, &format!("corrupt{n}"));
    }
}

#[test]
fn readers_leave_valid_profiles_untouched() {
    for home in [
        "fixture",
        "fixture-cra",
        "fixture-ardia",
        "fixture-dia",
        "fixture-zen",
    ] {
        for os in [Os::Mac, Os::Linux] {
            let scratch = Scratch::new("valid");
            copy_dir(&here().join(home), &scratch.0);
            let sources = sources::find(&Roots::under(&scratch.0, os));
            let before = snapshot(&scratch.0);
            quietly("valid profiles", move || {
                let now = SystemTime::now();
                for source in &sources {
                    let kinds = read::kinds(source);
                    if let Ok(found) = read::read(source, kinds, now) {
                        web_found(&found);
                        let _ = read::folders(&found, source);
                    }
                }
            });
            assert_eq!(snapshot(&scratch.0), before, "{home} changed");
        }
    }
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn readers_pass_on_only_web_addresses() {
    for url in hostile_strings() {
        let tab = |url: &str| json!({"type": "url", "name": "t", "url": url});
        let doc = json!({"roots": {"bookmark_bar": {"children": [tab(&url)]}}}).to_string();
        let kept = quietly("only web", move || chromium::bookmarks(&doc).unwrap());
        web_only(&kept);
    }
}
