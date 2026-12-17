use super::*;
use crate::agents::{
    library::routines::{Automation, Limits, Repeat, Rule as Timing},
    model::tests::{Answer, Stand, stand},
    task::State,
};

fn listing() -> Answer {
    let bytes = json!({"data":[{"id":"local-maple","context_length":32768}]}).to_string();
    Answer::Send(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bytes}",
        bytes.len()
    ))
}
fn reply() -> Answer {
    events(&[
        json!({"choices":[{"delta":{"content":"A worker result."}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
    ])
}
fn held() -> Answer {
    Answer::Hold("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n".into())
}

fn connect(t: &Local, server: &Stand, cx: &mut TestAppContext) -> (Companion, String) {
    cx.executor().allow_parking();
    let mut device = Companion::start(
        t.dir.join("worker"),
        [
            "host",
            "work",
            "Studio",
            "127.0.0.1:0",
            &format!("{}/v1", server.base),
            "local-maple",
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    let id = t.a.update(cx, |v, cx| {
        v.set_threads(true, cx);
        v.set_remote(1, Some(RemoteOptions::default()), cx).unwrap();
        assert!(
            v.review_peer(1, &device.invitation, "Desk", Role::Member)
                .is_err()
        );
        let plan = v
            .review_peer(1, &device.invitation, "Desk", Role::Owner)
            .unwrap();
        assert!(plan.worker());
        assert!(plan.choices().is_empty());
        writeln!(device.commands, "{}", plan.answer()).unwrap();
        v.approve_peer(1, &plan, cx).unwrap()
    });
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| v.ready_workers(1).iter().any(|w| w.id == id))
    });
    (device, id)
}
fn orchard(original: Option<Pick>, project: Option<String>, memory: &str) -> Edit {
    Edit::Save {
        original,
        kind: Kind::Routine,
        name: "Orchard".into(),
        body: "What changed on the plan?".into(),
        memory: memory.into(),
        project,
    }
}

fn save(
    t: &Local,
    previous: Option<Pick>,
    project: Option<String>,
    memory: &str,
    cx: &mut TestAppContext,
) -> Pick {
    t.a.update(cx, |v, cx| {
        v.edit_library(1, "Default", orchard(previous, project, memory), cx)
            .unwrap()
            .unwrap()
    })
}

#[gpui::test]
fn no_desktop_model_needed_and_one_run_sends_only_the_reviewed_text(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let server = stand(vec![listing(), reply()]);
    let project = t.save(Kind::Project, "Studio", "Project facts only.", cx);
    t.save(Kind::Memory, "Separate", "Not included in this run", cx);
    let routine = save(&t, None, Some(project.id), "Turn all fruit labels blue", cx);
    let (device, id) = connect(&t, &server, cx);
    for (tool, args) in [
        ("guide", json!({})),
        ("task_list", json!({})),
        ("task_submit", json!({"text":"No","key":"none"})),
        ("channel_message", json!({})),
    ] {
        assert!(call(&t.a, &id, tool, args, cx).try_recv().unwrap().error);
    }
    let review = t.a.update(cx, |v, cx| {
        assert!(v.change_peer_role(1, &id, Role::Status, cx).is_err());
        assert!(v.set_peer_alerts(1, &id, true, cx).is_err());
        assert!(v.loop_accounts().is_empty());
        assert!(v.local_clients(1).is_empty());
        let review = v.review_worker_run(1, &routine, &id).unwrap();
        assert!(
            review.prompt.contains("Project facts only.")
                && review.prompt.contains("Turn all fruit labels blue")
        );
        assert!(!review.prompt.contains("Not included"));
        assert_eq!(server.seen.lock().unwrap().len(), 1);
        assert!(v.schedule(1, &routine.id).is_none());
        let mut altered = review.clone();
        altered.prompt.push_str(" Unreviewed extra text.");
        assert!(v.approve_worker_run(1, &altered, cx).is_err());
        assert!(v.schedule(1, &routine.id).is_none());
        v.approve_worker_run(1, &review, cx).unwrap();
        assert!(v.approve_worker_run(1, &review, cx).is_err());
        assert!(v.loop_accounts().is_empty());
        assert!(v.worker_busy(&id));
        assert!(v.check_worker(1, &id, cx).is_err());
        assert!(v.ready_workers(1).is_empty());
        assert!(v.task("task-1").unwrap().worker_run());
        assert!(
            v.send_from_composer("task-1", "more", "", vec![], false, cx)
                .is_err()
        );
        review
    });
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            !v.worker_busy(&id)
                && v.routine_runs(1, &routine.id)
                    .first()
                    .is_some_and(|r| r.text == "A worker result.")
        })
    });
    t.a.update(cx, |v, cx| {
        v.reply("task-1", "Please send again", cx);
        assert!(
            v.send_from_composer("task-1", "Another follow-up", "", vec![], false, cx)
                .is_err()
        );
        assert!(matches!(
            v.task("task-1").unwrap().state,
            State::Done { .. }
        ));
        assert!(v.review_worker_run(1, &routine, &id).is_err());
        assert_eq!(v.schedule(1, &routine.id).unwrap().runs.len(), 1);
        assert_eq!(
            v.routine_runs(1, &routine.id)[0].source.as_deref(),
            Some("Worker Studio")
        );
        assert!(!v.revoke_local(3, &id, cx));
        assert!(v.revoke_local(1, &id, cx));
        let activity = format!("{:?}", v.log);
        assert!(activity.contains("worker_run"));
        for text in ["Turn all fruit", "A worker result.", "local-maple", &id] {
            assert!(!activity.contains(text));
        }
        assert_eq!(v.routine_runs(1, &routine.id)[0].label, "Completed");
        let usage = v.usage();
        let mut rows = usage.rows();
        let (row, counts) = rows.next().unwrap();
        assert_eq!(row.target, ("paired-worker".into(), "local-maple".into()));
        assert_eq!(counts.calls, 1);
        assert!(rows.next().is_none());
        let run = v.routine_usage(1, ["task-1"].into_iter());
        assert_eq!(run.get("task-1"), Some(&(*counts, None)));
        assert!(v.routine_usage(3, ["task-1"].into_iter()).is_empty());
        assert!(!v.follows_routine_failure(1, "task-1"));
    });
    device.finish(cx);
    let sent = server.seen.lock().unwrap();
    assert_eq!(sent.len(), 2);
    let body: Value = serde_json::from_str(&sent[1].body).unwrap();
    assert_eq!(body["messages"][0]["content"], review.instructions());
    assert_eq!(body["messages"][1]["content"], review.prompt);
    assert!(body.get("tools").is_none());
    assert!(!sent[1].head.contains("authorization"));
}

#[gpui::test]
fn worker_consent_changes_with_profile_prompt_status_and_rules(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let server = stand(vec![listing(), listing()]);
    let (device, id) = connect(&t, &server, cx);
    let original = save(&t, None, None, "original", cx);
    let first =
        t.a.read_with(cx, |v, _| v.review_worker_run(1, &original, &id).unwrap());
    t.b.front.set(Some(3));
    t.a.update(cx, |v, cx| {
        assert!(v.ready_workers(1).is_empty());
        assert!(v.ready_workers(3).is_empty());
        assert!(v.approve_worker_run(1, &first, cx).is_err());
        assert!(v.check_worker(3, &id, cx).is_err());
    });
    t.b.front.set(Some(1));
    t.a.update(cx, |v, cx| v.check_worker(1, &id, cx).unwrap());
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| !v.ready_workers(1).is_empty())
    });
    let updated = t.a.update(cx, |v, cx| {
        assert!(v.approve_worker_run(1, &first, cx).is_err());
        v.review_worker_run(1, &original, &id).unwrap()
    });
    let revised = save(&t, Some(original), None, "revised", cx);
    t.a.update(cx, |v, cx| {
        assert!(v.approve_worker_run(1, &updated, cx).is_err());
        let review = v.review_worker_run(1, &revised, &id).unwrap();
        let rule = Rule::new("worker_run", Decision::Deny).unwrap();
        v.save_rule(rule.clone(), false, cx).unwrap();
        assert!(v.approve_worker_run(1, &review, cx).is_err());
        v.save_rule(rule, true, cx).unwrap();
    });
    let sensitive = "Test number 4111 1111 1111 1111";
    t.a.update(cx, |v, cx| {
        let edit = orchard(Some(revised.clone()), None, sensitive);
        assert!(v.edit_library(1, "Default", edit, cx).is_err());
        assert!(v.review_worker_run(1, &revised, &id).is_ok());
    });
    let path = t.dir.join("PersonalLibrary");
    let mut legacy: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let memory = &mut legacy["profiles"]["Default"]["items"][0]["current"]["memory"];
    assert_eq!(memory.as_str(), Some("revised"));
    *memory = json!(sensitive);
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    t.a.update(cx, |v, cx| {
        v.library = crate::agents::library::Library::new(Some(&t.dir));
        let item = &v.library(1).unwrap()[0];
        assert_eq!(item.pick(), revised);
        assert_eq!(item.current.memory, sensitive);
        assert!(v.review_worker_run(1, &revised, &id).is_err());
        assert!(v.schedule(1, &revised.id).is_none());
        assert!(v.revoke_local(1, &id, cx));
        assert!(v.task("task-1").is_none());
    });
    device.finish(cx);
    assert_eq!(server.seen.lock().unwrap().len(), 2);
}

#[gpui::test]
fn lock_stops_inflight_work_keeps_the_local_schedule_and_counts_the_run(cx: &mut TestAppContext) {
    let (t, _, _local) = jobs::setup(false, events(&[]), cx);
    let server = stand(vec![listing(), held()]);
    let pick = save(&t, None, None, "", cx);
    let original = t.a.update(cx, |v, cx| {
        let model = v.routine_models().into_iter().next().unwrap();
        v.set_schedule(
            1,
            &pick,
            Some(Automation {
                rule: Timing {
                    repeat: Repeat::Interval,
                    at: "60".into(),
                    utc: false,
                },
                model: model.clone(),
                project: None,
                limits: Limits {
                    per_day: 1,
                    minutes: 1,
                },
            }),
            cx,
        )
        .unwrap();
        (model, v.schedule(1, &pick.id).unwrap().next)
    });
    let (device, id) = connect(&t, &server, cx);
    let mut sender = Companion::listen(t.dir.join("other"), "Laptop");
    t.a.update(cx, |v, cx| {
        let peer = v
            .review_peer(1, &sender.invitation, "Desk", Role::Owner)
            .unwrap();
        writeln!(sender.commands, "{}", peer.answer()).unwrap();
        v.approve_peer(1, &peer, cx).unwrap();
    });
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.peer_rows(1)
                .iter()
                .filter(|p| p.state == ConnectionState::Online)
                .count()
                == 2
        })
    });
    t.a.update(cx, |v, cx| {
        let review = v.review_worker_run(1, &pick, &id).unwrap();
        v.approve_worker_run(1, &review, cx).unwrap();
        assert_eq!(v.loop_accounts().len(), 1);
    });
    until(cx, |_| server.seen.lock().unwrap().len() == 2);
    t.a.update(cx, |v, cx| {
        v.revoke_local_clients(cx);
        assert!(v.ready_workers(1).is_empty());
        assert!(!v.worker_busy(&id));
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        let state = v.schedule(1, &pick.id).unwrap();
        assert!(!state.attention);
        assert_eq!(state.model, original.0);
        assert_eq!(state.next, original.1);
        assert_eq!(state.runs.len(), 1);
        assert!(v.review_worker_run(1, &pick, &id).is_err());
    });
    device.finish(cx);
    sender.finish(cx);
}

#[gpui::test]
fn losing_a_busy_worker_reports_an_interruption_instead_of_a_user_stop(cx: &mut TestAppContext) {
    let t = Local::new(cx);
    let server = stand(vec![listing(), held()]);
    let routine = save(&t, None, None, "", cx);
    let (mut device, id) = connect(&t, &server, cx);
    t.a.update(cx, |v, cx| {
        let plan = v.review_worker_run(1, &routine, &id).unwrap();
        v.approve_worker_run(1, &plan, cx).unwrap();
    });
    until(cx, |_| server.seen.lock().unwrap().len() == 2);
    writeln!(device.commands, "stop").unwrap();
    device.finish(cx);
    until(cx, |cx| t.a.read_with(cx, |v, _| !v.worker_busy(&id)));
    t.a.read_with(cx, |v, _| {
        let state = &v.task("task-1").unwrap().state;
        assert!(matches!(state, State::Failed { .. }), "{state:?}");
        assert!(v.ready_workers(1).is_empty());
        assert_eq!(v.schedule(1, &routine.id).unwrap().runs.len(), 1);
    });
    assert_eq!(server.seen.lock().unwrap().len(), 2);
}

#[gpui::test]
fn no_task_space_leaves_the_limit_and_the_worker_available_for_a_new_review(
    cx: &mut TestAppContext,
) {
    let t = Local::new(cx);
    let server = stand(vec![listing(), reply()]);
    let routine = save(&t, None, None, "", cx);
    let (device, id) = connect(&t, &server, cx);
    t.a.update(cx, |v, cx| {
        let plan = v.review_worker_run(1, &routine, &id).unwrap();
        t.b.refuse_task_space.set(true);
        assert!(v.approve_worker_run(1, &plan, cx).is_err());
        assert!(v.schedule(1, &routine.id).is_none());
        assert_eq!(v.ready_workers(1).len(), 1);
        assert_eq!(v.usage().rows().count(), 0);
        assert_eq!(server.seen.lock().unwrap().len(), 1);
        t.b.refuse_task_space.set(false);
        let fresh = v.review_worker_run(1, &routine, &id).unwrap();
        v.approve_worker_run(1, &fresh, cx).unwrap();
    });
    until(cx, |cx| t.a.read_with(cx, |v, _| !v.worker_busy(&id)));
    t.a.update(cx, |v, cx| {
        assert_eq!(v.schedule(1, &routine.id).unwrap().runs.len(), 1);
        assert_eq!(v.routine_runs(1, &routine.id)[0].text, "A worker result.");
        v.close_local_clients(cx);
        assert!(v.peer_rows(1).is_empty());
    });
    device.finish(cx);
    assert_eq!(server.seen.lock().unwrap().len(), 2);
}
