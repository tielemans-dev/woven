use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::super::found::{
    Found, FromProfile, Item, LIVE_FOLDER, NOT_WEB_PAGE, Node, SPACE_ICON, SpaceFrom, Split, Tab,
};
use super::super::plan::{self, Existing};
use super::super::read::{self, Kind};
use super::super::sources::{Os, Roots, Source};
use super::{STACKED_SPLIT, TOP_APPS_FOLDER};
use crate::theme::{Appearance, Texture, Theme};

fn home() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import/fixture-ardia")
}

fn mac_dir() -> PathBuf {
    home().join("Library/Application Support/com.ardia.browser")
}

fn session() -> String {
    fs::read_to_string(mac_dir().join("session.json")).unwrap()
}

fn parse(json: &str) -> Found {
    super::parse(json, 0, &FromProfile::of).unwrap()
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

fn split(urls: &[&str], stacked: bool) -> Node {
    Node::Split(Split {
        tabs: urls.iter().map(|url| tab(url, "")).collect(),
        name: String::new(),
        icon: String::new(),
        stacked,
    })
}

fn left_out(found: &Found, item: Item) -> usize {
    (found.left_out.iter())
        .find(|each| each.item == item)
        .map_or(0, |each| each.count)
}

fn ardia(roots: &Roots) -> Source {
    let mut found = super::super::importable(roots);
    assert_eq!(found.len(), 1, "{found:?}");
    let ardia = found.remove(0);
    assert_eq!(ardia.browser.name, "Ardia");
    ardia
}

fn work() -> FromProfile {
    FromProfile::Custom("Profile p-work".into())
}

#[test]
fn profiles_come_as_spaces_in_order_with_names_icons_and_themes() {
    let found = parse(&session());
    let spaces: Vec<(&str, &str, SpaceFrom)> = (found.spaces.iter())
        .map(|space| (space.name.as_str(), space.icon.as_str(), space.from))
        .collect();
    let book = crate::space_icon::glyph(
        (crate::space_icon::GLYPHS.iter())
            .position(|(name, _)| *name == "book")
            .unwrap(),
    );
    assert_eq!(
        spaces,
        [
            ("Home", "🏠", SpaceFrom::Sidebar),
            ("Work", "", SpaceFrom::Sidebar),
            ("Side", book.as_str(), SpaceFrom::Sidebar),
            ("Reading", "", SpaceFrom::Sidebar),
        ]
    );
    assert_eq!(left_out(&found, SPACE_ICON), 1, "Work's briefcase");

    let home = found.spaces[0].theme.expect("Home's theme");
    assert_eq!(home.count, 2);
    assert_eq!(home.appearance, Appearance::Automatic);
    assert_eq!(home.texture, Texture::Dust);
    assert!((home.intensity - 0.7).abs() < 1e-6);
    assert!((home.grain - 0.3).abs() < 1e-6);
    assert!(home.dark.is_some(), "Home's dark look");
    assert!(home.places.is_some());

    let work = found.spaces[1].theme.expect("Work's colour");
    assert_eq!(work, Theme::of_color(super::swatch("orange").unwrap()));

    let side = found.spaces[2].theme.expect("Side's theme");
    assert_eq!((side.count, side.appearance), (3, Appearance::Dark));
    assert_eq!(side.texture, Texture::Weave);
    assert!(side.third.is_some());

    assert_eq!(found.spaces[3].theme, None, "neutral gives no theme");
}

#[test]
fn pinned_rows_and_nested_groups_keep_their_order_url_and_name() {
    let found = parse(&session());
    let home = &found.spaces[0];
    assert_eq!(
        home.pinned,
        [
            row("https://news.example.org/", "Morning news"),
            Node::Folder {
                name: "Reading".into(),
                children: vec![
                    row("https://read.example.org/1", ""),
                    Node::Folder {
                        name: "Later".into(),
                        children: vec![row("https://read.example.org/2", "Later read")],
                    },
                    row("https://read.example.org/3", ""),
                ],
            },
            split(
                &["https://left.example.org/", "https://right.example.org/"],
                false
            ),
            split(
                &[
                    "https://top.example.org/",
                    "https://middle.example.org/",
                    "https://bottom.example.org/",
                ],
                true,
            ),
        ]
    );
    assert_eq!(left_out(&found, NOT_WEB_PAGE), 1, "chrome://settings");
}

#[test]
fn a_split_with_a_stacked_slot_comes_side_by_side_and_is_counted() {
    let found = parse(&session());
    let work = &found.spaces[1];
    assert_eq!(
        work.pinned,
        [
            row("https://tracker.example.org/", "Tracker"),
            split(
                &[
                    "https://docs.example.org/",
                    "https://sheet.example.org/",
                    "https://chat.example.org/",
                ],
                false,
            ),
        ]
    );
    assert_eq!(left_out(&found, STACKED_SPLIT), 1);
}

#[test]
fn tiles_come_as_favorites_and_top_apps_folders_are_flattened_and_counted() {
    let found = parse(&session());
    assert_eq!(
        found.favorites,
        [
            (
                FromProfile::Default,
                vec![
                    tab("https://mail.example.org/", ""),
                    tab("https://tools.example.org/a", ""),
                    tab("https://tools.example.org/b", ""),
                ],
            ),
            (
                work(),
                vec![
                    tab("https://calendar.example.org/", ""),
                    tab("https://notes.example.org/", ""),
                ],
            ),
            (
                FromProfile::Custom("Profile p-parked".into()),
                vec![tab("https://library.example.org/", "")],
            ),
        ]
    );
    assert_eq!(left_out(&found, TOP_APPS_FOLDER), 1);
}

#[test]
fn profiles_sharing_data_become_two_spaces_in_one_profile() {
    let found = parse(&session());
    let profiles: Vec<&FromProfile> = found.spaces.iter().map(|space| &space.profile).collect();
    assert_eq!(
        profiles,
        [
            &FromProfile::Default,
            &work(),
            &work(),
            &FromProfile::Custom("Profile p-parked".into()),
        ]
    );
    assert_eq!(
        found.spaces[2].pinned,
        [row("https://side.example.org/", "")]
    );
}

#[test]
fn parked_pins_come_and_mirrored_copies_come_once() {
    let found = parse(&session());
    assert_eq!(
        found.spaces[3].pinned,
        [
            Node::Folder {
                name: "Papers".into(),
                children: vec![row("https://paper.example.org/1", "")],
            },
            row("https://journal.example.org/", "Journal"),
            split(
                &["https://above.example.org/", "https://below.example.org/"],
                true,
            ),
        ]
    );
    let all = format!("{:?}", found.spaces[1]);
    assert_eq!(all.matches("tracker.example.org").count(), 1, "{all}");
}

#[test]
fn private_windows_profiles_and_parked_pins_stay_out() {
    let found = parse(&session());
    let all = format!("{found:?}");
    assert!(!all.contains("secret.example.org"), "{all}");
    assert!(!all.contains("Private"), "{all}");
}

#[test]
fn a_newer_version_reads_as_far_as_its_rows_match() {
    let mut root: serde_json::Value = serde_json::from_str(&session()).unwrap();
    root["version"] = 14.into();
    root["somethingNew"] = serde_json::json!({ "rows": [1, 2, 3] });
    root["tabs"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({ "id": "t99", "windowId": "w1", "pin": { "as": "shelf" } }));
    root["windows"][1]["tabIds"]
        .as_array_mut()
        .unwrap()
        .insert(0, "t99".into());
    assert_eq!(parse(&root.to_string()), parse(&session()));
    assert!(super::parse("[]", 0, &FromProfile::of).is_err());
    assert!(super::parse("{", 0, &FromProfile::of).is_err());
}

#[test]
fn the_mac_source_reads_spaces_beside_bookmarks_and_counts_live_folders() {
    let ardia = ardia(&Roots::under(&home(), Os::Mac));
    assert_eq!(ardia.dir, mac_dir().join("Chromium"));
    assert_eq!(
        super::files(&ardia),
        [mac_dir().join("session.json"), mac_dir().join("live.json")]
    );
    assert_eq!(read::kinds(&ardia)[0], Kind::Spaces);
    let found = read::read(&ardia, read::kinds(&ardia), SystemTime::now()).unwrap();
    assert_eq!(left_out(&found, LIVE_FOLDER), 2);
    let sidebar: Vec<&str> = (found.spaces.iter())
        .filter(|space| space.from == SpaceFrom::Sidebar)
        .map(|space| space.name.as_str())
        .collect();
    assert_eq!(sidebar, ["Home", "Work", "Side", "Reading"]);
    let bookmarks: Vec<(&str, &FromProfile)> = (found.spaces.iter())
        .filter(|space| space.from == SpaceFrom::Bookmarks)
        .map(|space| (space.name.as_str(), &space.profile))
        .collect();
    assert_eq!(
        bookmarks,
        [
            ("Ardia – Personal", &FromProfile::Default),
            ("Ardia – Work", &work()),
        ]
    );
    let tally = read::tally(&found, &ardia);
    assert_eq!((tally.spaces, tally.favorites), (4, 6));

    let names: Vec<(String, String)> = (ardia.profiles.iter())
        .map(|profile| (profile.dir.clone(), profile.name.clone()))
        .collect();
    let existing = Existing {
        profiles: vec![(1, "Default".into())],
        ..Existing::default()
    };
    let plan = plan::plan(&found, &names, &existing);
    assert_eq!(plan.new_profiles, ["Work", "Reading"]);
}

#[test]
fn today_tabs_come_only_with_open_tabs_picked() {
    let ardia = ardia(&Roots::under(&home(), Os::Mac));
    let now = SystemTime::now();
    let today = |found: &Found| -> Vec<Vec<Tab>> {
        (found.spaces.iter())
            .filter(|space| space.from == SpaceFrom::Sidebar)
            .map(|space| space.today.clone())
            .collect()
    };
    let with = read::read(&ardia, &[Kind::Spaces, Kind::OpenTabs], now).unwrap();
    assert_eq!(
        today(&with),
        [
            vec![tab("https://today.example.org/", "")],
            vec![tab("https://work-today.example.org/", "Standup")],
            vec![],
            vec![],
        ]
    );
    let without = read::read(&ardia, &[Kind::Spaces], now).unwrap();
    assert!(today(&without).iter().all(Vec::is_empty));
    assert!(!without.spaces[0].pinned.is_empty());
}

#[test]
fn on_windows_the_session_is_beside_user_data() {
    let windows = std::env::temp_dir().join(format!("ilo-ardia-{}", std::process::id()));
    _ = fs::remove_dir_all(&windows);
    copy(&mac_dir(), &windows.join("AppData/Local/Ardia"));
    let local = windows.join("AppData/Local/Ardia");
    fs::rename(local.join("Chromium"), local.join("User Data")).unwrap();
    let ardia = ardia(&Roots::under(&windows, Os::Windows));
    let now = SystemTime::now();
    let there = read::read(&ardia, read::kinds(&ardia), now).unwrap();
    let mac = ardia_mac();
    let here = read::read(&mac, read::kinds(&mac), now).unwrap();
    fs::remove_dir_all(&windows).unwrap();
    assert_eq!(there, here);
}

fn ardia_mac() -> Source {
    ardia(&Roots::under(&home(), Os::Mac))
}

#[test]
fn on_linux_the_session_is_in_default_and_windows_are_a_map() {
    let ardia = ardia(&Roots::under(&home(), Os::Linux));
    let dir = home().join(".config/ardia");
    assert_eq!(
        super::files(&ardia),
        [
            dir.join("Default/Ardia/linux-session.json"),
            dir.join("Default/Ardia/live.canonical.json"),
        ]
    );
    let found = read::read(&ardia, read::kinds(&ardia), SystemTime::now()).unwrap();
    let desk = &found.spaces[0];
    assert_eq!(
        (desk.name.as_str(), desk.icon.as_str(), desk.from),
        ("Desk", "🐧", SpaceFrom::Sidebar)
    );
    assert_eq!(desk.pinned, [row("https://kernel.example.org/", "Kernel")]);
    assert_eq!(desk.today, [tab("https://forum.example.org/", "")]);
    assert_eq!(
        found.favorites,
        [(
            FromProfile::Default,
            vec![tab("https://tux.example.org/", "")]
        )]
    );
    assert_eq!(left_out(&found, LIVE_FOLDER), 1);
    assert_eq!(found.spaces[1].name, "Ardia");
    assert_eq!(found.spaces[1].from, SpaceFrom::Bookmarks);
}

#[test]
fn without_a_session_bookmarks_still_come() {
    let dir = std::env::temp_dir().join(format!("ilo-ardia-none-{}", std::process::id()));
    _ = fs::remove_dir_all(&dir);
    let support = dir.join("Library/Application Support/com.ardia.browser");
    copy(&mac_dir().join("Chromium"), &support.join("Chromium"));
    let ardia = ardia(&Roots::under(&dir, Os::Mac));
    assert!(super::files(&ardia).is_empty());
    assert_eq!(super::read(&ardia), Ok(None));
    let found = read::read(&ardia, read::kinds(&ardia), SystemTime::now()).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        found
            .spaces
            .iter()
            .all(|space| space.from == SpaceFrom::Bookmarks)
    );
    assert_eq!(found.spaces.len(), 2);
}

#[test]
fn the_session_is_read_from_a_copy_and_left_as_it_was() {
    let path = mac_dir().join("session.json");
    let before = (
        fs::read(&path).unwrap(),
        fs::metadata(&path).unwrap().modified().unwrap(),
    );
    let ardia = ardia_mac();
    super::read(&ardia).unwrap().unwrap();
    let after = (
        fs::read(&path).unwrap(),
        fs::metadata(&path).unwrap().modified().unwrap(),
    );
    assert_eq!(before, after);
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
