use super::companion::Companion;
use super::registry::Registry;
use super::*;
use crate::{
    ToolResult,
    command::{Printed, exit},
};
use futures::StreamExt;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

mod workers;

const BOUND: Duration = Duration::from_secs(5);

fn cli(root: &Path, words: &str) -> Printed {
    let args: Vec<_> = words.split_whitespace().map(str::to_owned).collect();
    run(
        root,
        &args,
        std::io::empty(),
        std::io::sink(),
        std::io::sink(),
    )
}

fn output(root: &Path, words: &str) -> Value {
    let reply = cli(root, words);
    assert_eq!(reply.code, 0, "{}", reply.err);
    serde_json::from_str(&reply.out).unwrap()
}

fn host() -> Host {
    Host {
        device: "My desktop".into(),
        profile: "Work".into(),
        expires: now() + 120,
        role: Role::Owner,
    }
}

async fn wait_for(check: impl Fn() -> bool) {
    timeout(BOUND, async {
        while !check() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

struct Fixture {
    root: tempfile::TempDir,
    registry: Registry,
    pairing: Pairing,
    stop: oneshot::Sender<()>,
    serving: tokio::task::JoinHandle<std::io::Result<()>>,
}
impl Fixture {
    fn listen() -> Self {
        Self::start(None)
    }
    fn start(worker: Option<super::worker_model::LocalModel>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let registry = Registry::open(root.path()).unwrap();
        let address = "127.0.0.1:0".parse().unwrap();
        let peer = if let Some(model) = worker {
            Companion::work(&registry, "Studio", address, model)
        } else {
            Companion::bind(&registry, "Studio", address)
        }
        .unwrap();
        let pairing = Pairing::prepare(&peer.offer.invitation()).unwrap();
        let answer = pairing.answer();
        assert_eq!(peer.offer.verification(&answer), pairing.verification());
        let local = Registry::open(root.path()).unwrap();
        let (stop, ending) = oneshot::channel();
        let serving = tokio::spawn(async move { peer.serve(&local, &answer, ending).await });
        Self {
            root,
            registry,
            pairing,
            stop,
            serving,
        }
    }

    async fn online(
        &self,
        host: Host,
        reconnect: bool,
    ) -> (Link, futures::channel::mpsc::Receiver<Event>) {
        let (link, mut events) = self.pairing.connect(host, reconnect).unwrap();
        assert!(matches!(
            timeout(BOUND, events.next()).await.unwrap(),
            Some(Event::Online)
        ));
        if self.pairing.offer.purpose == Purpose::Assistant {
            wait_for(|| self.registry.get("Studio").is_ok_and(|r| r.online)).await;
        }
        (link, events)
    }
}

#[tokio::test(flavor = "current_thread")]
async fn verified_host_is_selected_explicitly_and_disconnect_revokes_only_its_ticket() {
    let fixture = Fixture::listen();
    let dir = fixture.root.path();
    let (link, mut events) = fixture.online(host(), false).await;
    assert!(cli(dir, "--host @ task list").code != 0);
    assert_eq!(cli(dir, "--host Wrong task list").code, exit::UNKNOWN);
    assert_eq!(
        output(dir, "host profiles Studio")["profiles"],
        json!(["Work"])
    );
    assert_eq!(output(dir, "host list")["hosts"][0]["role"], "owner");
    assert_eq!(output(dir, "host use Studio")["selected"], "Studio");
    assert_eq!(cli(dir, "host forget Studio").code, exit::CONFLICT);
    let status = output(dir, "host status @");
    assert_eq!(status["status"], "connected");
    assert!(status.get("client").is_none());
    assert!(status.get("session").is_none());
    let path = dir.to_owned();
    let call = tokio::task::spawn_blocking(move || cli(&path, "--host @ task list"));
    let Some(Event::Call(request)) = timeout(BOUND, events.next()).await.unwrap() else {
        panic!("missing request")
    };
    assert_eq!(request.tool, "task_list");
    assert_eq!(request.arguments, json!({}));
    assert!(request.agent.is_empty());
    request
        .reply
        .send(ToolResult::text(r#"{"tasks":[]}"#))
        .unwrap();
    let reply = timeout(BOUND, call).await.unwrap().unwrap();
    assert_eq!(reply.code, 0, "{}", reply.err);
    assert_eq!(reply.out.trim(), r#"{"tasks":[]}"#);
    link.revoke();
    timeout(BOUND, fixture.serving)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(output(dir, "host status @")["status"], "offline");
    assert_eq!(cli(dir, "--host @ task list").code, exit::NOT_RUNNING);
    assert!(
        !fixture
            .registry
            .0
            .read_dir()
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("grant-tasks"))
    );
    assert_eq!(output(dir, "host forget Studio")["forgot"], "Studio");
    assert_eq!(cli(dir, "host status @").code, exit::UNKNOWN);
}

#[tokio::test(flavor = "current_thread")]
async fn lost_link_reconnects_only_to_the_same_owner_and_profile_and_recovers_alerts() {
    let f = Fixture::listen();
    let owner = host();
    let (link, mut events) = f.online(owner.clone(), false).await;
    let notice = Notice {
        id: "ab".repeat(16),
        state: Status::NeedsAttention,
        at: now(),
    };
    assert!(link.notify(notice.clone()));
    assert!(
        matches!(timeout(BOUND,events.next()).await.unwrap(),Some(Event::Received(id)) if id==notice.id)
    );
    output(f.root.path(), "host use Studio");
    let ticket = f.registry.get("@").unwrap().client;
    drop(link);
    wait_for(|| f.registry.get("@").is_ok_and(|r| !r.online)).await;
    let forged = Pairing::prepare(&f.pairing.offer.invitation()).unwrap();
    for (pairing, claim) in [
        (&forged, owner.clone()),
        (
            &f.pairing,
            Host {
                profile: "Other".into(),
                ..owner.clone()
            },
        ),
        (
            &f.pairing,
            Host {
                expires: owner.expires + 1,
                ..owner.clone()
            },
        ),
    ] {
        let (_link, mut bad) = pairing.connect(claim, true).unwrap();
        assert!(matches!(
            timeout(BOUND, bad.next()).await.unwrap(),
            Some(Event::Offline)
        ));
        assert!(!f.registry.get("@").unwrap().online);
    }
    let (link, mut events) = f.online(owner, true).await;
    assert_ne!(f.registry.get("@").unwrap().client, ticket);
    assert!(link.notify(notice.clone()));
    assert!(
        matches!(timeout(BOUND,events.next()).await.unwrap(),Some(Event::Received(id)) if id==notice.id)
    );
    let entry = f.registry.get("@").unwrap();
    assert_eq!(entry.notices, vec![notice]);
    f.stop.send(()).unwrap();
    assert!(matches!(
        timeout(BOUND, events.next()).await.unwrap(),
        Some(Event::Ended)
    ));
    timeout(BOUND, f.serving).await.unwrap().unwrap().unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn role_demotion_blocks_submissions_and_withholds_pending_answers() {
    let f = Fixture::listen();
    let (link, mut events) = f.online(host(), false).await;
    let root = f.root.path().to_owned();
    let call =
        tokio::task::spawn_blocking(move || cli(&root, "--host Studio task submit abc hello"));
    let Some(Event::Call(request)) = timeout(BOUND, events.next()).await.unwrap() else {
        panic!("missing submit")
    };
    assert!(link.role(Role::Status));
    wait_for(|| f.registry.get("Studio").unwrap().host.role == Role::Status).await;
    request
        .reply
        .send(ToolResult::text(r#"{"answer":"must stay private"}"#))
        .unwrap();
    let printed = timeout(BOUND, call).await.unwrap().unwrap();
    assert_eq!(printed.code, exit::REFUSED);
    assert!(!printed.err.contains("private") && printed.out.is_empty());
    let root = f.root.path().to_owned();
    let refused =
        tokio::task::spawn_blocking(move || cli(&root, "--host Studio task submit second later"));
    assert_eq!(
        timeout(BOUND, refused).await.unwrap().unwrap().code,
        exit::REFUSED
    );
    link.revoke();
    timeout(BOUND, f.serving).await.unwrap().unwrap().unwrap();
}

#[test]
fn replacing_a_forgotten_alias_cannot_silently_change_the_selected_device() {
    let root = tempfile::tempdir().unwrap();
    let store = Registry::open(root.path()).unwrap();
    assert!(store.reserve("../escape").is_err());
    let lease = store.reserve("Device").unwrap();
    assert!(store.reserve("Device").is_err());
    let mut record = registry::Record {
        name: "Device".into(),
        session: "a".repeat(64),
        client: crate::local::Scope::Tasks.id("a"),
        host: host(),
        online: true,
        notices: vec![],
    };
    store.save(&record).unwrap();
    store.select(&record).unwrap();
    assert!(store.get("@").unwrap().online);
    drop(lease);
    assert!(!store.get("@").unwrap().online);
    assert!(store.reserve("Device").is_err());
    store.forget("Device").unwrap();
    let _next = store.reserve("Device").unwrap();
    record.session = "b".repeat(64);
    store.save(&record).unwrap();
    assert!(store.get("@").is_err());
    assert!(store.get("Device").unwrap().online);
    record.host.expires = now();
    store.save(&record).unwrap();
    assert_eq!(store.get("Device").unwrap().status()["status"], "expired");
    for i in 0..110 {
        record.remember(Notice {
            id: format!("{i:032x}"),
            state: Status::Stopped,
            at: now(),
        });
    }
    assert_eq!(record.notices.len(), 100);
    assert_eq!(record.notices[0].id, format!("{:032x}", 109));
}

#[tokio::test(flavor = "current_thread")]
async fn a_full_backlog_waits_for_receipts_without_starving_role_updates() {
    let f = Fixture::listen();
    let (link, mut events) = f.online(host(), false).await;
    for n in 0..48 {
        assert!(link.notify(Notice {
            id: format!("{n:032x}"),
            state: Status::Completed,
            at: now()
        }));
    }
    assert!(link.role(Role::Status));
    wait_for(|| {
        f.registry
            .get("Studio")
            .is_ok_and(|r| r.host.role == Role::Status && r.notices.len() == 48)
    })
    .await;
    for n in 0..48 {
        assert!(
            matches!(timeout(BOUND,events.next()).await.unwrap(),Some(Event::Received(id)) if id==format!("{n:032x}"))
        );
    }
    let status = output(f.root.path(), "host status Studio");
    assert_eq!(status["status"], "connected");
    assert_eq!(
        cli(f.root.path(), "--host Studio memory list").code,
        exit::USAGE
    );
    link.revoke();
    timeout(BOUND, f.serving).await.unwrap().unwrap().unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn stop_during_an_unfinished_handshake_does_not_wait_for_its_timeout() {
    let f = Fixture::listen();
    let _socket = tokio::net::TcpStream::connect(f.pairing.offer.address)
        .await
        .unwrap();
    tokio::task::yield_now().await;
    f.stop.send(()).unwrap();
    timeout(Duration::from_secs(2), f.serving)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(f.registry.list().unwrap().is_empty());
}

#[test]
fn too_long_a_line_after_pairing_does_not_disable_stop() {
    let root = tempfile::tempdir().unwrap();
    let registry = Registry::open(root.path()).unwrap();
    let companion = Companion::bind(&registry, "Studio", "127.0.0.1:0".parse().unwrap()).unwrap();
    let pair = Pairing::prepare(&companion.offer.invitation()).unwrap();
    let answer = pair.answer();
    let mut prompts = Vec::new();
    let mut public = Vec::new();
    let input = std::io::Cursor::new(format!("{answer}\n{answer}\nstop\n"));
    let printed = command::listen(companion, &registry, input, &mut public, &mut prompts);
    assert_eq!(printed.code, 0);
    assert!(!String::from_utf8(prompts).unwrap().contains(&answer));
    assert_eq!(
        String::from_utf8(public).unwrap().trim(),
        pair.offer.invitation()
    );
}
