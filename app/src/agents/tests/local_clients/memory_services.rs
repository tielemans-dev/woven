use super::*;
use crate::agents::library::{
    knowledge::stores::{
        Adapter, Change as Action, Mode, Store as Source,
        tests::{expired, seed},
    },
    transfer::Selection,
};
use std::sync::atomic::Ordering;
use zeroize::Zeroizing;

const TOKEN: &str = "synthetic-bearer-215";
fn source(kind: Adapter, scope: &str) -> Source {
    Source::new(
        kind,
        match kind {
            Adapter::Supermemory => "http://127.0.0.1:6767",
            Adapter::GBrain => "http://127.0.0.1:3131/mcp",
        },
        scope,
    )
    .unwrap()
}

#[gpui::test]
fn memory_services_isolate_same_document_ids_across_scopes_profiles_and_clients(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let home = source(Adapter::Supermemory, "personal");
    let work = source(Adapter::Supermemory, "office");
    t.save(Kind::Memory, "A short note", "A green paint sample.", cx);
    let reader = t.grant(Scope::Memory, cx);
    let (a, b, stop_home, stop_work) = t.a.update(cx, |v, _| {
        let (a, stop_home) = seed(v, &home, TOKEN, "Holiday table", false);
        let (b, stop_work) = seed(v, &work, "other-secret-215", "Work schedule", false);
        assert!(a.linked() && b.linked() && a != b);
        assert_eq!(v.linked_notes(1, "holiday", 8), vec![a.clone()]);
        assert_eq!(v.linked_notes(1, "calendar", 8).len(), 2);
        assert_eq!(v.material(1, &a), Ok("Holiday table"));
        assert_eq!(v.material(1, &b), Ok("Work schedule"));
        assert!(v.material(3, &b).is_err());
        assert!(v.linked_notes(3, "", 8).is_empty());
        assert!(!v.store_editable(1, &a));
        let out = v
            .library_outgoing(
                1,
                "Default",
                Selection {
                    memories: true,
                    skills: true,
                    ..Selection::default()
                },
                "This computer",
            )
            .unwrap();
        assert_eq!((out.memories, out.skills, out.withheld), (1, 0, 0));
        let bundle = format!("{out:?}");
        for leak in ["office", "personal", "6767", "schedule", "Holiday", TOKEN] {
            assert!(!bundle.contains(leak));
        }
        (a, b, stop_home, stop_work)
    });
    let items = t.list(&reader, "memory_list", json!({}), cx);
    assert_eq!(items["items"].as_array().unwrap().len(), 1);
    assert!(
        t.list(&reader, "memory_search", json!({"query":"holiday"}), cx)["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        call(&t.a, &reader.id, "memory_read", json!({"id":a.id}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.a.update(cx, |v, cx| {
        assert!(
            v.change_store(1, "Default", Action::AllowEdit(home.clone(), true), cx)
                .is_err()
        );
        assert!(
            v.change_store(3, "Default", Action::Disconnect(home.clone()), cx)
                .is_err()
        );
        assert!(
            v.change_store(3, "Work", Action::Disconnect(home.clone()), cx)
                .is_err()
        );
        v.change_store(1, "Default", Action::Disconnect(home), cx)
            .unwrap();
        assert!(stop_home.load(Ordering::Acquire));
        assert!(!stop_work.load(Ordering::Acquire));
        assert!(v.material(1, &a).is_err());
        assert_eq!(v.material(1, &b), Ok("Work schedule"));
        let saved = std::fs::read_to_string(t.dir.join("PersonalLibrary")).unwrap();
        assert!(saved.contains("office") && !saved.contains("personal"));
        for leak in ["other-secret-215", "Holiday table", "Work schedule", TOKEN] {
            assert!(!saved.contains(leak));
        }
        v.set_memories(1, "Default", false, cx).unwrap();
        assert!(stop_work.load(Ordering::Acquire));
        assert!(v.linked_notes(1, "", 8).is_empty());
        v.set_memories(1, "Default", true, cx).unwrap();
        assert!(v.material(1, &b).is_err());
        assert!(v.store_status(1, &work).mode == Mode::Disconnected);
        let (_, stop) = seed(v, &work, TOKEN, "Other text", false);
        v.library.forget(&["Default".to_owned()]);
        assert!(stop.load(Ordering::Acquire));
        assert!(v.note_stores(1).is_empty());
    });
}

#[gpui::test]
fn memory_services_require_a_fresh_review_for_the_exact_page_and_honor_deny(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let source = source(Adapter::GBrain, "week");
    t.a.update(cx, |v, cx| {
        let (old, _) = seed(v, &source, TOKEN, "Pasta", true);
        assert!(v.store_status(1, &source).mode == Mode::Stale);
        assert!(v.linked_notes(1, "Pasta", 8).is_empty());
        assert!(v.material(1, &old).is_err());
        let (pick, _) = seed(v, &source, TOKEN, "Pasta", false);
        assert!(v.review_store(1, "Default", &pick, "Salad".into()).is_err());
        v.change_store(1, "Default", Action::AllowEdit(source.clone(), true), cx)
            .unwrap();
        let allowed = v.note_stores(1)[0].clone();
        assert!(v.store_editable(1, &pick));
        for text in [
            "",
            "Pasta",
            "password: secret",
            TOKEN,
            "Invisible\u{202e}heading",
            "RTL\u{061c}mark",
            "prefix\0suffix",
        ] {
            assert!(
                v.review_store(1, "Default", &pick, text.to_owned())
                    .is_err()
            );
        }
        let review = || "Salad".to_string();
        let past = v.review_store(1, "Default", &pick, review()).unwrap();
        assert!(
            v.change_store(1, "Default", Action::Save(expired(past)), cx)
                .is_err()
        );
        let before = v.review_store(1, "Default", &pick, review()).unwrap();
        assert_eq!((before.slug(), before.after()), ("notes/calendar", "Salad"));
        let (latest, stop) = seed(v, &allowed, TOKEN, "Pasta", false);
        assert!(
            v.change_store(1, "Default", Action::Save(before), cx)
                .is_err()
        );
        let before = v.review_store(1, "Default", &latest, review()).unwrap();
        v.save_rule(Rule::new("mcp.*", Decision::Deny).unwrap(), false, cx)
            .unwrap();
        assert!(stop.load(Ordering::Acquire));
        assert!(
            v.change_store(1, "Default", Action::Save(before), cx)
                .is_err()
        );
        assert!(
            v.change_store(
                1,
                "Default",
                Action::Reconnect(allowed.clone(), Zeroizing::new(TOKEN.to_owned())),
                cx
            )
            .is_err()
        );
        assert!(v.material(1, &latest).is_err());
        let activity = format!("{:?}", v.inspect_activity("Default"));
        for leak in ["Pasta", "Salad", TOKEN, "week", "127.0.0.1"] {
            assert!(!activity.contains(leak));
        }
    });
}

#[gpui::test]
fn memory_services_discard_the_index_and_credential_even_if_the_address_cannot_be_forgotten(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let work = source(Adapter::Supermemory, "office");
    t.a.update(cx, |v, cx| {
        let (pick, stop) = seed(v, &work, TOKEN, "Before removal", false);
        assert!(v.check_linked(1, std::slice::from_ref(&pick), cx).is_none());
        let target = t.dir.join("PersonalLibrary");
        std::fs::rename(&target, t.dir.join("Saved")).unwrap();
        std::fs::create_dir(&target).unwrap();
        let err = v
            .change_store(1, "Default", Action::Disconnect(work.clone()), cx)
            .unwrap_err();
        assert!(err.contains("cleared the session"));
        assert!(stop.load(Ordering::Acquire));
        assert!(v.material(1, &pick).is_err());
        assert!(v.check_linked(1, &[pick], cx).is_some());
        assert!(v.store_status(1, &work).mode == Mode::Disconnected);
        assert!(
            v.change_store(1, "Default", Action::Check(work.clone()), cx)
                .is_err()
        );
        std::fs::remove_dir(&target).unwrap();
        v.change_store(1, "Default", Action::Disconnect(work), cx)
            .unwrap();
        assert!(v.note_stores(1).is_empty());
    });
}
