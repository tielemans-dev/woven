use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use gpui::{Entity, TestAppContext};

use super::found::{Failed, FromProfile, Node};
use super::read::{self, Kind};
use super::sources::{self, Os, Roots};
use super::tests::{Browser, history_file, home, view_of, write};
use super::{ImportView, Step};

const CORRUPT: &[u8] = b"this is not a database, just bytes where one should be";

fn url(name: &str, url: &str) -> String {
    format!(r#"{{"type": "url", "name": "{name}", "url": "{url}"}}"#)
}

fn folder(name: &str, children: &[String]) -> String {
    format!(
        r#"{{"type": "folder", "name": "{name}", "children": [{}]}}"#,
        children.join(",")
    )
}

fn bookmarks(bar: &[String]) -> String {
    format!(
        r#"{{"roots": {{"bookmark_bar": {{"type": "folder", "name": "Bookmarks bar",
            "children": [{}]}}}}, "version": 1}}"#,
        bar.join(",")
    )
}

fn two_profiles(name: &str) -> PathBuf {
    let home = home(name);
    let chrome = home.join(".config/google-chrome");
    write(
        chrome.join("Local State"),
        r#"{"profile": {"info_cache": {"Default": {"name": "Me"}, "Profile 1": {"name": "Work"}}}}"#,
    );
    let me = chrome.join("Default");
    write(me.join("Preferences"), "{}");
    let a = url("", "https://a.example.com/");
    let b = url("", "https://b.example.com/");
    let c = url("", "https://c.example.com/");
    let mail = url("Mail", "https://mail.example.com/");
    write(
        me.join("Bookmarks"),
        &bookmarks(&[
            mail.clone(),
            folder("Projects", &[a.clone(), b.clone()]),
            folder("Projects", &[b, c]),
            folder("Empty", &[]),
        ]),
    );
    fs::write(me.join("History"), CORRUPT).unwrap();
    let work = chrome.join("Profile 1");
    write(work.join("Preferences"), "{}");
    write(
        work.join("Bookmarks"),
        &bookmarks(&[mail, folder("Projects", &[a]), folder("Empty", &[])]),
    );
    let page = ("https://work.example.com/", Some("Work"), 2, 0, 60, false);
    history_file(&work.join("History"), SystemTime::now(), &[page]);
    fs::write(work.join("Web Data"), CORRUPT).unwrap();
    home
}

fn mend(home: &Path) {
    let chrome = home.join(".config/google-chrome");
    let page = ("https://me.example.com/", Some("Me"), 1, 0, 30, false);
    history_file(&chrome.join("Default/History"), SystemTime::now(), &[page]);
    fs::remove_file(chrome.join("Profile 1/Web Data")).unwrap();
}

fn said(view: &Entity<ImportView>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |view, _| match &view.step {
        Step::Done(said) => said.to_string(),
        _ => panic!("not done"),
    })
}

fn preview(view: &Entity<ImportView>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.pick(0, cx));
    cx.run_until_parked();
}

fn import(browser: &Browser, view: &Entity<ImportView>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.import(cx));
    settle(browser, cx);
}

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.update(|cx| browser.load(cx));
    cx.run_until_parked();
    cx.update(|cx| browser.added(cx));
    cx.run_until_parked();
}

fn retry(browser: &Browser, view: &Entity<ImportView>, cx: &mut TestAppContext) {
    assert!(view.read_with(cx, |view, _| view.can_retry()));
    view.update(cx, |view, cx| view.retry(cx));
    settle(browser, cx);
}

const PLACED: [(&str, &str, &str); 3] = [
    ("Space", "Default", ""),
    (
        "Chrome – Me",
        "Default",
        "Mail=https://mail.example.com/, Projects[https://a.example.com/, \
         https://b.example.com/], Projects[https://b.example.com/, https://c.example.com/], Empty[]",
    ),
    (
        "Chrome – Work",
        "Work",
        "Mail=https://mail.example.com/, Projects[https://a.example.com/], Empty[]",
    ),
];

fn expected() -> Vec<(String, String, String)> {
    (PLACED.iter())
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect()
}

#[test]
fn a_corrupt_category_fails_alone_and_the_other_profile_still_reads() {
    let home = two_profiles("n18-read");
    let source = &super::importable(&Roots::under(&home, Os::Linux))[0];
    let kinds = [Kind::Bookmarks, Kind::History, Kind::Addresses];
    let found = read::read(source, &kinds, SystemTime::now()).unwrap();
    let spaces: Vec<_> = (found.spaces.iter())
        .map(|space| (space.name.as_str(), &space.profile, space.pinned.len()))
        .collect();
    let work = FromProfile::Custom("Profile 1".into());
    assert_eq!(
        spaces,
        [
            ("Chrome – Me", &FromProfile::Default, 4),
            ("Chrome – Work", &work, 3)
        ]
    );
    let empty = Node::Folder {
        name: "Empty".into(),
        children: Vec::new(),
    };
    assert!(
        found
            .spaces
            .iter()
            .all(|space| space.pinned.contains(&empty))
    );
    assert_eq!(found.history.len(), 1, "Work's history still comes");
    assert_eq!(found.history[0].0, work);
    let failed: Vec<(Option<&str>, Kind)> = (found.failed.iter())
        .map(|Failed { profile, kind, .. }| (profile.as_deref(), *kind))
        .collect();
    assert_eq!(
        failed,
        [(Some("Me"), Kind::History), (Some("Work"), Kind::Addresses)]
    );
    assert!(found.failed.iter().all(|failed| !failed.error.is_empty()));
    let kept = read::keep(&found, source, &[Kind::Bookmarks, Kind::Addresses]).unwrap();
    assert_eq!(
        kept.failed.len(),
        1,
        "turning History off drops its failure"
    );
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn the_preview_says_where_each_profile_goes_and_what_it_couldnt_read(cx: &mut TestAppContext) {
    let home = two_profiles("n18-preview");
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    view.read_with(cx, |view, _| {
        let choices: Vec<(Kind, String)> = view.choices();
        assert_eq!(
            choices,
            [
                (Kind::Bookmarks, "7 in 5 folders".to_string()),
                (Kind::History, "1 page".to_string())
            ]
        );
        assert_eq!(view.bookmarks_into(), ["Chrome – Me", "Chrome – Work"]);
        assert_eq!(
            view.note().as_deref(),
            Some(
                "Into **Default** and a new profile, **Work**. Cards and sign-ins don't come: \
                 you sign in to each site again."
            )
        );
        assert_eq!(
            view.failed().as_deref(),
            Some("Couldn't read Me's history and Work's addresses. The rest still comes in.")
        );
    });
    assert_eq!(browser.shapes().len(), 1, "a preview places nothing");
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn it_copies_once_says_what_failed_and_try_again_brings_only_whats_missing(
    cx: &mut TestAppContext,
) {
    let home = two_profiles("n18-copy");
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    import(&browser, &view, cx);
    assert_eq!(
        said(&view, cx),
        "2 Spaces, 7 pinned tabs and 1 page of history came in from Chrome. Couldn't read Me's \
         history and Work's addresses. Try again to bring only what's missing."
    );
    assert_eq!(browser.shapes(), expected());
    assert_eq!(browser.pages(), 1);
    let mine = home.join(".config/google-chrome/Default/Bookmarks");
    let before = fs::read(&mine).unwrap();
    write(
        mine.clone(),
        &bookmarks(&[url("New", "https://new.example.com/")]),
    );
    cx.run_until_parked();
    assert_eq!(
        browser.shapes(),
        expected(),
        "the copy doesn't follow its source"
    );
    fs::write(&mine, before).unwrap();
    mend(&home);
    retry(&browser, &view, cx);
    assert_eq!(said(&view, cx), "1 page of history came in from Chrome.");
    assert!(!view.read_with(cx, |view, _| view.can_retry()));
    assert_eq!(
        browser.shapes(),
        expected(),
        "trying again adds no duplicates"
    );
    assert_eq!(browser.pages(), 2);
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn without_a_regular_window_nothing_is_placed_and_try_again_places_it(cx: &mut TestAppContext) {
    let home = two_profiles("n18-window");
    mend(&home);
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    browser.set_windowless(true);
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    import(&browser, &view, cx);
    let app = env!("PRODUCT_NAME");
    assert_eq!(
        said(&view, cx),
        format!(
            "Nothing came in: {app} imports only into a regular window, never a private one. \
             Open one, then try again."
        )
    );
    assert_eq!(browser.shapes().len(), 1, "nothing placed without a window");
    assert_eq!(browser.pages(), 0);
    browser.set_windowless(false);
    retry(&browser, &view, cx);
    assert_eq!(browser.shapes(), expected());
    assert_eq!(browser.pages(), 2);
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn a_tab_the_window_refuses_is_counted_not_dropped(cx: &mut TestAppContext) {
    let home = two_profiles("n18-refused");
    mend(&home);
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    browser.refuse("https://c.example.com/");
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    import(&browser, &view, cx);
    let done = said(&view, cx);
    assert!(
        done.ends_with("1 tab couldn't be added. Try again to bring only what's missing."),
        "{done}"
    );
    retry(&browser, &view, cx);
    assert_eq!(said(&view, cx), "1 pinned tab came in from Chrome.");
    assert_eq!(browser.shapes(), expected());
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn cancel_before_the_profiles_open_places_nothing_and_import_again_finishes(
    cx: &mut TestAppContext,
) {
    let home = two_profiles("n18-cancel");
    mend(&home);
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    view.update(cx, |view, cx| view.import(cx));
    cx.run_until_parked();
    view.update(cx, |view, cx| view.cancel(cx));
    let empty: Vec<_> = (browser.shapes().into_iter())
        .map(|(_, _, rows)| rows)
        .collect();
    assert!(empty.iter().all(String::is_empty), "{empty:?}");
    assert!(view.read_with(cx, |view, _| matches!(view.step, Step::Cancelled { .. })));
    view.update(cx, |view, cx| view.import_again(cx));
    settle(&browser, cx);
    assert_eq!(
        browser.shapes(),
        expected(),
        "the made Spaces fill, no new ones"
    );
    fs::remove_dir_all(home).unwrap();
}

#[gpui::test]
fn retry_and_import_again_keep_the_chosen_copy_of_a_folder_in_one_profile(cx: &mut TestAppContext) {
    let home = two_profiles("n18-folders");
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    view.update(cx, |view, cx| {
        view.choose_folders(cx);
        let labels = view
            .folders
            .names
            .as_ref()
            .unwrap()
            .iter()
            .map(|c| c.label.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                "Chrome – Me · Bookmarks Bar",
                "Chrome – Me · Projects",
                "Chrome – Me · Projects (2)",
                "Chrome – Me · Empty",
                "Chrome – Work · Bookmarks Bar",
                "Chrome – Work · Projects",
                "Chrome – Work · Empty",
            ]
        );
        view.toggle_folder(2, cx);
        view.toggle_folder(6, cx);
        assert_eq!(
            view.choices()[0],
            (Kind::Bookmarks, "5 in 3 folders".into())
        );
        view.import(cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| view.cancel(cx));
    view.update(cx, |view, cx| view.import_again(cx));
    settle(&browser, cx);
    let mut placed = expected();
    placed[1].2 = "Mail=https://mail.example.com/, Projects[https://a.example.com/, \
         https://b.example.com/], Empty[]"
        .into();
    placed[2].2 = "Mail=https://mail.example.com/, Projects[https://a.example.com/]".into();
    assert_eq!(browser.shapes(), placed);
    mend(&home);
    retry(&browser, &view, cx);
    assert_eq!(said(&view, cx), "1 page of history came in from Chrome.");
    assert_eq!(browser.shapes(), placed);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn excluding_all_folders_keeps_open_tabs_and_unrelated_sidebar_rows() {
    let home = two_profiles("n18-today");
    let source = &super::importable(&Roots::under(&home, Os::Linux))[0];
    let mut found = read::read(source, &[Kind::Bookmarks], SystemTime::now()).unwrap();
    let mut sidebar = found.spaces[0].clone();
    sidebar.from = super::found::SpaceFrom::Sidebar;
    found.spaces.insert(0, sidebar.clone());
    let today = super::found::Tab {
        url: "https://open.example.com/".into(),
        name: "Open".into(),
    };
    found.spaces[1].today.push(today.clone());
    let choices = read::folders(&found, source);
    assert_eq!(choices.len(), 7);
    let all = choices.into_iter().map(|c| c.folder).collect();
    read::leave_out(&mut found, &all);
    assert_eq!(found.spaces.len(), 2);
    assert_eq!(found.spaces[0], sidebar);
    assert!(found.spaces[1].pinned.is_empty());
    assert_eq!(found.spaces[1].today, [today]);
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_corrupt_sidebar_leaves_the_profiles_data_readable() {
    let scratch = home("n18-sidebar");
    copy(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/import/fixture"),
        &scratch,
    );
    let arc = scratch.join("Library/Application Support/Arc");
    fs::write(arc.join("StorableSidebar.json"), "not json").unwrap();
    let source = (sources::find(&Roots::under(&scratch, Os::Mac)).into_iter())
        .find(|source| source.browser.name == "Arc")
        .unwrap();
    let found = read::read(&source, read::kinds(&source), SystemTime::now()).unwrap();
    let failed: Vec<(Option<&str>, Kind)> = (found.failed.iter())
        .map(|failed| (failed.profile.as_deref(), failed.kind))
        .collect();
    assert_eq!(
        failed,
        [
            (None, Kind::Spaces),
            (None, Kind::OpenTabs),
            (None, Kind::Favorites)
        ]
    );
    assert_eq!(
        super::failed_line(&found.failed, &source).as_deref(),
        Some("Couldn't read Arc's Spaces, open tabs and favorites.")
    );
    fs::remove_dir_all(scratch).unwrap();
}

fn copy(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[gpui::test]
fn a_window_closing_while_a_profile_opens_stops_before_placing(cx: &mut TestAppContext) {
    let home = two_profiles("n18-closing");
    mend(&home);
    let browser = Rc::new(Browser::new(Some(Roots::under(&home, Os::Linux))));
    let view = view_of(&browser, false, cx);
    preview(&view, cx);
    view.update(cx, |view, cx| view.import(cx));
    cx.run_until_parked();
    browser.set_windowless(true);
    cx.update(|cx| browser.load(cx));
    cx.run_until_parked();
    let done = said(&view, cx);
    assert!(
        done.ends_with("The two Spaces it made are empty, and trying again fills them."),
        "{done}"
    );
    let rows: Vec<String> = (browser.shapes().into_iter())
        .map(|(_, _, rows)| rows)
        .collect();
    assert!(rows.iter().all(String::is_empty), "{rows:?}");
    browser.set_windowless(false);
    retry(&browser, &view, cx);
    assert_eq!(browser.shapes(), expected());
    fs::remove_dir_all(home).unwrap();
}
