use super::*;
use crate::agents::timeline::Status;

const PAGE: &str = "https://docs.example.org/guide?chapter=one";

#[gpui::test]
fn attaching_a_tab_rechecks_the_page_and_screens_its_returned_text(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    t.a.update(cx, |v, cx| v.set_threads(true, cx));
    let read = |cx: &mut TestAppContext| t.a.update(cx, |v, cx| v.read_attachment(10, cx));
    for path in [
        "https://docs.example.org/oauth2/callback?code=example",
        "https://docs.example.org/%6cogin",
        "https://docs.example.org/checkout",
        "https://docs.example.org/#flow=reset",
    ] {
        t.b.tabs.borrow_mut()[0] = (10, 1, "Guide", path);
        assert!(read(cx).is_err());
    }
    t.b.tabs.borrow_mut()[0].3 = PAGE;
    t.b.held.borrow_mut().insert(10);
    assert!(read(cx).is_err());
    assert!(t.b.reads.borrow().is_empty());
    t.b.held.borrow_mut().remove(&10);
    let reply = |body: &str, cx: &mut TestAppContext| {
        let (tab, id) = t.b.reads.borrow_mut().pop().unwrap();
        assert_eq!(tab, 10);
        t.a.update(cx, |v, cx| v.text_read(id, Some(body.into()), cx));
    };
    for text in [
        "Verification code\n４８２９１３",
        "Verification co\u{200b}de 642985",
        "Card 4111 1111 1111 1111",
        "Temporary password: synthetic",
        "https://docs.example.org/log?access_token=sample",
    ] {
        let mut pending = read(cx).unwrap();
        reply(text, cx);
        let error = pending.try_recv().unwrap().unwrap().unwrap_err();
        assert!(!error.contains(text));
    }
    let mut pending = read(cx).unwrap();
    t.b.held.borrow_mut().insert(10);
    reply("Changed during a private step", cx);
    assert!(pending.try_recv().unwrap().unwrap().is_err());
    t.b.held.borrow_mut().remove(&10);
    let mut pending = read(cx).unwrap();
    reply("A short guide to gar\u{ad}dening", cx);
    assert_eq!(
        pending.try_recv().unwrap(),
        Some(Ok("A short guide to gardening".into()))
    );
}

fn opened(cx: &mut TestAppContext) -> Local {
    let t = Local::new(cx);
    t.b.tabs.borrow_mut()[0] = (10, 1, "Guide", PAGE);
    t.b.context.set(Some((10, true)));
    let path =
        t.a.read_with(cx, |a, _| a.local_path("Timeline", "Default").unwrap());
    let (store, _) = Store::open::<History>(
        path,
        "test.foreground".into(),
        b"synthetic test phrase".to_vec().into(),
        true,
        None,
    )
    .unwrap();
    t.a.update(cx, |v, cx| {
        v.open_history("Default".into(), store, History::default(), cx)
    })
    .unwrap();
    t
}

fn visits(t: &Local, cx: &mut TestAppContext) -> Vec<(String, String)> {
    t.a.read_with(cx, |v, _| {
        let Status::Ready(h, _, None) = v.history_status("Default").unwrap() else {
            panic!("timeline unavailable")
        };
        h.visits
            .iter()
            .map(|s| (s.domain.clone(), s.excerpt.clone()))
            .collect()
    })
}

fn load(t: &Local, cx: &mut TestAppContext) {
    t.a.update(cx, |v, cx| v.tab_loaded(10, PAGE, cx));
}

fn change(t: &Local, cx: &mut TestAppContext, change: Change) {
    t.a.update(cx, |v, cx| v.change_history(1, "Default", change, cx))
        .unwrap();
}

#[gpui::test]
fn foreground_loads_require_consent_and_the_current_normal_page(cx: &mut TestAppContext) {
    let t = opened(cx);
    t.a.read_with(cx, |v, _| {
        assert!(matches!(
            v.history_status("Work"),
            Ok(Status::Elsewhere("Default"))
        ))
    });
    t.b.context.set(None);
    load(&t, cx);
    t.b.context.set(Some((10, false)));
    load(&t, cx);
    t.b.context.set(Some((20, true)));
    load(&t, cx);
    t.b.context.set(Some((10, true)));
    t.b.private.borrow_mut().push(1);
    load(&t, cx);
    t.b.private.borrow_mut().clear();
    t.b.held.borrow_mut().insert(10);
    load(&t, cx);
    t.b.held.borrow_mut().clear();
    t.a.update(cx, |v, cx| {
        v.tab_loaded(10, "https://docs.example.org/previous", cx)
    });
    t.a.update(cx, |v, cx| v.page_in_field(10, true, cx));
    load(&t, cx);
    t.a.update(cx, |v, cx| v.page_in_field(10, false, cx));
    change(&t, cx, Change::Pause(Period::All));
    load(&t, cx);
    change(&t, cx, Change::Resume);
    change(&t, cx, Change::Exclude("example.org".into()));
    load(&t, cx);
    change(&t, cx, Change::Allow("example.org".into()));
    assert!(visits(&t, cx).is_empty());
    load(&t, cx);
    load(&t, cx);
    assert_eq!(visits(&t, cx), [("docs.example.org".into(), String::new())]);
    assert!(t.b.reads.borrow().is_empty());
    change(&t, cx, Change::Clear(Period::All));
    change(&t, cx, Change::Lock);
    load(&t, cx);
    assert_eq!(t.a.read_with(cx, |v, _| v.history_indicator()), None);
    assert!(t.b.reads.borrow().is_empty());
}

#[gpui::test]
fn text_is_rechecked_on_arrival_and_removed_when_editing_starts(cx: &mut TestAppContext) {
    let t = opened(cx);
    change(&t, cx, Change::Text(true));
    let reply = |cx: &mut TestAppContext| {
        let (tab, id) = t.b.reads.borrow_mut().pop().unwrap();
        assert_eq!(tab, 10);
        t.a.update(cx, |v, cx| {
            v.text_read(
                id,
                Some("A short guide\npassword: hidden\nsomeone@example.org".into()),
                cx,
            )
        });
    };
    load(&t, cx);
    t.b.context.set(Some((10, false)));
    reply(cx);
    assert!(visits(&t, cx)[0].1.is_empty());
    t.b.context.set(Some((10, true)));
    load(&t, cx);
    t.b.tabs.borrow_mut()[0].3 = "https://docs.example.org/new";
    reply(cx);
    assert!(visits(&t, cx)[0].1.is_empty());
    t.b.tabs.borrow_mut()[0].3 = PAGE;
    load(&t, cx);
    reply(cx);
    assert_eq!(visits(&t, cx)[0].1, "A short guide");
    t.a.update(cx, |v, cx| v.page_in_field(10, true, cx));
    assert!(visits(&t, cx)[0].1.is_empty());
    t.a.update(cx, |v, cx| v.page_in_field(10, false, cx));
    load(&t, cx);
    change(&t, cx, Change::Text(false));
    reply(cx);
    assert!(visits(&t, cx)[0].1.is_empty());
    change(&t, cx, Change::Text(true));
    load(&t, cx);
    change(&t, cx, Change::Clear(Period::All));
    reply(cx);
    assert!(visits(&t, cx).is_empty());
}

#[gpui::test]
fn submitted_searches_must_match_one_visible_result_and_a_current_grant(cx: &mut TestAppContext) {
    const WORDS: &str = "morning walks";
    const RESULTS: &str = "https://docs.example.org/search?q=morning+walks";
    let t = opened(cx);
    t.b.tabs.borrow_mut()[0].3 = RESULTS;
    let submit = |cx: &mut TestAppContext| {
        t.a.update(cx, |v, _| v.submitted_search(1, 10, RESULTS, WORDS));
    };
    let finish = |cx: &mut TestAppContext| {
        t.a.update(cx, |v, cx| v.tab_loaded(10, RESULTS, cx));
    };
    let words = |cx: &mut TestAppContext| {
        visits(&t, cx)
            .into_iter()
            .filter(|(_, s)| !s.is_empty())
            .collect::<Vec<_>>()
    };
    submit(cx);
    change(&t, cx, Change::Searches(true));
    finish(cx);
    assert!(words(cx).is_empty());
    submit(cx);
    change(&t, cx, Change::Searches(false));
    change(&t, cx, Change::Searches(true));
    finish(cx);
    submit(cx);
    t.a.update(cx, |v, cx| v.tab_loaded(10, PAGE, cx));
    finish(cx);
    t.a.update(cx, |v, _| v.submitted_search(1, 10, RESULTS, "different"));
    finish(cx);
    submit(cx);
    t.b.context.set(Some((10, false)));
    finish(cx);
    t.b.context.set(Some((10, true)));
    finish(cx);
    submit(cx);
    t.b.private.borrow_mut().push(1);
    finish(cx);
    t.b.private.borrow_mut().clear();
    finish(cx);
    submit(cx);
    t.b.front.set(Some(3));
    t.a.update(cx, |v, cx| v.space_changed(3, cx));
    t.b.front.set(Some(1));
    finish(cx);
    assert!(words(cx).is_empty());
    submit(cx);
    t.a.update(cx, |v, cx| v.space_changed(1, cx));
    finish(cx);
    finish(cx);
    assert_eq!(words(cx), [("docs.example.org".into(), WORDS.into())]);
    change(&t, cx, Change::Searches(false));
    assert_eq!(words(cx).len(), 1);
    let reader = t.grant(Scope::History, cx);
    let found = t.list(&reader, "history_search", json!({"query":"morning"}), cx);
    assert!(found["items"].as_array().unwrap().is_empty());
    t.a.update(cx, |v, cx| v.page_in_field(10, true, cx));
    assert!(words(cx).is_empty());
}

#[gpui::test]
fn recognizing_selected_text_is_independent_local_and_valid_only_during_review(
    cx: &mut TestAppContext,
) {
    let t = opened(cx);
    let permit = |cx: &mut TestAppContext| t.a.read_with(cx, |v, cx| v.ocr_permit(10, cx));
    let save = |key: &crate::agents::timeline::OcrPermit, text: &str, cx: &mut TestAppContext| {
        t.a.update(cx, |v, cx| v.save_ocr(key, text.to_owned(), cx))
    };
    assert!(permit(cx).is_none());
    change(&t, cx, Change::Text(true));
    change(&t, cx, Change::Searches(true));
    assert!(permit(cx).is_none());
    change(&t, cx, Change::Ocr(true));
    let first = permit(cx).unwrap();
    change(&t, cx, Change::Ocr(false));
    change(&t, cx, Change::Ocr(true));
    assert!(save(&first, "The first line", cx).is_err());
    let before_field = permit(cx).unwrap();
    t.a.update(cx, |v, cx| v.page_in_field(10, true, cx));
    t.a.update(cx, |v, cx| v.page_in_field(10, false, cx));
    assert!(save(&before_field, "Stale selection", cx).is_err());
    let key = permit(cx).unwrap();
    for secret in [
        "Verification code ９８１０２５",
        "password paper",
        "4111 1111 1111 1111",
        "name@example.org",
        "see /Users/guest/report",
        "unseen\u{200b}hint",
    ] {
        assert!(save(&key, secret, cx).is_err());
    }
    t.b.tabs.borrow_mut()[0].3 = "https://docs.example.org/another";
    assert!(save(&key, "Different page", cx).is_err());
    t.b.tabs.borrow_mut()[0].3 = PAGE;
    t.b.held.borrow_mut().insert(10);
    assert!(save(&key, "Handed off", cx).is_err());
    t.b.held.borrow_mut().clear();
    change(&t, cx, Change::Pause(Period::All));
    assert!(permit(cx).is_none());
    change(&t, cx, Change::Resume);
    assert!(save(&key, "Resumed", cx).is_err());
    let key = permit(cx).unwrap();
    assert!(visits(&t, cx).is_empty());
    save(&key, "Orchard in bloom", cx).unwrap();
    assert!(save(&key, "Duplicate", cx).is_err());
    let reader = t.grant(Scope::History, cx);
    let found = t.list(&reader, "history_search", json!({"query":"orchard"}), cx);
    assert!(found["items"].as_array().unwrap().is_empty());
    t.a.read_with(cx, |v, _| {
        let Status::Ready(h, _, _) = v.history_status("Default").unwrap() else {
            panic!()
        };
        let stored = serde_json::to_value(h).unwrap();
        assert!(stored.get("searches").is_none() && stored.get("ocr").is_none());
        let fresh: History = serde_json::from_value(stored).unwrap();
        assert!(!fresh.ocr && !fresh.searches);
        assert!(!fresh.visits[0].is_page());
        assert!(fresh.visits[0].summary_text().contains("Lasso text"));
    });
    change(&t, cx, Change::Text(false));
    assert_eq!(
        visits(&t, cx),
        [("docs.example.org".into(), "Orchard in bloom".into())]
    );
    change(&t, cx, Change::Exclude("example.org".into()));
    assert!(permit(cx).is_none() && visits(&t, cx).is_empty());
    change(&t, cx, Change::Allow("example.org".into()));
    let key = permit(cx).unwrap();
    change(&t, cx, Change::Lock);
    assert!(save(&key, "Locked", cx).is_err());
}

#[gpui::test]
fn a_field_on_a_users_tab_pauses_capture_and_clears_text_without_reaching_agents(
    cx: &mut TestAppContext,
) {
    let t = opened(cx);
    change(&t, cx, Change::Text(true));
    load(&t, cx);
    let (_, id) = t.b.reads.borrow_mut().pop().unwrap();
    t.a.update(cx, |v, cx| {
        v.text_read(id, Some("A short guide".into()), cx)
    });
    assert_eq!(visits(&t, cx)[0].1, "A short guide");
    let sets = |tab: u64, cx: &mut TestAppContext| {
        t.a.read_with(cx, |v, _| {
            (v.in_field.contains(&tab), v.page_fields.contains(&tab))
        })
    };
    t.a.update(cx, |v, cx| v.page_field(10, true, cx));
    assert_eq!(sets(10, cx), (false, true));
    assert!(visits(&t, cx)[0].1.is_empty());
    load(&t, cx);
    assert!(t.b.reads.borrow().is_empty());
    t.a.update(cx, |v, cx| v.page_field(10, false, cx));
    assert_eq!(sets(10, cx), (false, false));
    load(&t, cx);
    assert_eq!(t.b.reads.borrow_mut().drain(..).count(), 1);

    t.a.update(cx, |v, cx| v.page_field(20, true, cx));
    assert_eq!(sets(20, cx), (true, false));
    t.a.update(cx, |v, cx| v.page_field(20, false, cx));
    assert_eq!(sets(20, cx), (false, false));

    t.a.update(cx, |v, cx| v.page_field(10, true, cx));
    t.b.tabs.borrow_mut()[0].1 = 2;
    t.a.update(cx, |v, cx| v.page_field(10, true, cx));
    assert_eq!(sets(10, cx), (true, false));
    t.b.tabs.borrow_mut()[0].1 = 1;
    t.a.update(cx, |v, cx| v.page_field(10, true, cx));
    assert_eq!(sets(10, cx), (false, true));

    t.a.update(cx, |v, cx| v.page_field(99, true, cx));
    assert_eq!(sets(99, cx), (true, true));
    t.a.update(cx, |v, cx| v.page_field(99, false, cx));
    assert_eq!(sets(99, cx), (false, false));
}

#[gpui::test]
fn an_engine_without_field_focus_keeps_domains_only(cx: &mut TestAppContext) {
    let t = opened(cx);
    t.b.legacy_fields.set(true);
    assert!(!t.a.read_with(cx, |v, _| v.field_focus()));
    change(&t, cx, Change::Text(true));
    load(&t, cx);
    change(&t, cx, Change::SavePage);
    assert!(t.b.reads.borrow().is_empty());
    assert_eq!(visits(&t, cx), [("docs.example.org".into(), String::new())]);

    t.b.legacy_fields.set(false);
    load(&t, cx);
    let (_, id) = t.b.reads.borrow_mut().pop().unwrap();
    t.b.legacy_fields.set(true);
    t.a.update(cx, |v, cx| {
        v.text_read(id, Some("A short guide".into()), cx)
    });
    assert!(visits(&t, cx).iter().all(|(_, text)| text.is_empty()));
}
