use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

#[derive(Default)]
struct Fake {
    lists: RefCell<Vec<List>>,
    lists_locked: bool,
    filters: RefCell<String>,
    filters_locked: bool,
    off: RefCell<HashMap<u64, Vec<String>>>,
    ignores_writes: Cell<u32>,
    writes: Cell<u32>,
}

impl Fake {
    fn with_lists(lists: &[(&str, bool)]) -> Self {
        let fake = Fake::default();
        *fake.lists.borrow_mut() = (lists.iter())
            .map(|(key, on)| List {
                key: (*key).to_owned(),
                group: "ads".to_owned(),
                title: format!("Title of {key}"),
                on: *on,
            })
            .collect();
        fake
    }

    fn ignored(&self) -> bool {
        self.writes.set(self.writes.get() + 1);
        match self.ignores_writes.get() {
            0 => false,
            left => {
                self.ignores_writes.set(left - 1);
                true
            }
        }
    }
}

impl Core for Fake {
    fn lists(&self) -> String {
        (self.lists.borrow().iter())
            .map(|list| {
                format!(
                    "{}\t{}\t{}\t{}",
                    list.key,
                    list.group,
                    u8::from(list.on),
                    list.title
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn lists_locked(&self) -> bool {
        self.lists_locked
    }
    fn set_list(&self, key: &str, on: bool) {
        if self.ignored() || self.lists_locked {
            return;
        }
        if let Some(list) = self
            .lists
            .borrow_mut()
            .iter_mut()
            .find(|list| list.key == key)
        {
            list.on = on;
        }
    }
    fn filters(&self) -> String {
        self.filters.borrow().clone()
    }
    fn filters_locked(&self) -> bool {
        self.filters_locked
    }
    fn set_filters(&self, filters: &str) {
        if !self.ignored() && !self.filters_locked {
            *self.filters.borrow_mut() = filters.trim().to_owned();
        }
    }
    fn off_sites(&self, profile: u64) -> String {
        self.off
            .borrow()
            .get(&profile)
            .map(|sites| sites.join("\n"))
            .unwrap_or_default()
    }
    fn turn_on_site(&self, profile: u64, site: &str) {
        if self.ignored() {
            return;
        }
        if let Some(sites) = self.off.borrow_mut().get_mut(&profile) {
            sites.retain(|kept| kept != site);
        }
    }
}

fn on(fake: &Fake, key: &str) -> bool {
    parse_lists(&fake.lists())
        .into_iter()
        .any(|list| list.key == key && list.on)
}

#[test]
fn blocker_reads_the_core_list_lines() {
    let lists = parse_lists(
        "ublock-filters\tdefault\t1\tuBlock filters – Ads\nbad\tads\tyes\tSkipped\n\nkey-only\tads\t0\t \n\tads\t1\tNo key",
    );
    assert_eq!(
        lists,
        [
            List {
                key: "ublock-filters".into(),
                group: "default".into(),
                title: "uBlock filters – Ads".into(),
                on: true
            },
            List {
                key: "key-only".into(),
                group: "ads".into(),
                title: "key-only".into(),
                on: false
            },
        ]
    );
    assert_eq!(group_name("annoyances"), "Annoyances");
    assert_eq!(group_name(""), "Other");
}

#[test]
fn blocker_list_switch_turns_on_and_off() {
    let fake = Fake::with_lists(&[("test-list", false)]);
    assert_eq!(set_list(&fake, "test-list", true), Ok(false));
    assert!(on(&fake, "test-list"));
    assert_eq!(set_list(&fake, "test-list", true), Err(Refusal::Unchanged));
    assert_eq!(set_list(&fake, "test-list", false), Ok(true));
    assert!(!on(&fake, "test-list"));
    assert_eq!(set_list(&fake, "missing", true), Err(Refusal::Unknown));
}

#[test]
fn blocker_list_switch_refuses_managed_lists_without_writing() {
    let mut fake = Fake::with_lists(&[("test-list", false)]);
    fake.lists_locked = true;
    assert_eq!(set_list(&fake, "test-list", true), Err(Refusal::Locked));
    assert_eq!(fake.writes.get(), 0);
}

#[test]
fn blocker_list_switch_puts_back_a_change_the_core_did_not_keep() {
    let fake = Fake::with_lists(&[("test-list", false)]);
    fake.ignores_writes.set(1);
    assert_eq!(set_list(&fake, "test-list", true), Err(Refusal::NotKept));
    assert_eq!(fake.writes.get(), 2, "the change and the put-back");
    assert!(!on(&fake, "test-list"));
}

#[test]
fn blocker_saves_readable_filters_and_returns_the_previous_ones() {
    let fake = Fake::default();
    *fake.filters.borrow_mut() = "||old.example^".into();
    let typed = "  ||ads.example^   \n! a note\n\nnews.example##.banner\nexample.org\n";
    assert_eq!(save_filters(&fake, typed), Ok("||old.example^".into()));
    assert_eq!(
        fake.filters(),
        "||ads.example^\n! a note\n\nnews.example##.banner\nexample.org"
    );
    assert_eq!(save_filters(&fake, typed), Err(Refusal::Unchanged));
}

#[test]
fn blocker_refuses_unreadable_filters_and_keeps_the_old_ones() {
    let fake = Fake::default();
    *fake.filters.borrow_mut() = "||old.example^".into();
    let typed = "||ads.example^\n||bad.example^$not-an-option\nexample.com$$script[src]";
    let Err(Refusal::Unsupported(lines)) = save_filters(&fake, typed) else {
        panic!("unreadable lines were saved");
    };
    assert_eq!(
        lines.iter().map(|line| line.line).collect::<Vec<_>>(),
        [2, 3]
    );
    assert_eq!(lines[0].text, "||bad.example^$not-an-option");
    assert!(!lines[0].why.is_empty());
    assert_eq!(fake.filters(), "||old.example^");
    assert_eq!(fake.writes.get(), 0);
}

#[test]
fn blocker_filters_put_back_when_the_core_drops_the_save() {
    let fake = Fake::default();
    *fake.filters.borrow_mut() = "||old.example^".into();
    fake.ignores_writes.set(1);
    assert_eq!(save_filters(&fake, "||new.example^"), Err(Refusal::NotKept));
    assert_eq!(fake.filters(), "||old.example^");
    let mut locked = Fake::default();
    locked.filters_locked = true;
    assert_eq!(
        save_filters(&locked, "||new.example^"),
        Err(Refusal::Locked)
    );
    assert_eq!(put_filters(&locked, "x", ""), Err(Refusal::Locked));
}

#[test]
fn blocker_undo_restores_filters_exactly() {
    let fake = Fake::default();
    *fake.filters.borrow_mut() = "||old.example^".into();
    let previous = save_filters(&fake, "||new.example^").unwrap();
    assert_eq!(put_filters(&fake, &previous, &fake.filters()), Ok(()));
    assert_eq!(fake.filters(), "||old.example^");
}

#[test]
fn blocker_knows_which_lines_a_save_removed() {
    assert_eq!(tidy("  a  \n b \n\n"), "a\n b");
    assert_eq!(
        gone_lines("site.example##.ad\n||x^\n\n", "||x^\nnew.example##.ad"),
        ["site.example##.ad"]
    );
}

#[test]
fn blocker_unsupported_lines_skip_comments_and_count_from_one() {
    let found = ad_block::unsupported(
        "! comment\n# also a comment\n[Adblock Plus 2.0]\n\n@@||ok.example^\nok.example\n||x^$bogus-option",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 7);
}

#[test]
fn blocker_lists_and_restores_site_exceptions_per_profile() {
    let fake = Fake::default();
    fake.off
        .borrow_mut()
        .insert(1, vec!["news.example".into(), "video.example".into()]);
    fake.off.borrow_mut().insert(2, vec!["news.example".into()]);
    let profiles = [
        (1, "Personal".to_owned()),
        (2, "Work".to_owned()),
        (3, "Empty".to_owned()),
    ];
    let found = exceptions(&fake, &profiles);
    assert_eq!(found.len(), 3);
    assert_eq!(found[2].profile_name, "Work");
    assert_eq!(restore_site(&fake, &found[0]), Ok(()));
    assert_eq!(fake.off_sites(1), "video.example");
    assert_eq!(
        fake.off_sites(2),
        "news.example",
        "other profiles keep their own exception"
    );
    assert_eq!(restore_site(&fake, &found[0]), Err(Refusal::Unchanged));
    fake.ignores_writes.set(1);
    assert_eq!(restore_site(&fake, &found[1]), Err(Refusal::NotKept));
}

fn scratch(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "{}-blocker-{name}-{}-{nanos}",
        crate::product::PRODUCT,
        std::process::id()
    ))
}

#[test]
fn blocker_cache_reset_removes_only_compiled_engines() {
    let cache = scratch("cache");
    std::fs::create_dir_all(cache.join("Lists")).unwrap();
    for file in [
        "engine-a644c5fcb8245e7d-3f9b6ed46e6dcae8.dat",
        "engine-1000000000000000-3000000000000000.dat.part",
        "engine-1-2.dat",
        "engine-backup.dat",
        "notes.txt",
        "engine-readme.txt",
        "Lists/test-list.txt",
    ] {
        std::fs::write(cache.join(file), "synthetic").unwrap();
    }
    std::fs::create_dir_all(cache.join("engine-folder.dat")).unwrap();
    assert_eq!(clear_engine_cache(&cache).unwrap(), 2);
    let mut left: Vec<String> = (std::fs::read_dir(&cache).unwrap().flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "Lists",
            "engine-1-2.dat",
            "engine-backup.dat",
            "engine-folder.dat",
            "engine-readme.txt",
            "notes.txt"
        ]
    );
    assert!(cache.join("Lists/test-list.txt").exists());
    assert_eq!(clear_engine_cache(&cache).unwrap(), 0);
    std::fs::remove_dir_all(&cache).unwrap();
    assert_eq!(
        clear_engine_cache(&cache).unwrap(),
        0,
        "a missing cache is already clear"
    );
}

#[test]
fn blocker_shows_list_update_state_from_the_running_engine() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10 * 86_400);
    let list = |on| List {
        key: "test-list".into(),
        group: "ads".into(),
        title: "Test".into(),
        on,
    };
    let cache = PathBuf::from("/synthetic/Ad Blocking");
    let loaded = Running {
        lists: vec![downloaded(&cache, "test-list")],
        cache: Some(cache.clone()),
    };
    let unloaded = Running {
        lists: Vec::new(),
        cache: Some(cache.clone()),
    };
    let day_ago = Some(now - Duration::from_secs(86_400));
    assert_eq!(list_state(&list(false), Some(&loaded), day_ago, now), "Off");
    assert_eq!(list_state(&list(true), None, None, now), "On");
    assert_eq!(
        list_state(&list(true), Some(&loaded), day_ago, now),
        "On · update downloaded yesterday"
    );
    assert_eq!(
        list_state(&list(true), Some(&unloaded), day_ago, now),
        "On · update downloaded yesterday, not loaded yet"
    );
    assert_eq!(
        list_state(&list(true), Some(&unloaded), None, now),
        "On · no update downloaded yet"
    );
    assert_eq!(age(now, now), "today");
    assert_eq!(age(now + Duration::from_secs(60), now), "today");
    assert_eq!(
        age(now - Duration::from_secs(3 * 86_400), now),
        "3 days ago"
    );
}

#[test]
fn blocker_tests_a_network_rule_on_its_own() {
    let test = |rule, address, kind| test_rule(rule, address, "https://news.example/", kind);
    assert_eq!(
        test("||ads.example^", "https://ads.example/a.js", Kind::Script),
        Ok(Tested::Blocks)
    );
    assert_eq!(
        test("||ads.example^", "https://cdn.example/a.js", Kind::Script),
        Ok(Tested::Allows)
    );
    assert_eq!(
        test(
            "||ads.example^$image",
            "https://ads.example/a.js",
            Kind::Script
        ),
        Ok(Tested::Allows)
    );
    assert_eq!(
        test(
            "||ads.example^$image",
            "https://ads.example/a.png",
            Kind::Image
        ),
        Ok(Tested::Blocks)
    );
    assert_eq!(
        test("ads.example", "https://ads.example/", Kind::Xhr),
        Ok(Tested::Blocks)
    );
}

#[test]
fn blocker_tests_an_element_rule_on_a_page() {
    assert_eq!(
        test_rule(
            "news.example##.banner",
            "https://news.example/story",
            "",
            Kind::Document
        ),
        Ok(Tested::Hides(vec![".banner".into()]))
    );
    assert_eq!(
        test_rule(
            "news.example##.banner",
            "https://other.example/",
            "",
            Kind::Document
        ),
        Ok(Tested::HidesNothing)
    );
}

#[test]
fn blocker_rule_test_refuses_what_it_cannot_test() {
    let page = "https://news.example/";
    assert_eq!(
        test_rule("  \n ", page, "", Kind::Script),
        Err(TestRefusal::NoRule)
    );
    assert_eq!(
        test_rule("||a^\n||b^", page, "", Kind::Script),
        Err(TestRefusal::OneRule)
    );
    assert_eq!(
        test_rule("! note", page, "", Kind::Script),
        Err(TestRefusal::Comment)
    );
    assert_eq!(
        test_rule("||a^", "ads.example/a.js", "", Kind::Script),
        Err(TestRefusal::Address)
    );
    assert_eq!(
        test_rule("||a^", "file:///etc/hosts", "", Kind::Script),
        Err(TestRefusal::Address)
    );
    assert_eq!(
        test_rule("||a^", page, "news", Kind::Script),
        Err(TestRefusal::Page)
    );
    assert!(matches!(
        test_rule("||a^$not-an-option", page, "", Kind::Script),
        Err(TestRefusal::Unsupported(_))
    ));
}

#[test]
fn blocker_room_is_a_privacy_subroom() {
    use woven_ui::settings::SettingsRoom;
    assert_eq!(
        SettingsRoom::Blocker.parent(),
        Some(SettingsRoom::PrivacyPasswords)
    );
    assert_eq!(
        SettingsRoom::from_slug("content-blocker"),
        Some(SettingsRoom::Blocker)
    );
    assert_eq!(SettingsRoom::Blocker.category(), None);
}
