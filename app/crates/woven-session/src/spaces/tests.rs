use serde_json::json;

use super::*;

const ID_A: &str = "6ba7b810-9dad-41d1-80b4-00c04fd430c8";
const ID_B: &str = "1b4e28ba-2fa1-41d2-883f-0016d3cca427";
const ID_C: &str = "a8098c1a-f86e-41da-8d4b-a0c93f9a1a21";

fn page(n: u8) -> String {
    format!("cGFnZS{n}=")
}

fn tab(pages: u8) -> Tab {
    Tab {
        history: (0..pages).map(page).collect(),
        ..Tab::default()
    }
}

fn node(id: &str) -> Node {
    Node {
        id: id.into(),
        position: "AAEC".into(),
    }
}

fn read(value: Value) -> Session {
    Session::from_json(&value).expect("a session")
}

fn again(session: &Session) -> Session {
    Session::parse(&session.to_text()).expect("a session")
}

fn full() -> Session {
    let pinned = Tab {
        pinned_url: "https://mail.example/".into(),
        folder: 1,
        node: node(ID_C),
        ..tab(2)
    };
    let today = Tab {
        current: 1,
        seen: 1_765_000_000_123.,
        name: "Renamed".into(),
        icon: "star".into(),
        muted: true,
        folder: 0,
        session_storage: "storage-1".into(),
        ..tab(3)
    };
    let split = Tab {
        split: true,
        stacked: true,
        split_name: "Pair".into(),
        split_icon: "split".into(),
        share: 0.25,
        expanded: true,
        ..tab(1)
    };
    let favorite = Tab {
        pinned_url: "https://calendar.example/".into(),
        profile: "Profile 1".into(),
        site: 7,
        focused: true,
        ..tab(1)
    };
    Session {
        favorites: vec![favorite.clone(), tab(1)],
        spaces: vec![
            Space {
                name: "Home".into(),
                node: node(ID_A),
                color: Some(0x12_3456),
                icon: "house".into(),
                theme: "dusk".into(),
                touched: false,
                profile: "Profile 1".into(),
                agent: None,
                pinned_open: false,
                pinned: vec![tab(1), pinned],
                folders: vec![
                    Folder {
                        name: "Work".into(),
                        icon: "case".into(),
                        open: false,
                        live: LIVE_PULL_REQUESTS,
                        at: 1,
                        node: node(ID_B),
                        ..Folder::default()
                    },
                    Folder {
                        name: "Inner".into(),
                        folder: 0,
                        at: 1,
                        node: node(ID_C),
                        ..Folder::default()
                    },
                ],
                today: vec![today, tab(1), split],
                today_folders: vec![Folder {
                    name: "Reading".into(),
                    open: false,
                    ..Folder::default()
                }],
                favorites: vec![favorite],
                shown: 3,
                shown_favorite: 1,
                shown_own_favorite: 0,
            },
            Space {
                name: "Agent".into(),
                agent: Some(Agent {
                    id: "claude".into(),
                    name: "Claude".into(),
                }),
                today: vec![tab(1)],
                ..Space::default()
            },
        ],
        windows: vec![
            Window {
                space: 1,
                bounds: Bounds::new(10, 20, 1200, 800),
                sidebar_width: 260.5,
                kept: "{\"tall\":true}".into(),
                fullscreen: true,
                maximized: false,
            },
            Window {
                maximized: true,
                ..Window::default()
            },
        ],
        archive: vec![
            Archived {
                url: "https://old.example/".into(),
                title: "Old".into(),
                archived: 1_765_000_000_000.,
                little: true,
                space: ID_A.into(),
                reopens: true,
                profile: "Profile 1".into(),
                saved: Some(Tab {
                    current: 1,
                    ..tab(2)
                }),
                index: 4,
            },
            Archived {
                url: "https://older.example/".into(),
                title: "".into(),
                archived: 1_764_000_000_000.,
                ..Archived::default()
            },
        ],
        closed_windows: vec![ClosedWindow {
            closed: 1_765_000_000_500.,
            space: ID_A.into(),
            tab: ID_B.into(),
            bounds: Bounds::new(-40, 0, 900, 700),
            sidebar_width: 240.,
            fullscreen: false,
            maximized: true,
            profile: "Profile 1".into(),
        }],
        favorites_scope: FAVORITES_SPACE,
        kept: "{\"bar\":1}".into(),
        last_id: 18_446_744_073_709_551_000,
    }
}

#[test]
fn a_session_comes_back_as_it_was_written() {
    let session = full();
    assert_eq!(again(&session), session);
    assert_eq!(
        again(&Session {
            spaces: vec![Space::default()],
            ..Session::default()
        })
        .spaces
        .len(),
        1
    );
}

#[test]
fn it_is_written_with_the_keys_the_core_wrote() {
    let written = full().to_json();
    let home = &written["spaces"][0];
    assert_eq!(home["name"], "Home");
    assert_eq!(home["id"], ID_A);
    assert_eq!(home["position"], "AAEC");
    assert_eq!(home["color"], 0x12_3456);
    assert_eq!(home["untouched"], true);
    assert_eq!(home["pinned_open"], false);
    assert_eq!(home["shown"], 3);
    assert_eq!(home["shown_favorite"], 1);
    assert_eq!(home["shown_own_favorite"], 0);
    assert_eq!(home["profile"], "Profile 1");
    let pinned = home["pinned"].as_array().unwrap();
    assert_eq!(
        pinned.len(),
        4,
        "two tabs with the two folders between them"
    );
    assert_eq!(pinned[0]["history"], json!([page(0)]));
    assert_eq!(pinned[1]["folder"], "Work");
    assert_eq!(pinned[1]["live"], "pull-requests");
    assert_eq!(pinned[1]["open"], false);
    assert_eq!(pinned[1].get("parent"), None);
    assert_eq!(pinned[2]["folder"], "Inner");
    assert_eq!(pinned[2]["parent"], ID_B);
    assert_eq!(pinned[3]["parent"], ID_C);
    assert_eq!(pinned[3]["pinned_url"], "https://mail.example/");
    let today = home["today"].as_array().unwrap();
    assert_eq!(today[0]["today_folder"], 0);
    assert_eq!(today[0]["seen"], 1_765_000_000_123.);
    assert_eq!(today[0]["muted"], true);
    assert_eq!(today[0]["session_storage"], "storage-1");
    assert_eq!(
        today[1].as_object().unwrap().len(),
        2,
        "history and current alone"
    );
    assert_eq!(today[2]["split"], true);
    assert_eq!(today[2]["share"], 0.25);
    assert_eq!(
        home["today_folders"],
        json!([{"folder": "Reading", "open": false}])
    );
    assert_eq!(
        written["spaces"][1]["agent"],
        json!({"id": "claude", "name": "Claude"})
    );
    assert_eq!(written["favorites"][0]["site"], 7);
    assert_eq!(written["favorites"][0]["focused"], true);
    assert_eq!(
        written["windows"][0],
        json!({"space": 1, "bounds": [10, 20, 1200, 800], "sidebar_width": 260.5,
               "kept": "{\"tall\":true}", "fullscreen": true})
    );
    assert_eq!(
        written["windows"][1],
        json!({"space": 0, "maximized": true})
    );
    assert_eq!(written["kept"], "{\"bar\":1}");
    assert_eq!(written["archive"][0]["reopens"], true);
    assert_eq!(written["archive"][0]["index"], 4);
    assert_eq!(written["archive"][0]["saved"]["current"], 1);
    assert_eq!(
        written["archive"][1],
        json!({"url": "https://older.example/", "title": "", "archived": 1_764_000_000_000.,
               "little": false})
    );
    assert_eq!(written["closed_windows"][0]["reopens"], true);
    assert_eq!(written["last_id"], "18446744073709551000");
    assert_eq!(written["settings"], json!({"favorites_scope": "space"}));
}

#[test]
fn a_file_without_a_space_to_restore_is_none() {
    assert_eq!(Session::parse("not json"), None);
    assert_eq!(Session::parse("[]"), None);
    assert_eq!(Session::parse(r#"{"favorites": []}"#), None);
    assert_eq!(Session::parse(r#"{"spaces": []}"#), None);
    assert_eq!(
        Session::parse(r#"{"spaces": [{"name": "No today"}, {"today": []}, 3]}"#),
        None
    );
}

#[test]
fn a_session_from_before_windows_were_kept_has_one() {
    let session = read(json!({
        "spaces": [{"name": "A", "today": []}, {"name": "B", "today": []}],
        "shown": 7,
        "sidebar_width": 300,
        "fullscreen": true,
    }));
    assert_eq!(
        session.windows,
        [Window {
            space: 1,
            sidebar_width: 300.,
            fullscreen: true,
            ..Window::default()
        }]
    );
}

#[test]
fn a_windows_space_and_bounds_are_taken_only_as_they_can_be() {
    let session = read(json!({
        "spaces": [{"name": "A", "today": []}],
        "windows": [
            {"space": 5, "bounds": [1, 2, 3, 4]},
            {"space": -2, "bounds": [1, 2.5, 3, 4]},
            {"bounds": [1, 2, 3]},
            {"bounds": [0, 0, -5, 10], "kept": "x".repeat(KEPT_MOST + 1)},
            "not a window",
        ],
        "kept": "y".repeat(KEPT_MOST),
    }));
    let windows = &session.windows;
    assert_eq!(windows.len(), 4);
    assert_eq!(
        (windows[0].space, windows[0].bounds),
        (0, Bounds::new(1, 2, 3, 4))
    );
    assert_eq!(
        (windows[1].space, windows[1].bounds),
        (0, Bounds::default())
    );
    assert_eq!(windows[2].bounds, Bounds::default());
    assert_eq!(windows[3].bounds, Bounds::new(0, 0, 0, 10));
    assert!(windows[3].bounds.is_empty());
    assert_eq!(windows[3].kept, "");
    assert_eq!(session.kept.len(), KEPT_MOST);
}

#[test]
fn a_tab_without_pages_or_its_current_one_is_left_out() {
    let good = json!({"history": [page(0), page(1)], "current": 1});
    assert!(Tab::read(&good).is_some());
    for bad in [
        json!({"current": 0}),
        json!({"history": [], "current": 0}),
        json!({"history": [page(0)], "current": 1}),
        json!({"history": [page(0)], "current": -1}),
        json!({"history": [page(0), 3]}),
        json!("a tab"),
    ] {
        assert_eq!(Tab::read(&bad), None, "{bad}");
    }
    assert_eq!(
        Tab::read(&json!({"history": [page(0)]})).unwrap().current,
        0
    );
}

#[test]
fn what_a_tab_keeps_of_a_split_needs_the_split() {
    let lone = Tab::read(&json!({
        "history": [page(0)], "stacked": true, "split_name": "Pair", "split_icon": "s",
        "site": -4, "share": 0.5,
    }))
    .unwrap();
    assert!(!lone.stacked);
    assert_eq!(
        (lone.split_name.as_str(), lone.split_icon.as_str()),
        ("", "")
    );
    assert_eq!(lone.site, 0);
    assert_eq!(lone.share, 0.5);
    let split = Tab::read(&json!({
        "history": [page(0)], "split": true, "stacked": true, "split_name": "Pair",
    }))
    .unwrap();
    assert!(split.stacked);
    assert_eq!(split.split_name, "Pair");
}

#[test]
fn the_shown_tab_counts_every_row_but_folders_and_lands_on_those_kept() {
    let space = &read(json!({"spaces": [{
        "name": "A",
        "pinned": [
            {"history": [page(0)]},
            {"folder": "F"},
            {"history": []},
            {"history": [page(1)]},
        ],
        "today": [{"folder": "not one in Today"}, {"history": [page(2)]}],
        "shown": 4,
    }]}))
    .spaces[0];
    assert_eq!(space.pinned.len(), 2);
    assert_eq!(space.today.len(), 1);
    assert_eq!(space.shown, 2, "the Today tab, after the two pinned kept");
    let missing = &read(json!({"spaces": [{
        "name": "A", "pinned": [{"history": []}], "today": [], "shown": 0,
    }]}))
    .spaces[0];
    assert_eq!(missing.shown, -1);
}

#[test]
fn folders_hold_by_parent_id_or_by_depth_from_before_ids() {
    let space = &read(json!({"spaces": [{
        "name": "A",
        "pinned": [
            {"folder": "Outer", "id": ID_A, "position": "AA"},
            {"folder": "Inner", "parent": ID_A, "id": ID_B, "position": "AB"},
            {"history": [page(0)], "parent": ID_B},
            {"history": [page(1)], "parent": ID_C},
            {"folder": "Not a uuid", "id": "Not-A-Uuid"},
            {"history": [page(2)], "parent": "Not-A-Uuid"},
        ],
        "today": [],
    }]}))
    .spaces[0];
    assert_eq!(space.folders[1].folder, 0);
    assert_eq!(space.folders[1].at, 0);
    assert_eq!(space.folders[2].at, 2);
    let folders: Vec<i32> = space.pinned.iter().map(|tab| tab.folder).collect();
    assert_eq!(folders, [1, -1, -1]);
    assert_eq!(space.pinned[0].node, Node::default());
    let old = &read(json!({"spaces": [{
        "name": "A",
        "pinned": [
            {"folder": "Outer"},
            {"folder": "Inner", "depth": 1},
            {"history": [page(0)], "depth": 2},
            {"history": [page(1)], "depth": 1},
            {"history": [page(2)]},
            {"folder": "Next", "depth": -3},
        ],
        "today": [],
    }]}))
    .spaces[0];
    assert_eq!(old.folders[1].folder, 0);
    assert_eq!(old.folders[2].folder, -1);
    assert_eq!(old.folders[2].at, 3);
    let folders: Vec<i32> = old.pinned.iter().map(|tab| tab.folder).collect();
    assert_eq!(folders, [1, 0, -1]);
}

#[test]
fn a_today_tab_is_in_a_today_folder_only_with_a_name() {
    let space = &read(json!({"spaces": [{
        "name": "A",
        "today_folders": [{"folder": "Reading", "icon": "book"}, {"open": false}, 3],
        "today": [
            {"history": [page(0)], "today_folder": 0},
            {"history": [page(1)], "today_folder": 1},
            {"history": [page(2)], "today_folder": 9},
            {"history": [page(3)], "today_folder": -1},
        ],
    }]}))
    .spaces[0];
    assert_eq!(space.today_folders.len(), 3);
    assert_eq!(space.today_folders[0].icon, "book");
    assert!(space.today_folders[0].open);
    assert_eq!(space.today_folders[1], Folder::default());
    let folders: Vec<i32> = space.today.iter().map(|tab| tab.folder).collect();
    assert_eq!(folders, [0, -1, -1, -1]);
}

#[test]
fn a_spaces_favorite_indexes_land_on_the_favorites_kept() {
    let session = read(json!({
        "favorites": [{"history": []}, {"history": [page(0)]}, {"history": [page(1)]}],
        "spaces": [
            {"name": "A", "today": [], "shown_favorite": 2,
             "favorites": [{"history": []}, {"history": [page(2)]}], "shown_own_favorite": 1},
            {"name": "B", "today": [], "shown_favorite": 0, "shown_own_favorite": 0},
            {"name": "C", "today": [], "shown_favorite": 9},
        ],
    }));
    assert_eq!(session.favorites.len(), 2);
    let a = &session.spaces[0];
    assert_eq!(
        (a.shown_favorite, a.favorites.len(), a.shown_own_favorite),
        (1, 1, 0)
    );
    assert_eq!(session.spaces[1].shown_favorite, -1);
    assert_eq!(session.spaces[1].shown_own_favorite, -1);
    assert_eq!(session.spaces[2].shown_favorite, -1);
}

#[test]
fn a_spaces_color_agent_and_flags_read_as_the_core_read_them() {
    let session = read(json!({"spaces": [
        {"name": "A", "today": [], "color": -1, "agent": {"id": "", "name": "No id"}},
        {"name": "B", "today": [], "color": 2.5, "agent": {"id": "codex"}},
        {"name": "C", "today": [], "agent": {"id": "codex", "name": "Codex"},
         "untouched": false, "pinned_open": true},
    ]}));
    assert_eq!(session.spaces[0].color, Some(0xff_ffff));
    assert_eq!(session.spaces[0].agent, None);
    assert_eq!(session.spaces[1].color, None);
    assert_eq!(session.spaces[1].agent, None);
    assert_eq!(session.spaces[2].agent.as_ref().unwrap().name, "Codex");
    assert!(session.spaces[2].touched && session.spaces[2].pinned_open);
}

#[test]
fn the_archive_keeps_rows_with_a_url_title_and_time() {
    let session = read(json!({
        "spaces": [{"name": "A", "today": []}],
        "archive": [
            {"url": "https://a.example/", "title": "A", "archived": 5},
            {"url": "https://b.example/", "title": "B"},
            {"title": "C", "archived": 5},
            {"url": "https://d.example/", "title": "D", "archived": 6, "reopens": true,
             "profile": "Profile 2", "little": true, "space": ID_A,
             "saved": {"history": [page(0)]}, "index": -3},
            {"url": "https://e.example/", "title": "E", "archived": 7,
             "saved": {"history": []}, "index": 2},
        ],
    }));
    let archive = &session.archive;
    assert_eq!(archive.len(), 3);
    assert_eq!(archive[0].archived, 5.);
    assert!(!archive[0].reopens && archive[0].profile.is_empty());
    assert!(archive[1].reopens && archive[1].little);
    assert_eq!(archive[1].profile, "Profile 2");
    assert_eq!(archive[1].index, 0);
    assert_eq!(archive[1].saved.as_ref().unwrap().history, [page(0)]);
    assert_eq!((archive[2].saved.as_ref(), archive[2].index), (None, 0));
}

#[test]
fn who_closed_a_tab_and_its_profile_outlast_a_relaunch_and_nothing_else_is_saved() {
    for (reopens, profile) in [
        (false, ""),
        (true, ""),
        (false, "Profile 3"),
        (true, "Default"),
    ] {
        let mut row = Map::new();
        write_closed(reopens, profile, &mut row);
        assert_eq!(
            row.len(),
            usize::from(reopens) + usize::from(!profile.is_empty())
        );
        let mut archived = row.clone();
        archived.insert("url".into(), "https://a.example/".into());
        archived.insert("title".into(), "".into());
        archived.insert("archived".into(), 1.into());
        let back = Archived::read(&Value::Object(archived)).unwrap();
        assert_eq!((back.reopens, back.profile.as_str()), (reopens, profile));
    }
}

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, most: u64) -> u64 {
        self.next() % most
    }

    fn coin(&mut self) -> bool {
        self.below(2) == 1
    }

    fn uuid(&mut self) -> String {
        const HEX: &[u8] = b"0123456789abcdef";
        let mut text: Vec<u8> = Vec::new();
        for run in [8, 4, 4, 4, 12] {
            if !text.is_empty() {
                text.push(b'-');
            }
            for _ in 0..run {
                text.push(HEX[self.below(16) as usize]);
            }
        }
        text[14] = b'4';
        text[19] = HEX[8 + self.below(4) as usize];
        String::from_utf8(text).unwrap()
    }
}

#[test]
fn a_closed_windows_record_outlasts_a_relaunch() {
    let closed = ClosedWindow {
        closed: 1_800_000_000_000.,
        bounds: Bounds::new(40, 60, 1200, 800),
        maximized: true,
        fullscreen: true,
        sidebar_width: 260.,
        space: ID_A.into(),
        tab: ID_B.into(),
        profile: "Profile 1".into(),
    };
    let text = serde_json::to_string(&closed.write()).unwrap();
    let back = ClosedWindow::read(&serde_json::from_str(&text).unwrap()).unwrap();
    assert_eq!(back, closed);
    let mut spaceless = closed.write();
    spaceless.as_object_mut().unwrap().remove("space");
    assert_eq!(ClosedWindow::read(&spaceless), None);
}

#[test]
fn every_closed_windows_record_comes_back_as_it_was_saved() {
    for seed in 0..5000 {
        let mut dice = Dice(seed);
        let big: u64 = if dice.below(8) == 0 { 1 << 30 } else { 4000 };
        let any = |dice: &mut Dice| dice.below(big) as i32;
        let bounds = match dice.below(4) {
            0 => Bounds::default(),
            _ => {
                let half = (big / 2) as i32;
                let (x, y) = (any(&mut dice) - half, any(&mut dice) - half);
                Bounds::new(x, y, any(&mut dice), any(&mut dice))
            }
        };
        let closed = ClosedWindow {
            closed: 1_800_000_000_000. + dice.below(1 << 30) as f64,
            bounds,
            maximized: dice.coin(),
            fullscreen: dice.coin(),
            sidebar_width: if dice.coin() {
                dice.below(1000) as f64 / 4.
            } else {
                0.
            },
            space: dice.uuid(),
            tab: if dice.coin() {
                dice.uuid()
            } else {
                String::new()
            },
            profile: match dice.coin() {
                true => String::new(),
                false => format!("Profile {}", dice.below(9)),
            },
        };
        let text = serde_json::to_string(&closed.write()).unwrap();
        let back = ClosedWindow::read(&serde_json::from_str(&text).unwrap()).unwrap();
        let expected = ClosedWindow {
            bounds: if closed.bounds.is_empty() {
                Bounds::default()
            } else {
                closed.bounds
            },
            ..closed.clone()
        };
        assert_eq!(back, expected, "{seed}");
    }
}

#[test]
fn a_closed_window_record_of_any_shape_loads_or_is_refused_without_harm() {
    let values = [
        Value::Null,
        json!(true),
        json!(0),
        json!(-1),
        json!(2_147_483_647),
        json!(1.5),
        json!(-1e300),
        json!(1e300),
        json!(""),
        json!("not-a-uuid"),
        json!("6BA7B810-9DAD-41D1-80B4-00C04FD430C8"),
        json!(ID_A),
        json!([]),
        json!([1, 2, 3, 4]),
        json!([-2_147_483_648_i64, 2_147_483_647, 2_147_483_647, -5]),
        json!([1, 2.5, 3, 4]),
        json!([1, 2, 3]),
        json!({}),
    ];
    let keys = [
        "closed",
        "space",
        "tab",
        "bounds",
        "sidebar_width",
        "fullscreen",
        "maximized",
        "profile",
        "reopens",
    ];
    let mut loaded = 0;
    for seed in 0..20000 {
        let mut dice = Dice(seed);
        let mut record = Map::new();
        for key in keys {
            if dice.below(3) != 0 {
                let value = values[dice.below(values.len() as u64) as usize].clone();
                record.insert(key.into(), value);
            }
        }
        let has = record.get("space").is_some_and(Value::is_string)
            && record.get("closed").is_some_and(Value::is_number);
        let window = ClosedWindow::read(&Value::Object(record));
        assert_eq!(window.is_some(), has, "{seed}");
        if let Some(window) = window {
            loaded += 1;
            assert!(window.bounds.width >= 0 && window.bounds.height >= 0);
        }
    }
    assert!(loaded > 500);
}

#[test]
fn last_id_and_the_favorites_scope_are_read() {
    let session = read(json!({
        "spaces": [{"name": "A", "today": []}],
        "last_id": "41",
        "settings": {"favorites_scope": "every", "restore_windows": false},
    }));
    assert_eq!(
        (session.last_id, session.favorites_scope),
        (41, FAVORITES_EVERY)
    );
    let session = read(json!({
        "spaces": [{"name": "A", "today": []}],
        "last_id": 41,
        "settings": {"favorites_scope": "nonsense"},
    }));
    assert_eq!(
        (session.last_id, session.favorites_scope),
        (0, FAVORITES_PROFILE)
    );
}

#[test]
fn the_settings_the_app_took_from_this_file_are_still_read_from_one_written_before() {
    let old = r#"{"spaces": [{"name": "A", "today": []}],
                  "settings": {"favorites_scope": "space", "restore_windows": false}}"#;
    let settings = crate::Settings::from_spaces(old).unwrap();
    assert!(!settings.restore_windows);
    assert_eq!(
        Session::parse(old).unwrap().favorites_scope,
        FAVORITES_SPACE
    );
}

#[test]
fn a_profiles_sidebar_is_its_own_spaces_and_favorites_and_none_of_agents() {
    let mut session = full();
    session.favorites[1].profile = String::new();
    session.spaces.push(Space {
        name: "Start's".into(),
        shown_favorite: 1,
        ..Space::default()
    });
    session.spaces[0].shown_favorite = 0;
    let sidebar = session.sidebar("Profile 1", "Default");
    assert_eq!(sidebar.favorites.len(), 1);
    let names: Vec<&str> = sidebar.spaces.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Home"]);
    assert_eq!(sidebar.spaces[0].shown_favorite, 0);
    assert!(sidebar.windows.is_empty() && sidebar.archive.is_empty());
    let start = session.sidebar("Default", "Default");
    let names: Vec<&str> = start.spaces.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["Start's"]);
    assert_eq!(start.spaces[0].shown_favorite, 0);
    assert_eq!(
        session.sidebar_profiles("Default"),
        ["Default", "Profile 1"]
    );
    assert_eq!(session.sidebar_profiles(""), ["Profile 1"]);
}

#[test]
fn only_a_lowercase_uuid_is_a_nodes_id() {
    assert!(is_uuid(ID_A));
    assert!(!is_uuid(&ID_A.to_uppercase()));
    assert!(!is_uuid("6ba7b810-9dad-41d1-80b4-00c04fd430c"));
    assert!(!is_uuid("6ba7b810x9dad-41d1-80b4-00c04fd430c8"));
}
