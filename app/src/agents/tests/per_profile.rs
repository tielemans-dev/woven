use super::*;
use crate::agents::tier::Why;

const SHOP: &str = "https://shop.example/cart";
const BANK: &str = "https://netbank.faster.example/overview";

fn two(cx: &mut TestAppContext) -> (Entity<Agents>, Rc<Made>) {
    let (agents, browser, _) = connected(cx);
    browser
        .profile_list
        .borrow_mut()
        .extend([(1, "Default", "Work"), (2, "Profile 2", "Home")]);
    browser.profiles.borrow_mut().push((4, "Profile 2"));
    browser.tabs.borrow_mut().extend([
        (130, 1, "Shop", SHOP),
        (140, 4, "Shop", SHOP),
        (150, 4, "Else", "https://else.example/"),
    ]);
    (agents, browser)
}

fn fenced(agents: &Entity<Agents>, profile: &str, cx: &mut TestAppContext) -> Vec<String> {
    agents.read_with(cx, |agents, _| agents.fenced(profile).to_vec())
}

fn marked(agents: &Entity<Agents>, profile: &str, cx: &mut TestAppContext) -> Vec<String> {
    agents.read_with(cx, |agents, _| agents.sensitive_sites(profile))
}

fn checks(
    agents: &Entity<Agents>,
    tab: u64,
    cx: &mut TestAppContext,
) -> (Option<bool>, Option<bool>) {
    agents.read_with(cx, |agents, cx| {
        (agents.tab_fenced(tab, cx), agents.tab_sensitive(tab, cx))
    })
}

fn goes(agents: &Entity<Agents>, browser: &Made, tab: u64, url: &str, cx: &mut TestAppContext) {
    let url: &'static str = Box::leak(url.to_string().into_boxed_str());
    for each in (browser.tabs.borrow_mut().iter_mut()).filter(|each| each.0 == tab) {
        each.3 = url;
    }
    agents.update(cx, |agents, cx| agents.sensitive_at(tab, url, cx));
}

fn open(
    agents: &Entity<Agents>,
    url: &str,
    profile: Option<&str>,
    cx: &mut TestAppContext,
) -> mpsc::Receiver<ToolResult> {
    let mut arguments = json!({ "url": url });
    if let Some(profile) = profile {
        arguments["profile"] = json!(profile);
    }
    call(agents, "claude-code", "open_tab", arguments, cx)
}

fn scratch(cx: &mut TestAppContext) -> (std::path::PathBuf, std::path::PathBuf) {
    let _ = cx;
    let dir = std::env::temp_dir().join(format!("agents-test-{}", random_token()));
    std::fs::create_dir_all(&dir).unwrap();
    (dir.join("Agents"), dir)
}

#[gpui::test]
fn each_check_in_site_controls_sets_the_sites_profile_list_and_settings_removes_it(
    cx: &mut TestAppContext,
) {
    let (agents, _browser) = two(cx);
    assert_eq!(checks(&agents, 130, cx), (Some(false), Some(false)));

    agents.update(cx, |agents, cx| agents.fence_tab(130, true, cx));
    assert_eq!(checks(&agents, 130, cx), (Some(true), Some(false)));
    assert_eq!(fenced(&agents, "Default", cx), ["shop.example"]);
    assert!(marked(&agents, "Default", cx).is_empty());

    agents.update(cx, |agents, cx| agents.mark_tab_sensitive(130, true, cx));
    assert_eq!(checks(&agents, 130, cx), (Some(true), Some(true)));
    assert_eq!(marked(&agents, "Default", cx), ["shop.example"]);

    agents.update(cx, |agents, cx| agents.fence_tab(130, false, cx));
    assert_eq!(checks(&agents, 130, cx), (Some(false), Some(true)));
    assert!(fenced(&agents, "Default", cx).is_empty());
    agents.update(cx, |agents, cx| agents.mark_tab_sensitive(130, false, cx));
    assert_eq!(checks(&agents, 130, cx), (Some(false), Some(false)));
    assert!(marked(&agents, "Default", cx).is_empty());

    agents.update(cx, |agents, cx| {
        agents.fence_tab(130, true, cx);
        agents.mark_tab_sensitive(130, true, cx);
    });
    agents.update(cx, |agents, cx| {
        agents.unfence("Default", "shop.example", cx);
        agents.mark_sensitive("Default", "shop.example", false, cx);
    });
    assert_eq!(checks(&agents, 130, cx), (Some(false), Some(false)));
}

#[gpui::test]
fn the_off_check_takes_off_the_entry_that_covers_the_site_and_no_other(cx: &mut TestAppContext) {
    let (agents, _browser) = two(cx);
    agents.update(cx, |agents, cx| {
        agents.fence("Default", "other.example", cx);
        agents.fence("Default", "shop.example", cx);
    });
    assert_eq!(checks(&agents, 130, cx).0, Some(true));
    agents.update(cx, |agents, cx| agents.fence_tab(130, false, cx));
    assert_eq!(checks(&agents, 130, cx).0, Some(false));
    assert_eq!(fenced(&agents, "Default", cx), ["other.example"]);
}

#[gpui::test]
fn another_profile_is_unaffected(cx: &mut TestAppContext) {
    let (agents, _browser) = two(cx);
    agents.update(cx, |agents, cx| {
        agents.fence_tab(130, true, cx);
        agents.mark_tab_sensitive(130, true, cx);
    });
    assert_eq!(checks(&agents, 140, cx), (Some(false), Some(false)));
    assert!(fenced(&agents, "Profile 2", cx).is_empty());
    assert!(marked(&agents, "Profile 2", cx).is_empty());

    agents.update(cx, |agents, cx| {
        agents.fence_tab(140, true, cx);
        agents.mark_tab_sensitive(140, true, cx);
    });
    assert_eq!(fenced(&agents, "Profile 2", cx), ["shop.example"]);
    assert_eq!(marked(&agents, "Profile 2", cx), ["shop.example"]);

    agents.update(cx, |agents, cx| {
        agents.unfence("Default", "shop.example", cx);
        agents.mark_sensitive("Default", "shop.example", false, cx);
    });
    assert_eq!(checks(&agents, 130, cx), (Some(false), Some(false)));
    assert_eq!(checks(&agents, 140, cx), (Some(true), Some(true)));
    assert_eq!(fenced(&agents, "Profile 2", cx), ["shop.example"]);
    assert_eq!(marked(&agents, "Profile 2", cx), ["shop.example"]);
}

#[gpui::test]
fn a_site_off_limits_in_one_profile_is_refused_there_and_logged_not_in_the_other(
    cx: &mut TestAppContext,
) {
    let (agents, browser) = two(cx);
    agents.update(cx, |agents, cx| agents.fence_tab(130, true, cx));

    let answer = open(&agents, SHOP, Some("Work"), cx);
    refused(
        &agents,
        &browser,
        answer,
        "shop.example",
        Why::Fenced,
        "shop.example",
        cx,
    );
    let logged = agents.read_with(cx, |agents, _| {
        agents.recent().any(|entry| !entry.refused.is_empty())
    });
    assert!(logged, "the refusal has no activity-log entry");

    let answer = open(&agents, SHOP, Some("Home"), cx);
    let went = (answer.try_recv()).map_or(true, |answer| !answer.error);
    assert!(went, "Home's own list is empty, yet it was refused");
    assert!(
        browser
            .tabs
            .borrow()
            .iter()
            .any(|tab| tab.0 >= 40 && tab.0 < 100),
        "no tab opened in the other profile"
    );
}

#[gpui::test]
fn a_tab_is_off_limits_only_by_its_own_profiles_list(cx: &mut TestAppContext) {
    let (agents, _browser) = two(cx);
    agents.update(cx, |agents, cx| agents.fence_tab(130, true, cx));
    let came = agents.read_with(cx, |agents, cx| {
        (agents.came_to(130, cx), agents.came_to(140, cx))
    });
    assert_eq!(came, (Some("shop.example".into()), None));
}

#[gpui::test]
fn a_site_taken_off_sensitive_is_not_marked_again_by_the_next_sign_in(cx: &mut TestAppContext) {
    let (agents, browser) = two(cx);
    goes(
        &agents,
        &browser,
        130,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(&agents, &browser, 130, BANK, cx);
    assert_eq!(marked(&agents, "Default", cx), ["netbank.faster.example"]);

    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "netbank.faster.example", false, cx)
    });
    assert!(marked(&agents, "Default", cx).is_empty());
    for _ in 0..2 {
        goes(
            &agents,
            &browser,
            130,
            "https://nemlog-in.mitid.dk/login",
            cx,
        );
        goes(&agents, &browser, 130, BANK, cx);
        assert!(marked(&agents, "Default", cx).is_empty(), "marked again");
    }

    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "netbank.faster.example", true, cx)
    });
    assert_eq!(marked(&agents, "Default", cx), ["netbank.faster.example"]);
    agents.update(cx, |agents, cx| agents.mark_tab_sensitive(130, false, cx));
    goes(
        &agents,
        &browser,
        130,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(&agents, &browser, 130, BANK, cx);
    assert!(marked(&agents, "Default", cx).is_empty());
}

#[gpui::test]
fn a_removal_is_the_profiles_own_and_outlives_a_restart(cx: &mut TestAppContext) {
    let (path, dir) = scratch(cx);
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    browser
        .profile_list
        .borrow_mut()
        .extend([(1, "Default", "Work"), (2, "Profile 2", "Home")]);
    browser.profiles.borrow_mut().push((4, "Profile 2"));
    browser
        .tabs
        .borrow_mut()
        .extend([(130, 1, "Shop", SHOP), (140, 4, "Shop", SHOP)]);
    let agents = self::agents(&browser, &configs, Some(path.clone()), cx);
    goes(
        &agents,
        &browser,
        130,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(&agents, &browser, 130, BANK, cx);
    agents.update(cx, |agents, cx| {
        agents.mark_sensitive("Default", "netbank.faster.example", false, cx)
    });

    let saved = std::fs::read_to_string(&path).unwrap();
    let later = self::agents(&browser, &configs, None, cx);
    later.update(cx, |agents, cx| agents.load(&saved, cx));
    goes(
        &later,
        &browser,
        130,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(&later, &browser, 130, BANK, cx);
    assert!(
        marked(&later, "Default", cx).is_empty(),
        "marked after a restart"
    );

    goes(
        &later,
        &browser,
        140,
        "https://nemlog-in.mitid.dk/login",
        cx,
    );
    goes(&later, &browser, 140, BANK, cx);
    assert_eq!(marked(&later, "Profile 2", cx), ["netbank.faster.example"]);
    std::fs::remove_dir_all(dir).ok();
}

#[gpui::test]
fn the_old_app_wide_off_limits_moves_into_every_profile_once(cx: &mut TestAppContext) {
    let (path, dir) = scratch(cx);
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    browser
        .profile_list
        .borrow_mut()
        .extend([(1, "Default", "Work"), (2, "Profile 2", "Home")]);
    let agents = self::agents(&browser, &configs, Some(path.clone()), cx);
    let legacy = json!({ "fenced": ["MyBank.example", "tickets.example", "not a site"] });
    agents.update(cx, |agents, cx| agents.load(&legacy.to_string(), cx));
    for profile in ["Default", "Profile 2"] {
        assert_eq!(
            fenced(&agents, profile, cx),
            ["mybank.example", "tickets.example"],
            "{profile}"
        );
    }

    let saved = std::fs::read_to_string(&path).unwrap();
    let json: Value = serde_json::from_str(&saved).unwrap();
    assert!(
        json["fenced"].is_null(),
        "the old list is still kept: {saved}"
    );
    assert_eq!(
        json["fenced_in"]["Profile 2"],
        json!(["mybank.example", "tickets.example"])
    );

    agents.update(cx, |agents, cx| {
        agents.unfence("Default", "tickets.example", cx)
    });
    let saved = std::fs::read_to_string(&path).unwrap();
    let later = self::agents(&browser, &configs, None, cx);
    later.update(cx, |agents, cx| agents.load(&saved, cx));
    assert_eq!(fenced(&later, "Default", cx), ["mybank.example"]);
    assert_eq!(
        fenced(&later, "Profile 2", cx),
        ["mybank.example", "tickets.example"]
    );

    browser
        .profile_list
        .borrow_mut()
        .push((3, "Profile 3", "Later"));
    later.update(cx, |agents, cx| agents.profiles_loaded(cx));
    assert!(fenced(&later, "Profile 3", cx).is_empty());
    std::fs::remove_dir_all(dir).ok();
}

#[gpui::test]
fn the_visible_space_can_check_a_site_without_reading_the_window_again(cx: &mut TestAppContext) {
    let (agents, browser) = two(cx);
    agents.update(cx, |agents, cx| {
        agents.fence_tab(130, true, cx);
        agents.mark_tab_sensitive(140, true, cx);
    });
    let _busy = browser.tabs.borrow_mut();
    agents.read_with(cx, |agents, _| {
        assert_eq!(agents.site_protections(1, SHOP), Some((true, false)));
        assert_eq!(agents.site_protections(4, SHOP), Some((false, true)));
        assert_eq!(
            agents.site_protections(4, "https://else.example"),
            Some((false, false))
        );
        assert_eq!(agents.site_protections(0, SHOP), None);
        assert_eq!(agents.site_protections(4, "about:blank"), None);
    });
}
