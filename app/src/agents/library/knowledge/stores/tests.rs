use super::super::super::Book;
use super::*;

pub(in crate::agents) fn seed(
    agents: &mut Agents,
    store: &Store,
    token: &str,
    text: &str,
    old: bool,
) -> (Pick, Arc<AtomicBool>) {
    let mut session = Session::new(store, Zeroizing::new(token.to_owned())).unwrap();
    let mut index = Index::from_snapshot(
        store,
        Snapshot {
            documents: vec![page(text)],
            ..Default::default()
        },
    )
    .unwrap();
    if old {
        index.at -= DAY.as_secs() as i64;
    }
    let pick = index.notes[0].pick.clone();
    session.finish(Ok(Some(index)));
    let stop = session.cancel.clone();
    let owner = "Default".to_string();
    agents
        .library
        .apply(|d| {
            let book = d.profiles.entry(owner.clone()).or_default();
            book.stores.retain(|s| s.id != store.id);
            book.stores.push(store.clone());
            Ok(())
        })
        .unwrap();
    agents
        .library
        .sessions
        .insert((owner, store.id.clone()), session);
    (pick, stop)
}
pub(in crate::agents) fn expired(mut review: Review) -> Review {
    review.since -= APPROVAL;
    review
}
fn page(body: &str) -> Document {
    Document {
        id: "notes/calendar".into(),
        title: "Calendar".into(),
        text: body.into(),
        revision: Some("v1".into()),
    }
}

#[test]
fn one_namespace_and_address_per_binding_with_no_write_flag_for_supermemory() {
    let addr = "http://127.0.0.1:6767";
    let store = Store::new(Adapter::Supermemory, addr, "home").unwrap();
    let second = Store::new(Adapter::Supermemory, addr, "office").unwrap();
    let alias = Store::new(Adapter::Supermemory, "http://localhost:6767", "home").unwrap();
    assert!(valid(&[store.clone(), second.clone()]));
    assert!(!valid(&[store.clone(), alias]));
    let mut forged = second;
    forged.ask = true;
    assert!(!valid(&[forged.clone()]));
    forged.ask = false;
    forged.id = store.id.clone();
    assert!(!valid(&[store.clone(), forged]));
    assert!(store.check_token("home").is_err());
    let saved = serde_json::to_value(Book {
        stores: vec![store],
        ..Default::default()
    })
    .unwrap();
    let mut unexpected = saved.clone();
    unexpected["stores"][0]["token"] = "do-not-save".into();
    assert!(serde_json::from_value::<Book>(unexpected).is_err());
    assert!(serde_json::from_value::<Book>(saved).unwrap().valid());
    assert!(
        serde_json::from_str::<Book>(r#"{"items":[]}"#)
            .unwrap()
            .stores
            .is_empty()
    );
}

#[test]
fn checked_snapshots_expire_and_refresh_revokes_even_unchanged_picks() {
    let store = Store::new(Adapter::GBrain, "http://127.0.0.1:3131/mcp", "books").unwrap();
    let mut data = Snapshot::default();
    for (i, text) in [
        "a marked paragraph",
        "password: secret",
        "",
        &"a".repeat(65537),
    ]
    .iter()
    .enumerate()
    {
        data.documents.push(Document {
            id: format!("notes/p-{i}"),
            ..page(text)
        });
    }
    data.documents.push(data.documents[0].clone());
    data.documents.push(Document {
        id: "other".into(),
        title: "password: redacted".into(),
        ..page("looks fine")
    });
    let index = Index::from_snapshot(&store, data.clone()).unwrap();
    assert_eq!((index.notes.len(), index.skipped), (1, 5));
    let after = Index::from_snapshot(&store, data).unwrap();
    assert_ne!(after.notes[0].pick, index.notes[0].pick);
    let mut session = Session::new(&store, Zeroizing::new("example-session-token".into())).unwrap();
    session.finish(Ok(Some(index)));
    assert!(session.current().is_some());
    session.index.as_mut().unwrap().at -= DAY.as_secs() as i64;
    assert!(session.current().is_none());
    session.finish(Ok(Some(after)));
    assert!(session.current().is_some());
    session.finish(Err("cancelled"));
    assert!(session.current().is_none() && session.index.is_none());
    let stop = session.cancel.clone();
    drop(session);
    assert!(stop.load(Ordering::Acquire));
}

#[test]
fn expired_or_reflected_credentials_are_dropped_before_retry() {
    let store = Store::new(Adapter::GBrain, "http://127.0.0.1:3131/mcp", "books").unwrap();
    for error in [
        crate::agents::connectors::protocol::DENIED,
        "The reply was discarded because it included your token.",
        "Supermemory denied access. Reconnect with this server’s local API key.",
    ] {
        let mut session =
            Session::new(&store, Zeroizing::new("mock-credential".to_owned())).unwrap();
        let token = Arc::downgrade(session.token.as_ref().unwrap());
        session.finish(Err(error));
        assert!(session.mode == Mode::Disconnected && session.token.is_none());
        assert!(token.upgrade().is_none());
        assert_eq!(session.message, Some(error));
    }
}
