use super::super::looped::until;
use super::*;
use crate::agents::local_access::{ConnectionState, RemoteOptions, Route};
use crate::agents::model::tests::events;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use woven_agents::peer::{self, Role};

mod messages;
mod workers;

struct Companion {
    commands: UnixStream,
    invitation: String,
    finished: std::thread::JoinHandle<i32>,
}
impl Companion {
    fn listen(root: PathBuf, name: &str) -> Self {
        Self::start(
            root,
            ["host", "listen", name, "127.0.0.1:0"]
                .map(str::to_owned)
                .to_vec(),
        )
    }
    fn start(root: PathBuf, words: Vec<String>) -> Self {
        let (commands, input) = UnixStream::pair().unwrap();
        let (output, invitation) = UnixStream::pair().unwrap();
        invitation
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let finished = std::thread::spawn(move || {
            peer::run(&root, &words, input, output, std::io::sink()).code
        });
        let mut line = String::new();
        BufReader::new(invitation).read_line(&mut line).unwrap();
        peer::Offer::parse(&line).expect("a valid pairing invitation");
        Self {
            commands,
            invitation: line,
            finished,
        }
    }
    fn finish(self, cx: &mut TestAppContext) {
        until(cx, |_| self.finished.is_finished());
        assert_eq!(self.finished.join().unwrap(), 0);
    }
}

#[gpui::test]
fn pairing_is_disabled_until_chosen_and_rechecks_profile_permission_model_and_owner(
    cx: &mut TestAppContext,
) {
    let (t, local, _server) = jobs::setup(false, events(&[]), cx);
    let mut device = Companion::listen(t.dir.join("paired"), "Laptop");
    let proposal = t.a.update(cx, |v, cx| {
        assert_eq!(v.remote_options(1), None);
        assert!(
            v.review_peer(1, &device.invitation, "Desk", Role::Owner)
                .is_err()
        );
        v.set_remote(1, Some(RemoteOptions::default()), cx).unwrap();
        assert!(
            v.review_peer(1, &device.invitation, "Desk", Role::Member)
                .is_err()
        );
        v.review_peer(1, &device.invitation, "Desk", Role::Owner)
            .unwrap()
    });
    t.b.front.set(Some(3));
    t.a.update(cx, |v, cx| {
        assert!(v.remote_options(3).is_none());
        assert!(v.approve_peer(1, &proposal, cx).is_err());
        assert!(v.approve_peer(3, &proposal, cx).is_err());
    });
    t.b.front.set(Some(1));
    let id = t.a.update(cx, |v, cx| {
        let preferred = v.tasks.personal.preferred.take();
        assert!(v.approve_peer(1, &proposal, cx).is_err());
        v.tasks.personal.preferred = preferred;
        v.set_remote(1, None, cx).unwrap();
        assert!(v.approve_peer(1, &proposal, cx).is_err());
        v.set_remote(1, Some(RemoteOptions::default()), cx).unwrap();
        writeln!(device.commands, "{}", proposal.answer()).unwrap();
        v.approve_peer(1, &proposal, cx).unwrap()
    });
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.peer_rows(1)
                .iter()
                .any(|r| r.id == id && r.state == ConnectionState::Online)
        })
    });
    t.a.update(cx, |v, cx| {
        assert_eq!(v.local_clients(1), [local.clone()]);
        assert!(
            !v.tokens
                .lock()
                .unwrap()
                .values()
                .any(|client| client == &id)
        );
        assert!(v.approve_peer(1, &proposal, cx).is_err());
        assert!(v.change_peer_role(1, &id, Role::Member, cx).is_err());
        assert!(v.set_peer_alerts(1, &id, true, cx).is_err());
    });
    t.b.front.set(Some(3));
    assert!(
        call(&t.a, &id, "task_list", json!({}), cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.a.update(cx, |v, cx| {
        assert!(!v.revoke_local(3, &id, cx));
        assert!(v.peer_rows(3).is_empty());
        assert!(v.peer_rows(1).is_empty());
        assert!(v.change_peer_role(3, &id, Role::Member, cx).is_err());
    });
    t.b.front.set(Some(1));
    t.a.update(cx, |v, cx| {
        v.set_remote(1, None, cx).unwrap();
        assert!(v.peer_rows(1).is_empty());
        assert!(v.local_active(&local.id));
        assert!(!v.local_active(&id));
    });
    assert_eq!(
        t.list(&local, "task_list", json!({}), cx),
        json!({"tasks":[]})
    );
    device.finish(cx);
}

#[gpui::test]
fn pausing_changing_roles_and_locking_cancel_pending_reviews_without_running_a_prompt(
    cx: &mut TestAppContext,
) {
    let (t, _local, _server) = jobs::setup(false, events(&[]), cx);
    let mut helper = Companion::listen(t.dir.join("paired"), "Counter");
    let id = t.a.update(cx, |v, cx| {
        v.set_remote(
            1,
            Some(RemoteOptions {
                members: true,
                route: Route::Latest,
            }),
            cx,
        )
        .unwrap();
        let review = v
            .review_peer(1, &helper.invitation, "Work", Role::Owner)
            .unwrap();
        writeln!(helper.commands, "{}", review.answer()).unwrap();
        v.approve_peer(1, &review, cx).unwrap()
    });
    let online = |cx: &mut TestAppContext| {
        t.a.read_with(cx, |v, _| {
            v.peer_rows(1)
                .iter()
                .any(|r| r.state == ConnectionState::Online)
        })
    };
    until(cx, online);
    let args = json!({"text":"Private request example","key":"first"});
    let pending = call(&t.a, &id, "task_submit", args.clone(), cx);
    t.a.update(cx, |v, cx| {
        assert_eq!(v.tool_reviews_in(1, Some(&id)).len(), 1);
        v.pause_peer(1, &id, cx).unwrap();
        assert!(v.tool_reviews_in(1, Some(&id)).is_empty());
        v.connect_peer(1, &id, cx).unwrap();
    });
    assert!(pending.try_recv().unwrap().error);
    until(cx, online);
    let pending = call(&t.a, &id, "task_submit", args.clone(), cx);
    t.a.update(cx, |v, cx| {
        assert_eq!(v.tool_reviews_in(1, Some(&id)).len(), 1);
        v.change_peer_role(1, &id, Role::Status, cx).unwrap();
        assert!(v.tool_reviews_in(1, Some(&id)).is_empty());
    });
    assert!(pending.try_recv().unwrap().error);
    assert!(
        call(&t.a, &id, "task_submit", args.clone(), cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.a.update(cx, |v, cx| {
        v.change_peer_role(1, &id, Role::Member, cx).unwrap()
    });
    let last = call(&t.a, &id, "task_submit", args, cx);
    t.a.update(cx, |v, cx| {
        assert_eq!(v.tool_reviews_in(1, Some(&id)).len(), 1);
        v.revoke_local_clients(cx);
        assert!(v.remote_options(1).is_none());
        assert!(v.peer_rows(1).is_empty());
        assert!(v.task("task-1").is_none());
        let activity = format!("{:?}", v.log);
        for private in ["Private request example", "Counter", &id] {
            assert!(!activity.contains(private));
        }
    });
    assert!(last.try_recv().unwrap().error);
    helper.finish(cx);
}

#[gpui::test]
fn latest_never_falls_back_to_an_older_sender_and_full_alert_queue_recovers_once(
    cx: &mut TestAppContext,
) {
    let (t, _local, _server) = jobs::setup(false, events(&[]), cx);
    let root = t.dir.join("companions");
    let mut first = Companion::listen(root.clone(), "Laptop");
    let mut second = Companion::listen(root.clone(), "Tablet");
    let mut settings = RemoteOptions {
        members: true,
        route: Route::Latest,
    };
    let (one, two) = t.a.update(cx, |v, cx| {
        v.set_remote(1, Some(settings), cx).unwrap();
        let laptop = v
            .review_peer(1, &first.invitation, "Desk", Role::Owner)
            .unwrap();
        writeln!(first.commands, "{}", laptop.answer()).unwrap();
        let one = v.approve_peer(1, &laptop, cx).unwrap();
        assert!(
            v.review_peer(1, &second.invitation, "Desk", Role::Owner)
                .is_err()
        );
        let tablet = v
            .review_peer(1, &second.invitation, "Desk", Role::Member)
            .unwrap();
        writeln!(second.commands, "{}", tablet.answer()).unwrap();
        let two = v.approve_peer(1, &tablet, cx).unwrap();
        (one, two)
    });
    let online = |cx: &mut TestAppContext| {
        t.a.read_with(cx, |v, _| {
            v.peer_rows(1)
                .iter()
                .filter(|r| r.state == ConnectionState::Online && r.pending == 0)
                .count()
                == 2
        })
    };
    until(cx, online);
    t.a.update(cx, |v, cx| {
        assert!(v.change_peer_role(1, &two, Role::Owner, cx).is_err());
        let model = v.task_access_choice(false).unwrap();
        let local = v
            .grant_client(1, "Default", "Laptop", Scope::Tasks, Some(model), cx)
            .unwrap();
        assert!(v.local_clients(1).contains(&local));
        v.set_peer_alerts(1, &one, true, cx).unwrap();
        v.peer_sent(&one);
        v.peer_sent(&two);
        assert!(!v.route_peer_notice("Default", peer::Status::Completed));
        assert!(!v.route_peer_notice("Work", peer::Status::Completed));
        v.set_peer_alerts(1, &two, true, cx).unwrap();
        v.pause_peer(1, &two, cx).unwrap();
        for _ in 0..53 {
            assert!(v.route_peer_notice("Default", peer::Status::Completed));
        }
        let rows = v.peer_rows(1);
        assert_eq!(rows[0].pending, 0);
        assert_eq!(rows[1].pending, 48);
        v.connect_peer(1, &two, cx).unwrap();
    });
    until(cx, online);
    let history = |name: &str| {
        let printed = peer::run(
            &root,
            &["host".to_owned(), "alerts".to_owned(), name.to_owned()],
            std::io::empty(),
            std::io::sink(),
            std::io::sink(),
        );
        assert_eq!(printed.code, 0);
        serde_json::from_str::<Value>(&printed.out).unwrap()["alerts"]
            .as_array()
            .unwrap()
            .clone()
    };
    assert!(history("Laptop").is_empty());
    let saved = history("Tablet");
    assert_eq!(saved.len(), 48);
    assert!(saved.iter().all(|n| n.as_object().unwrap().len() == 3
        && n["at"].is_number()
        && n["state"] == "completed"
        && n["id"].as_str().unwrap().len() == 32));
    t.a.update(cx, |v, cx| {
        v.pause_peer(1, &two, cx).unwrap();
        settings.route = Route::All;
        v.set_remote(1, Some(settings), cx).unwrap();
        assert!(v.route_peer_notice("Default", peer::Status::Stopped));
        settings.route = Route::Off;
        v.set_remote(1, Some(settings), cx).unwrap();
        assert!(v.peer_rows(1).iter().all(|r| !r.alerts && r.pending == 0));
        v.connect_peer(1, &two, cx).unwrap();
    });
    until(cx, online);
    assert_eq!(history("Tablet"), saved);
    t.a.update(cx, |v, cx| {
        settings.members = false;
        v.set_remote(1, Some(settings), cx).unwrap();
        assert!(v.local_active(&one));
        assert!(!v.local_active(&two));
        v.set_threads(false, cx);
        assert!(v.remote_options(1).is_none());
        assert!(v.peer_rows(1).is_empty());
    });
    first.finish(cx);
    second.finish(cx);
}
