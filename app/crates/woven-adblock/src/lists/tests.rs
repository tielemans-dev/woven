use super::*;
use std::collections::HashMap;
use std::fs::File;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "woven-ad-block-lists-{name}-{}",
        std::process::id()
    ));
    _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn list(rules: usize) -> String {
    let mut list = "[Adblock Plus 2.0]\n! Title: A list\n! Expires: 5 days\n\n".to_owned();
    for rule in 0..rules {
        list += &format!("||ads{rule}.example^\n");
    }
    list
}

fn dated(updated: &str, list: &str) -> String {
    format!("! Title: A list\n! Updated: {updated}\n{list}")
}

fn takes(downloaded: &str, last_good: Option<&str>) -> bool {
    judge(downloaded.as_bytes(), last_good) == Download::Taken
}

fn judged(downloaded: &str, last_good: &str) -> Download {
    judge(downloaded.as_bytes(), Some(last_good))
}

fn at(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> Option<i64> {
    Some(utc([year, month, day, hour, minute, second]).unwrap())
}

#[test]
fn counts_rules_not_comments_as_ublock_origin_reads_them() {
    assert_eq!(rules(&list(3)), 3);
    assert_eq!(rules("# a hosts file\n0.0.0.0 ads.example\r\n#\n  \n"), 1);
    assert_eq!(
        rules(
            "example.com##.ad\nexample.com#@#.ad\nexample.com#?#.ad:has(a)\n\
             example.com#$#.ad { display: none }\nexample.com#%#//scriptlet('x')\n"
        ),
        5,
        "cosmetic filters are rules, though they start with # where a site is left out"
    );
    assert_eq!(rules("!#if env_chromium\n||ads.example^\n!#endif"), 1);
}

#[test]
fn a_download_that_doesnt_read_as_a_list_is_refused() {
    let good = list(100);
    assert!(takes(&list(100), Some(&good)));
    assert!(takes(&list(100), None), "a list the browser has no copy of");
    assert!(
        !takes("<!doctype html><title>502 Bad Gateway</title>", Some(&good)),
        "a server's page about an error"
    );
    assert!(!takes("\n  <html><body>Moved</body></html>", None));
    assert!(!takes("", Some(&good)));
    assert!(!takes(&list(0), None), "a header with no rules");
    let mut not_text = list(100).into_bytes();
    not_text.extend(b"\xff\xfe");
    assert_eq!(judge(&not_text, Some(&good)), Download::Refused);
    assert!(!takes(&(list(100) + "\0"), Some(&good)), "not text");
}

#[test]
fn a_download_that_lost_more_than_half_the_last_good_rules_is_refused() {
    let good = list(100);
    assert!(takes(&list(120), Some(&good)), "rules added");
    assert!(
        takes(&list(90), Some(&good)),
        "rules taken out, as a list's authors do"
    );
    assert!(takes(&list(50), Some(&good)), "half kept");
    assert!(
        !takes(&list(49), Some(&good)),
        "more than half lost, as a download cut short"
    );
    assert!(!takes(&list(1), Some(&good)));
}

#[test]
fn reads_when_a_list_says_it_was_updated() {
    assert_eq!(
        updated(
            "! Title: Online Malicious URL Blocklist\n! Updated: 2026-11-19T00:10:18Z\n\
             ! Expires: 12 hours (update frequency)\n1.70.76.88\n"
        ),
        at(2026, 11, 19, 0, 10, 18),
        "URLhaus's"
    );
    assert_eq!(
        updated(
            "[Adblock Plus 2.0]\n! Version: 202611181215\n! Title: EasyList\n\
             ! Last modified: Wed, 18 Nov 2026 12:15:39 +0000\n||ads.example^\n"
        ),
        at(2026, 11, 18, 12, 15, 39),
        "EasyList's and uBlock Origin's"
    );
    assert_eq!(
        updated(
            "# Peter Lowe's list\n#\n# last updated:   Wed, 18 Nov 2026 10:50:36 GMT\n\
             127.0.0.1 ads.example\n"
        ),
        at(2026, 11, 18, 10, 50, 36),
        "a hosts file's"
    );
    assert_eq!(
        updated(&dated("2026-11-19", "||ads.example^\n")),
        at(2026, 11, 19, 0, 0, 0)
    );
    assert_eq!(updated(&list(3)), None, "a list that says no date");
    assert_eq!(
        updated("! Last modified: %timestamp%\n||ads.example^\n"),
        None,
        "a source copy whose date its build fills in"
    );
    assert_eq!(
        updated(&dated("2026-11-19T00:10:18+01:00", "||ads.example^\n")),
        None,
        "an offset this doesn't read"
    );
    assert_eq!(
        updated("||ads.example^\n! Updated: 2026-11-19T00:10:18Z\n"),
        None,
        "a comment after the first rule isn't the header"
    );
    assert_eq!(
        updated("! Last modified: Wed, 18 Nov 2026 13:15:39 +0100\n||ads.example^\n"),
        at(2026, 11, 18, 12, 15, 39),
        "a written date's offset"
    );
    assert_eq!(updated(&dated("2026-02-30", "||ads.example^\n")), None);
}

#[test]
fn a_download_older_than_the_copy_held_is_refused() {
    let held = dated("2026-11-19T00:10:18Z", &list(100));
    assert_eq!(
        judged(&dated("2026-10-14T00:10:05Z", &list(100)), &held),
        Download::Refused,
        "a mirror a month behind, with as many rules"
    );
    assert_eq!(
        judged(&dated("2026-11-19T00:10:17Z", &list(200)), &held),
        Download::Refused,
        "a second older"
    );
    assert_eq!(
        judged(&dated("2026-11-19T12:10:18Z", &list(100)), &held),
        Download::Taken,
        "a newer copy"
    );
    assert_eq!(
        judged(
            &dated("2026-10-14T00:10:05Z", &list(100)),
            &dated("2026-09-16T00:10:16Z", &list(100))
        ),
        Download::Taken,
        "the stale mirror's copy is newer than the one the browser came with"
    );
    assert_eq!(
        judged(&dated("2026-11-20T00:10:18Z", &list(49)), &held),
        Download::Refused,
        "a newer copy that lost more than half the rules is still cut short"
    );
    assert_eq!(
        judged(
            &format!(
                "! Last modified: Thu, 19 Nov 2026 12:15:39 +0000\n{}",
                list(100)
            ),
            &format!(
                "! Last modified: Wed, 18 Nov 2026 12:15:39 +0000\n{}",
                list(100)
            )
        ),
        Download::Taken,
        "EasyList's date reads as well as URLhaus's"
    );
    assert_eq!(
        judged(
            &format!(
                "! Last modified: Tue, 17 Nov 2026 12:15:39 +0000\n{}",
                list(100)
            ),
            &format!(
                "! Last modified: Wed, 18 Nov 2026 12:15:39 +0000\n{}",
                list(100)
            )
        ),
        Download::Refused
    );
}

#[test]
fn a_first_mirror_that_stopped_gives_the_next_its_turn_when_judged() {
    let held = dated("2026-10-14T00:10:05Z", &list(100));
    assert_eq!(
        judged(&dated("2026-10-14T00:10:05Z", &list(100)), &held),
        Download::NothingNew,
        "the first mirror, stopped at the held copy"
    );
    assert_eq!(
        judged(&dated("2026-11-19T00:10:18Z", &list(100)), &held),
        Download::Taken,
        "the second, current"
    );
    assert_eq!(
        judged(
            &format!(
                "! Last modified: Wed, 18 Nov 2026 12:15:39 +0000\n{}",
                list(101)
            ),
            &format!(
                "! Last modified: Wed, 18 Nov 2026 12:15:39 +0000\n{}",
                list(100)
            )
        ),
        Download::NothingNew,
        "EasyList's date, the same, though a mirror's copy differs"
    );
    assert_eq!(
        judged(&dated("2026-10-14T00:10:05Z", &list(49)), &held),
        Download::Refused,
        "half the rules lost is a fault, whatever the date: that check comes first"
    );
}

#[test]
fn a_list_with_nothing_new_at_any_address_is_no_fault() {
    let held = dated("2026-11-19T00:10:18Z", &list(100));
    for rules in [100, 100, 99, 100] {
        assert_eq!(
            judged(&dated("2026-11-19T00:10:18Z", &list(rules)), &held),
            Download::NothingNew
        );
    }
}

#[test]
fn a_copy_that_says_no_date_is_judged_by_its_rules_alone() {
    let held = dated("2026-11-19T00:10:18Z", &list(100));
    assert_eq!(
        judged(&list(100), &held),
        Download::Taken,
        "a download that says no date"
    );
    assert_eq!(judged(&list(49), &held), Download::Refused);
    assert_eq!(
        judged(&dated("2026-10-14T00:10:05Z", &list(100)), &list(100)),
        Download::Taken,
        "a held copy that says no date"
    );
    assert_eq!(
        judged(&dated("not a date", &list(100)), &held),
        Download::Taken,
        "a date that doesn't read"
    );
    assert_eq!(
        judged(&list(100), &list(100)),
        Download::Taken,
        "neither says a date, so nothing tells a copy as new from a newer one"
    );
}

#[test]
fn a_first_download_is_taken_whatever_its_date() {
    assert!(takes(&dated("2026-10-13T00:10:05Z", &list(100)), None));
    assert!(takes(&dated("2026-11-19T00:10:18Z", &list(1)), None));
    assert!(
        !takes(&dated("2026-11-19T00:10:18Z", &list(0)), None),
        "no rules"
    );
    assert!(!takes("<!doctype html><title>404</title>", None));
}

#[test]
fn a_page_looks_at_the_lists_an_hour_after_the_last_look() {
    let launch = Instant::now();
    let later = |seconds: u64| launch + Duration::from_secs(seconds);
    assert!(
        !page_looks(None, later(86_400)),
        "launch's look, 37 s in, comes first"
    );
    assert!(!page_looks(Some(launch), later(59 * 60)));
    assert!(page_looks(Some(launch), later(60 * 60)));
    assert!(
        page_looks(Some(launch), later(8 * 86_400)),
        "a browser left idle a week looks with its next page, not on a timer"
    );
}

const KEY: &str = "urlhaus-1";
const FIRST: &str = "https://first.example/list.txt";
const SECOND: &str = "https://second.example/list.txt";
const THIRD: &str = "https://third.example/list.txt";

fn hundred(updated: &str, extra: &str) -> String {
    dated(
        updated,
        &(0..100)
            .map(|rule| format!("||ads{rule}.example^\n"))
            .collect::<String>(),
    ) + extra
}

#[derive(Default)]
struct Mirrors {
    answers: HashMap<&'static str, String>,
    asked: Vec<String>,
}

impl Fetch for Mirrors {
    fn fetch(&mut self, address: &str) -> Option<Vec<u8>> {
        self.asked.push(address.to_owned());
        self.answers
            .get(address)
            .map(|text| text.clone().into_bytes())
    }
}

struct Updates {
    downloaded: PathBuf,
    shipped: PathBuf,
    mirrors: Mirrors,
}

impl Updates {
    fn new(name: &str) -> Updates {
        let root = folder(name);
        Updates {
            downloaded: root.join(DOWNLOADED),
            shipped: root.join("shipped"),
            mirrors: Mirrors::default(),
        }
    }

    fn hold_shipped(&self, text: &str) -> PathBuf {
        let file = self.shipped.join("urlhaus-filter-online.txt");
        fs::create_dir_all(&self.shipped).unwrap();
        fs::write(&file, text).unwrap();
        file
    }

    fn hold_downloaded(&self, text: &str) -> PathBuf {
        let file = downloaded_file(&self.downloaded, KEY);
        fs::create_dir_all(&self.downloaded).unwrap();
        fs::write(&file, text).unwrap();
        let then = SystemTime::now() - Duration::from_secs(2 * 86_400);
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(then)
            .unwrap();
        file
    }

    fn answer(&mut self, address: &'static str, text: String) {
        self.mirrors.answers.insert(address, text);
    }

    fn update(&mut self, held: &Path) -> Outcome {
        self.mirrors.asked.clear();
        let lists = vec![Current {
            key: KEY.into(),
            addresses: vec![FIRST.into(), SECOND.into(), THIRD.into()],
            update_after: Duration::from_secs(86_400),
            last_good: Some(held.to_owned()),
        }];
        let due = due(lists, &self.downloaded, SystemTime::now());
        update(due, &self.downloaded, &mut self.mirrors)
    }

    fn downloaded_copy(&self) -> String {
        fs::read_to_string(downloaded_file(&self.downloaded, KEY)).unwrap()
    }
}

#[test]
fn a_first_mirror_that_stopped_gives_the_next_its_turn() {
    let mut updates = Updates::new("next-turn");
    let held = updates.hold_downloaded(&hundred("2026-10-14T00:10:05Z", ""));
    updates.answer(FIRST, hundred("2026-10-14T00:10:05Z", ""));
    updates.answer(SECOND, hundred("2026-11-19T00:10:18Z", ""));
    updates.answer(THIRD, hundred("2026-11-19T00:10:18Z", ""));
    let outcome = updates.update(&held);
    assert_eq!(outcome.updated, [KEY]);
    assert_eq!(outcome.refused, 0);
    assert_eq!(updates.mirrors.asked, [FIRST, SECOND]);
    assert_eq!(
        updates.downloaded_copy(),
        hundred("2026-11-19T00:10:18Z", "")
    );
}

#[test]
fn nothing_new_at_any_address_keeps_the_held_copy_quietly() {
    let mut updates = Updates::new("held-quietly");
    let copy = hundred("2026-11-19T00:10:18Z", "||held.example^\n");
    let held = updates.hold_downloaded(&copy);
    for address in [FIRST, SECOND, THIRD] {
        updates.answer(address, hundred("2026-11-19T00:10:18Z", ""));
    }
    let outcome = updates.update(&held);
    assert_eq!(
        outcome,
        Outcome::default(),
        "nothing for the ad blocker to read again"
    );
    assert_eq!(updates.mirrors.asked, [FIRST, SECOND, THIRD]);
    assert_eq!(
        updates.downloaded_copy(),
        copy,
        "the held copy's own text, not a mirror's"
    );
    assert_eq!(updates.update(&held), Outcome::default());
    assert!(
        updates.mirrors.asked.is_empty(),
        "due again only once its update_after has passed"
    );
}

#[test]
fn a_shipped_copy_as_new_as_every_address_isnt_due_again() {
    let mut updates = Updates::new("shipped-current");
    let copy = hundred("2026-11-19T00:10:18Z", "||shipped.example^\n");
    let held = updates.hold_shipped(&copy);
    for address in [FIRST, SECOND, THIRD] {
        updates.answer(address, hundred("2026-11-19T00:10:18Z", ""));
    }
    assert_eq!(updates.update(&held), Outcome::default());
    assert_eq!(updates.mirrors.asked, [FIRST, SECOND, THIRD]);
    assert_eq!(updates.downloaded_copy(), copy);
    assert_eq!(updates.update(&held), Outcome::default());
    assert!(updates.mirrors.asked.is_empty());
}

#[test]
fn a_first_address_older_than_the_held_copy_is_refused() {
    let mut updates = Updates::new("older-refused");
    let held = updates.hold_downloaded(&hundred("2026-11-18T00:10:18Z", ""));
    updates.answer(FIRST, hundred("2026-10-14T00:10:05Z", ""));
    updates.answer(SECOND, hundred("2026-11-19T00:10:18Z", ""));
    updates.answer(THIRD, hundred("2026-11-19T00:10:18Z", ""));
    let outcome = updates.update(&held);
    assert_eq!(outcome.updated, [KEY]);
    assert_eq!(outcome.refused, 1);
    assert_eq!(updates.mirrors.asked, [FIRST, SECOND]);
    assert_eq!(
        updates.downloaded_copy(),
        hundred("2026-11-19T00:10:18Z", "")
    );
}

#[test]
fn an_address_that_answers_nothing_gives_the_next_its_turn() {
    let mut updates = Updates::new("no-answer");
    let held = updates.hold_downloaded(&hundred("2026-11-18T00:10:18Z", ""));
    updates.answer(SECOND, hundred("2026-11-19T00:10:18Z", ""));
    assert_eq!(updates.update(&held).updated, [KEY]);
    assert_eq!(updates.mirrors.asked, [FIRST, SECOND]);
}

#[test]
fn a_list_with_no_copy_is_long_out_of_date_and_due() {
    let updates = Updates::new("out-of-date");
    let current = |key: &str| Current {
        key: key.into(),
        addresses: vec![FIRST.into()],
        update_after: Duration::from_secs(86_400),
        last_good: None,
    };
    let now = SystemTime::now();
    assert!(long_out_of_date(&[current(KEY)], &updates.downloaded, now));
    updates.hold_downloaded(&list(3));
    assert!(!long_out_of_date(&[current(KEY)], &updates.downloaded, now));
    assert_eq!(due(vec![current(KEY)], &updates.downloaded, now).len(), 1);
    let later = now + Duration::from_secs(86_400);
    assert!(long_out_of_date(
        &[current(KEY)],
        &updates.downloaded,
        later
    ));
    let fresh = now - Duration::from_secs(86_400);
    assert!(due(vec![current(KEY)], &updates.downloaded, fresh).is_empty());
}

const ASSETS: &str = r#"{
    "assets.json": {"content": "internal", "contentURL": "assets/assets.json"},
    "ublock-filters": {
        "content": "filters", "group": "default", "title": "uBlock filters – Ads",
        "contentURL": ["https://ublockorigin.github.io/uAssets/filters/filters.min.txt",
                       "assets/ublock/filters.min.txt"],
        "cdnURLs": ["https://cdn.example/filters.min.txt", "http://plain.example/f.txt"],
        "updateAfter": 1.5
    },
    "easylist": {
        "content": "filters", "group": "ads", "title": "EasyList",
        "contentURL": "https://easylist.to/easylist/easylist.txt"
    },
    "fanboy-cookiemonster": {
        "content": "filters", "group": "annoyances", "title": "EasyList – Cookie Notices",
        "off": true, "contentURL": "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt"
    },
    "ublock-cookies-easylist": {
        "content": "filters", "group": "annoyances", "title": "uBlock filters – Cookie Notices",
        "off": true, "contentURL": "https://ublockorigin.github.io/uAssets/filters/cookies.txt"
    },
    "adguard-generic": {
        "content": "filters", "group": "ads", "title": "AdGuard – Ads", "off": true,
        "contentURL": "https://filters.adtidy.org/extension/ublock/filters/2.txt"
    },
    "nowhere": {"content": "filters", "group": "elsewhere", "title": "Somewhere else"},
    "untitled": {"content": "filters", "group": "ads"}
}"#;

fn lists_in(name: &str) -> Lists {
    let root = folder(name);
    let folder = root.join("ublock");
    fs::create_dir_all(folder.join("assets/ublock")).unwrap();
    fs::write(folder.join("assets/ublock/filters.min.txt"), list(3)).unwrap();
    let downloaded = root.join(DOWNLOADED);
    fs::create_dir_all(&downloaded).unwrap();
    fs::write(downloaded_file(&downloaded, "easylist"), list(3)).unwrap();
    Lists {
        listed: catalog(ASSETS, &folder, &downloaded),
        folder,
        downloaded,
        ..Lists::default()
    }
}

fn extension(lists: &Lists) -> Value {
    serde_json::from_str(&lists.extension()).unwrap()
}

fn keys(rows: &[Row]) -> Vec<(&str, bool)> {
    rows.iter().map(|row| (row.key.as_str(), row.on)).collect()
}

#[test]
fn the_catalog_is_ublock_origins_filter_lists_by_group_then_title() {
    let lists = lists_in("catalog");
    assert_eq!(
        keys(&lists.rows()),
        [
            ("ublock-filters", true),
            ("adguard-generic", false),
            ("easylist", true),
            ("fanboy-cookiemonster", true),
            ("ublock-cookies-easylist", true),
        ],
        "lists in a group the browser doesn't show, or with no title, are left out"
    );
    let filters = &lists.listed[0];
    assert_eq!(
        filters.addresses,
        [
            "https://cdn.example/filters.min.txt",
            "https://ublockorigin.github.io/uAssets/filters/filters.min.txt"
        ],
        "mirrors first, then the authors' own address, https alone"
    );
    assert_eq!(
        filters.file.as_deref(),
        Some(lists.folder.join("assets/ublock/filters.min.txt").as_path()),
        "the copy the browser came with"
    );
    assert_eq!(filters.update_after, Duration::from_secs(36 * 60 * 60));
    let easylist = &lists.listed[2];
    assert_eq!(
        easylist.file.as_deref(),
        Some(downloaded_file(&lists.downloaded, "easylist").as_path()),
        "a downloaded copy goes ahead of one the browser came with"
    );
    assert_eq!(easylist.update_after, UPDATE_AFTER);
    assert_eq!(lists.listed[1].file, None, "no copy yet");
    assert!(catalog("not json", &lists.folder, &lists.downloaded).is_empty());
}

#[test]
fn the_engine_reads_the_lists_turned_on_that_have_a_copy() {
    let mut lists = lists_in("setup");
    lists.switch_filters = Some("||switched.example^".into());
    let setup = lists.setup().unwrap();
    assert_eq!(
        setup.lists,
        [
            lists.folder.join("assets/ublock/filters.min.txt"),
            downloaded_file(&lists.downloaded, "easylist"),
        ]
    );
    assert_eq!(setup.folder, lists.folder);
    assert_eq!(setup.filters, "||switched.example^");
    assert_eq!(Lists::default().setup(), None, "no catalog, no engine");
    let current: Vec<String> = (lists.to_keep_current().into_iter())
        .map(|list| list.key)
        .collect();
    assert_eq!(
        current,
        [
            "ublock-filters",
            "easylist",
            "fanboy-cookiemonster",
            "ublock-cookies-easylist"
        ],
        "every list turned on is kept current, with or without a copy yet"
    );
    lists.took(&["adguard-generic".into()]);
    assert_eq!(
        lists.listed[1].file,
        Some(downloaded_file(&lists.downloaded, "adguard-generic"))
    );
}

#[test]
fn a_list_set_to_its_default_leaves_no_choice_behind() {
    let mut lists = lists_in("set");
    assert!(lists.set("adguard-generic", true));
    assert_eq!(lists.choices.lists.get("adguard-generic"), Some(&true));
    assert!(lists.set("adguard-generic", false));
    assert!(lists.choices.lists.is_empty());
    assert!(lists.set("easylist", false));
    assert!(!lists.rows()[2].on);
    assert!(!lists.set("nowhere", true), "a list not in the catalog");
}

#[test]
fn hiding_cookie_notices_turns_only_the_cookie_lists_on_and_off() {
    for key in COOKIE_NOTICE_LISTS {
        assert!(on_by_default(key, false, true), "{key}");
        assert!(!on_by_default(key, false, false), "{key}");
        assert!(!on_by_default(key, true, false), "{key}");
    }
    assert!(on_by_default("easylist", true, false));
    assert!(!on_by_default("easylist-annoyances", false, true));
    assert!(!COOKIE_NOTICE_LISTS.contains(&"ublock-cookies-adguard"));
    assert!(!COOKIE_NOTICE_LISTS.contains(&"adguard-cookies"));

    let mut lists = lists_in("cookies");
    assert!(lists.cookie_notices_hidden(), "on by default");
    assert!(lists.set("fanboy-cookiemonster", false));
    assert!(lists.set("easylist", false));
    lists.set_cookie_notices_hidden(false);
    assert_eq!(
        keys(&lists.rows())[3..],
        [
            ("fanboy-cookiemonster", false),
            ("ublock-cookies-easylist", false)
        ]
    );
    assert_eq!(
        lists.choices.lists,
        BTreeMap::from([("easylist".to_owned(), false)]),
        "the switch forgets a choice for either cookie list and keeps the rest"
    );
    lists.set_cookie_notices_hidden(true);
    assert!(lists.rows()[3].on && lists.rows()[4].on);
    assert!(lists.set("ublock-cookies-easylist", true));
    assert!(!lists.choices.lists.contains_key("ublock-cookies-easylist"));
}

#[test]
fn an_administrators_lists_and_filters_lock_the_users() {
    let mut lists = lists_in("admin");
    lists.choices.filters = Some("||mine.example^".into());
    lists.admin = Admin::read(
        r#"{"filterLists": ["adguard-generic", 3], "filters": ["||a.example^", "||b.example^"]}"#,
    );
    assert!(lists.locked() && lists.filters_locked());
    assert_eq!(
        keys(&lists.rows())
            .into_iter()
            .filter(|(_, on)| *on)
            .collect::<Vec<_>>(),
        [("adguard-generic", true)]
    );
    assert!(!lists.set("easylist", false));
    assert_eq!(lists.filters(), "||a.example^\n||b.example^");
    assert!(!lists.set_filters("||other.example^"));
    assert!(!lists.wants_carry());
    assert_eq!(
        extension(&lists),
        json!({
            "filters": "||mine.example^",
            "off": ["adguard-generic"],
            "on": [
                "user-filters",
                "ublock-filters",
                "easylist",
                "fanboy-cookiemonster",
                "ublock-cookies-easylist"
            ]
        }),
        "uBlock Origin reads the administrator's choice itself"
    );
    assert_eq!(
        Admin::read(r#"{"filterLists": []}"#),
        Admin::default(),
        "an empty list of lists locks nothing"
    );
    assert_eq!(Admin::read(""), Admin::default());
}

#[test]
fn my_filters_come_from_the_choices_then_the_switch() {
    let mut lists = Lists::default();
    assert_eq!(lists.filters(), "");
    assert!(lists.wants_carry());
    lists.switch_filters = switch_filters(
        [
            "--ad-block-filters=old",
            "--ad-block-filters= ||a.example^ \n\n||b.example^\r\n",
        ]
        .into_iter(),
    );
    assert_eq!(lists.filters(), "||a.example^\n||b.example^");
    assert!(!lists.wants_carry());
    assert!(lists.set_filters("  ||mine.example^\n"));
    assert_eq!(lists.filters(), "||mine.example^");
    assert_eq!(switch_filters(["--other"].into_iter()), None);
    assert_eq!(extension(&lists), json!({"filters": "||mine.example^"}));
}

#[test]
fn ublock_origins_own_filters_are_carried_once() {
    let mut lists = Lists::default();
    assert!(lists.carry("||carried.example^"));
    assert_eq!(lists.filters(), "||carried.example^");
    assert!(!lists.carry("||again.example^"));
    let mut none = Lists::default();
    assert!(none.carry(""));
    assert_eq!(none.choices.filters.as_deref(), Some(""));
    assert!(!none.wants_carry(), "an empty carry is still a carry");
}

#[test]
fn choices_are_kept_beside_the_lists_and_carried_from_spaces_once() {
    let root = folder("choices");
    let (choices, spaces) = (root.join(CHOICES), root.join("Spaces.json"));
    assert_eq!(
        Choices::read(&choices, &spaces),
        (Choices::default(), true),
        "a new profile"
    );
    fs::write(
        &spaces,
        r#"{"settings": {"ad_blocking": true, "ad_block_lists": {"easylist": false, "x": 3},
            "ad_block_filters": "||spaces.example^", "cookie_notices_hidden": false}}"#,
    )
    .unwrap();
    let (carried, fresh) = Choices::read(&choices, &spaces);
    assert!(fresh);
    assert_eq!(
        carried,
        Choices {
            lists: BTreeMap::from([("easylist".to_owned(), false)]),
            filters: Some("||spaces.example^".into()),
            cookie_notices_hidden: false,
        }
    );
    carried.keep(&choices).unwrap();
    fs::write(&spaces, "{}").unwrap();
    assert_eq!(Choices::read(&choices, &spaces), (carried, false));
    let none = Choices::default();
    none.keep(&choices).unwrap();
    assert_eq!(Choices::read(&choices, &spaces), (none, false));
    assert!(!root.join("Choices.json.part").exists());
}
