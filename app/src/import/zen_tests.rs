use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use super::super::found::{
    FOUR_TAB_SPLIT, Found, FromProfile, Item, LIVE_FOLDER, NOT_WEB_PAGE, Node, Note,
    SEPARATE_CONTAINER, SPACE_ICON, SpaceFrom, Split, TAB_GROUP, Tab,
};
use super::super::read::{self, Kind, ReadError};
use super::super::sources::{self, Os, Roots, Source};
use super::super::tests::{home, places_file, write};
use super::{BEFORE_1_18, FOLDER_IN_ESSENTIALS, LARGEST, SESSIONS};
use crate::theme::Theme;

const PROFILE: &str = "Profiles/made-up.Default (release)";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import/fixture-zen")
}

fn zen_dir(home: &Path) -> PathBuf {
    home.join("Library/Application Support/zen")
}

fn zen(home: &Path) -> Source {
    let sources = sources::find(&Roots::under(home, Os::Mac));
    let zen = sources
        .into_iter()
        .find(|source| source.browser.name == "Zen");
    zen.expect("Zen wasn't found")
}

fn sidebar() -> Found {
    super::read(&zen(&fixture())).unwrap().unwrap()
}

fn tab(url: &str, name: &str) -> Tab {
    Tab {
        url: url.into(),
        name: name.into(),
    }
}

fn row(url: &str, name: &str) -> Node {
    Node::Tab(tab(url, name))
}

fn container(id: u32) -> FromProfile {
    FromProfile::Custom(format!("{PROFILE}#{id}"))
}

fn frame(size: u32, block: &[u8]) -> Vec<u8> {
    let mut frame = b"mozLz40\0".to_vec();
    frame.extend(size.to_le_bytes());
    frame.extend(block);
    frame
}

fn count(found: &Found, item: Item) -> usize {
    (found.left_out.iter())
        .find(|each| each.item == item)
        .map_or(0, |each| each.count)
}

#[test]
fn the_fixture_frame_reads_as_its_json() {
    let profile = zen_dir(&fixture()).join(PROFILE);
    let json = super::decode(&fs::read(profile.join(SESSIONS)).unwrap()).unwrap();
    let source = fs::read_to_string(fixture().join("sessions.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&json).unwrap(),
        serde_json::from_str::<Value>(&source).unwrap(),
        "zen-sessions.jsonlz4 is out of date: run python3 -I src/import/fixture-zen/make.py"
    );
}

#[test]
fn zen_with_its_sessions_file_offers_its_sidebar() {
    let zen = zen(&fixture());
    let profile = zen_dir(&fixture()).join(PROFILE);
    assert_eq!(
        super::files(&zen),
        [profile.join(SESSIONS), profile.join("containers.json")]
    );
    assert!(read::has_any(&zen));
    assert_eq!(
        read::kinds(&zen),
        [
            Kind::Spaces,
            Kind::OpenTabs,
            Kind::Favorites,
            Kind::Bookmarks,
            Kind::History
        ]
    );
}

#[test]
fn workspaces_come_as_spaces_in_zens_order_with_their_icons_themes_and_containers() {
    let found = sidebar();
    let names: Vec<(&str, &str, &FromProfile, SpaceFrom)> = (found.spaces.iter())
        .map(|space| (&*space.name, &*space.icon, &space.profile, space.from))
        .collect();
    assert_eq!(
        names,
        [
            ("Home", "🏡", &FromProfile::Default, SpaceFrom::Sidebar),
            ("Studio", "", &container(6), SpaceFrom::Sidebar),
            ("Work", "💼", &container(2), SpaceFrom::Sidebar),
        ]
    );
    let home = found.spaces[0].theme.unwrap();
    let blue = Theme::of_color(60 << 16 | 80 << 8 | 200).with_count(2);
    assert_eq!((home.x, home.y, home.count), (blue.x, blue.y, 2));
    assert_eq!((home.intensity, home.grain), (0.6, 0.25));
    assert_eq!(found.spaces[1].theme, None);
    let work = found.spaces[2].theme.unwrap();
    assert_eq!((work.count, work.intensity, work.grain), (1, 0.8, 0.));
}

#[test]
fn a_container_becomes_a_profile_by_its_name_or_its_default_name() {
    let found = sidebar();
    assert_eq!(
        found.profiles,
        [
            (format!("{PROFILE}#3"), "Banking".to_string()),
            (format!("{PROFILE}#2"), "Work".to_string()),
            (format!("{PROFILE}#6"), "Studio Clients".to_string()),
        ]
    );
    let names = super::container_names(
        r#"{"identities":[{"l10nId":"user-context-personal","userContextId":1},
        {"l10nId":"user-context-shopping","public":true,"userContextId":4},
        {"name":"userContextIdInternal.thumbnail","public":false,"userContextId":5},
        {"name":"  ","l10nId":"user-context-work","userContextId":2},
        {"l10nId":"something-new","userContextId":7}]}"#,
    );
    let mut names: Vec<(u64, String)> = names.into_iter().collect();
    names.sort();
    assert_eq!(
        names,
        [
            (1, "Personal".into()),
            (2, "Work".into()),
            (4, "Shopping".into())
        ]
    );
    assert!(super::container_names("not json").is_empty());
}

#[test]
fn pinned_tabs_folders_and_splits_come_in_zens_order() {
    let found = sidebar();
    let reading = Node::Folder {
        name: "Reading".into(),
        children: vec![
            row("https://example.com/news", "News"),
            Node::Folder {
                name: "Later".into(),
                children: vec![row("https://example.com/long-read", "A long read")],
            },
            row("https://example.com/blog", "My blog"),
        ],
    };
    let pair = Node::Split(Split {
        tabs: vec![
            tab("https://maps.example.com/", "Maps"),
            tab("https://weather.example.com/", "Weather"),
        ],
        name: String::new(),
        icon: String::new(),
        stacked: false,
    });
    assert_eq!(
        found.spaces[0].pinned,
        [
            row("https://docs.example.com/", "Docs"),
            reading,
            pair,
            row("https://example.com/one", "One"),
            row("https://example.com/two", "Two"),
            row("https://example.com/three", "Three"),
            row("https://example.com/four", "Four"),
            row("https://shop.example.com/", "Shop"),
        ]
    );
    assert_eq!(
        found.spaces[1].pinned,
        [row("https://studio.example.com/", "Studio board")]
    );
    let stacked = Node::Split(Split {
        tabs: vec![
            tab("https://ci.example.com/", "CI"),
            tab("https://review.example.com/", "Review"),
            tab("https://chat.example.com/", "Chat"),
        ],
        name: String::new(),
        icon: String::new(),
        stacked: true,
    });
    let projects = Node::Folder {
        name: "Projects".into(),
        children: vec![row("https://plan.example.com/", "Plan")],
    };
    assert_eq!(
        found.spaces[2].pinned,
        [
            projects,
            row("https://tracker.example.com/", "Tracker"),
            stacked
        ]
    );
}

#[test]
fn essentials_come_as_favorites_of_their_containers_profile_each_url_once() {
    let found = sidebar();
    assert_eq!(
        found.favorites,
        [
            (
                FromProfile::Default,
                vec![
                    tab("https://mail.example.com/", "Mail"),
                    tab("https://calendar.example.com/", "Calendar"),
                    tab("https://news.example.com/", "News site"),
                ]
            ),
            (container(3), vec![tab("https://bank.example.com/", "Bank")]),
            (container(2), vec![tab("https://wiki.example.com/", "Wiki")]),
        ]
    );
}

#[test]
fn unpinned_tabs_come_as_today_tabs_without_new_tab_pages() {
    let found = sidebar();
    let today: Vec<&[Tab]> = found.spaces.iter().map(|space| &space.today[..]).collect();
    assert_eq!(
        today,
        [
            &[
                tab("https://search.example.com/?q=zen", "Search"),
                tab("https://example.org/grouped", "Grouped"),
            ][..],
            &[][..],
            &[tab("https://standup.example.com/", "Standup")][..],
        ]
    );
}

#[test]
fn what_has_no_place_is_counted() {
    let found = sidebar();
    let counts: Vec<(Item, usize)> = [
        LIVE_FOLDER,
        FOUR_TAB_SPLIT,
        SEPARATE_CONTAINER,
        SPACE_ICON,
        TAB_GROUP,
        FOLDER_IN_ESSENTIALS,
        NOT_WEB_PAGE,
    ]
    .into_iter()
    .map(|item| (item, count(&found, item)))
    .collect();
    assert_eq!(
        counts,
        [
            (LIVE_FOLDER, 1),
            (FOUR_TAB_SPLIT, 1),
            (SEPARATE_CONTAINER, 2),
            (SPACE_ICON, 1),
            (TAB_GROUP, 1),
            (FOLDER_IN_ESSENTIALS, 1),
            (NOT_WEB_PAGE, 1),
        ]
    );
    assert_eq!(found.left_out.len(), 7, "{:?}", found.left_out);
    assert_eq!(found.note, None);
}

#[test]
fn page_state_is_never_kept_from_the_session() {
    let profile = zen_dir(&fixture()).join(PROFILE);
    let json = super::decode(&fs::read(profile.join(SESSIONS)).unwrap()).unwrap();
    let kept = String::from_utf8(super::without_page_state(&json)).unwrap();
    assert!(!kept.contains("made-up-not-a-secret"), "{kept}");
    assert!(!kept.contains("made-up-token"), "{kept}");
    let root: Value = serde_json::from_str(&kept).unwrap();
    let docs = &root["tabs"][6];
    assert_eq!(docs["zenSyncId"], "docs");
    assert_eq!(
        (&docs["formdata"], &docs["storage"]),
        (&Value::Null, &Value::Null)
    );
    let cases = [
        (
            r#"{"a":1,"storage" : {"x":"}\"]"},"b":[2]}"#,
            r#"{"a":1,"storage":null,"b":[2]}"#,
        ),
        (r#"{"formdata":"s,}","b":2}"#, r#"{"formdata":null,"b":2}"#),
        (r#"{"cookies":[{"v":1}]}"#, r#"{"cookies":null}"#),
        (r#"{"cookies":12 }"#, r#"{"cookies":null}"#),
        (
            r#"["storage",{"storage":true}]"#,
            r#"["storage",{"storage":null}]"#,
        ),
    ];
    for (json, kept) in cases {
        let out = super::without_page_state(json.as_bytes());
        assert_eq!(String::from_utf8(out).unwrap(), kept);
    }
}

#[test]
fn mozlz4_blocks_with_matches_decode() {
    let block = [
        0x1f, b'a', 0x01, 0x00, 0x05, 0x50, b'b', b'c', b'd', b'e', b'f',
    ];
    let out = super::decode(&frame(30, &block)).unwrap();
    assert_eq!(out, [&[b'a'; 25][..], b"bcdef"].concat());
    let block = [0x32, b'a', b'b', b'c', 0x03, 0x00, 0x30, b'x', b'y', b'z'];
    assert_eq!(super::decode(&frame(12, &block)).unwrap(), b"abcabcabcxyz");
}

#[test]
fn a_bad_frame_is_a_read_error() {
    let good = [0x32, b'a', b'b', b'c', 0x03, 0x00, 0x30, b'x', b'y', b'z'];
    let failed = |frame: &[u8]| matches!(super::decode(frame), Err(ReadError::Failed(_)));
    assert!(super::decode(&frame(12, &good)).is_ok());
    assert!(failed(b""), "empty");
    assert!(failed(b"mozLz40\0\x0c\0"), "a length cut short");
    assert!(failed(&frame(12, &[])), "no block");
    assert!(failed(&b"mozLz41\0"[..]), "another magic");
    let mut other = frame(12, &good);
    other[0] = b'M';
    assert!(failed(&other), "another magic");
    for cut in 1..good.len() {
        assert!(failed(&frame(12, &good[..cut])), "cut to {cut}");
    }
    assert!(failed(&frame(11, &good)), "longer than it says");
    assert!(failed(&frame(13, &good)), "shorter than it says");
    let far = [0x32, b'a', b'b', b'c', 0x04, 0x00, 0x30, b'x', b'y', b'z'];
    assert!(failed(&frame(12, &far)), "an offset before the start");
    let zero = [0x32, b'a', b'b', b'c', 0x00, 0x00, 0x30, b'x', b'y', b'z'];
    assert!(failed(&frame(12, &zero)), "an offset of zero");
    let runaway = [0xf0, 0xff, 0xff, 0xff];
    assert!(
        failed(&frame(12, &runaway)),
        "a length that runs off the end"
    );
    let oversized = frame(LARGEST as u32 + 1, &good);
    assert!(failed(&oversized), "over the cap");
    let mut huge = frame(LARGEST as u32, &[0x1f, b'a', 0x01, 0x00]);
    huge.extend([0xff; 64]);
    assert!(failed(&huge), "a frame under the cap that never fills it");
}

fn bookmarked(home: &Path, profile: &str) {
    let db = places_file(&zen_dir(home).join(profile).join("places.sqlite"));
    db.execute_batch(
        "INSERT INTO moz_places(id, url, title) VALUES (1, 'https://kept.example.com/', 'Kept');
         INSERT INTO moz_bookmarks(type, fk, parent, position, title) VALUES (1, 1, 3, 0, 'Kept');",
    )
    .unwrap();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
}

fn copied(name: &str, profiles: &str) -> PathBuf {
    let home = home(name);
    let profile = zen_dir(&fixture()).join(PROFILE);
    for file in [SESSIONS, "containers.json"] {
        let to = zen_dir(&home).join(PROFILE).join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(profile.join(file), to).unwrap();
    }
    write(zen_dir(&home).join("profiles.ini"), profiles);
    home
}

const TWO_PROFILES: &str = "[Profile0]\nName=Default (release)\nIsRelative=1\n\
    Path=Profiles/made-up.Default (release)\nDefault=1\n\n\
    [Profile1]\nName=Old\nIsRelative=1\nPath=Profiles/old.default\n";

#[test]
fn a_profile_from_before_zen_1_18_says_so_and_its_bookmarks_still_come() {
    let home = copied("zen-before-1-18", TWO_PROFILES);
    bookmarked(&home, "Profiles/old.default");
    let zen = zen(&home);
    let found = super::read(&zen).unwrap().unwrap();
    assert_eq!(
        found.note,
        Some(Note {
            said: BEFORE_1_18,
            action: None
        })
    );
    assert_eq!(found.spaces.len(), 3);
    let picked = [Kind::Spaces, Kind::Bookmarks];
    let found = read::read(&zen, &picked, SystemTime::now()).unwrap();
    let bookmarks: Vec<(&str, &[Node])> = (found.spaces.iter())
        .filter(|space| space.from == SpaceFrom::Bookmarks)
        .map(|space| (&*space.name, &space.pinned[..]))
        .collect();
    assert_eq!(
        bookmarks,
        [("Zen – Old", &[row("https://kept.example.com/", "Kept")][..])]
    );
    assert_eq!(found.note.map(|note| note.said), Some(BEFORE_1_18));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_zen_with_no_sessions_file_offers_only_its_bookmarks_and_history() {
    let home = home("zen-no-sessions");
    write(
        zen_dir(&home).join("profiles.ini"),
        "[Profile0]\nName=Old\nIsRelative=1\nPath=Profiles/old.default\n",
    );
    bookmarked(&home, "Profiles/old.default");
    let zen = zen(&home);
    assert!(super::files(&zen).is_empty());
    assert_eq!(read::kinds(&zen), [Kind::Bookmarks, Kind::History]);
    let found = read::read(&zen, &[Kind::Bookmarks], SystemTime::now()).unwrap();
    assert_eq!(found.spaces.len(), 1);
    assert_eq!(found.spaces[0].from, SpaceFrom::Bookmarks);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_damaged_sessions_file_reads_as_no_workspaces_and_bookmarks_still_come() {
    let home = copied("zen-damaged", TWO_PROFILES);
    let sessions = zen_dir(&home).join(PROFILE).join(SESSIONS);
    let whole = fs::read(&sessions).unwrap();
    fs::write(&sessions, &whole[..whole.len() / 2]).unwrap();
    bookmarked(&home, PROFILE);
    let zen = zen(&home);
    let found = super::read(&zen).unwrap().unwrap();
    assert!(found.spaces.is_empty() && found.favorites.is_empty());
    let found = read::read(&zen, &[Kind::Spaces, Kind::Bookmarks], SystemTime::now()).unwrap();
    let froms: Vec<SpaceFrom> = found.spaces.iter().map(|space| space.from).collect();
    assert_eq!(froms, [SpaceFrom::Bookmarks]);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn the_store_is_left_as_it_was() {
    let home = copied(
        "zen-untouched",
        "[Profile0]\nName=Default (release)\nIsRelative=1\nPath=Profiles/made-up.Default (release)\n",
    );
    let profile = zen_dir(&home).join(PROFILE);
    let before: Vec<(PathBuf, Vec<u8>)> = (fs::read_dir(&profile).unwrap().flatten())
        .map(|entry| (entry.path(), fs::read(entry.path()).unwrap()))
        .collect();
    let zen = zen(&home);
    super::read(&zen).unwrap().unwrap();
    let after: Vec<(PathBuf, Vec<u8>)> = (fs::read_dir(&profile).unwrap().flatten())
        .map(|entry| (entry.path(), fs::read(entry.path()).unwrap()))
        .collect();
    assert_eq!(before, after);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_oversized_sessions_file_is_not_read() {
    let home = copied(
        "zen-oversized",
        "[Profile0]\nName=Default (release)\nIsRelative=1\nPath=Profiles/made-up.Default (release)\n",
    );
    let sessions = zen_dir(&home).join(PROFILE).join(SESSIONS);
    let file = fs::File::options().write(true).open(&sessions).unwrap();
    file.set_len(LARGEST as u64 + 1).unwrap();
    let found = super::read(&zen(&home)).unwrap().unwrap();
    assert!(found.spaces.is_empty());
    assert!(super::open(&sessions).is_err());
    fs::remove_dir_all(home).unwrap();
}
