use super::super::looped::{account, listing, until};
use super::*;
use crate::agents::{
    model::tests::{Answer, Stand, events, stand},
    personal::{Source, Storage},
    task::State,
};

pub(super) fn setup(save: bool, answer: Answer, cx: &mut TestAppContext) -> (Local, Reader, Stand) {
    cx.executor().allow_parking();
    let t = Local::new(cx);
    let server = stand(vec![listing(), answer]);
    let setup = account(&server);
    let reader = t.a.update(cx, |v, cx| {
        v.set_threads(true, cx);
        v.tasks.personal.sources.push(Source {
            id: setup.id.clone(),
            name: "Fixture".into(),
            wire: setup.wire,
            base: server.base.clone(),
            models: setup.models.clone(),
            storage: Storage::None,
        });
        v.tasks.personal.preferred = Some((setup.id.clone(), "fake-1".into()));
        v.tasks.accounts.push(setup);
        let access = v.task_access_choice(save).unwrap();
        v.grant_client(
            1,
            "Default",
            "Terminal fixture",
            Scope::Tasks,
            Some(access),
            cx,
        )
        .unwrap()
    });
    (t, reader, server)
}

fn grant_and_start(t: &Local, client: &Reader, cx: &mut TestAppContext) -> String {
    let params = json!({"key":"abc","text":"Follow the orange gourd"});
    let pending = call(&t.a, &client.id, "task_submit", params.clone(), cx);
    let review = t.one(client, cx);
    assert_eq!(review.confirm, "Start task");
    assert!(review.detail.contains("orange gourd") && review.detail.contains("Fixture"));
    let same = t.list(client, "task_submit", params.clone(), cx);
    assert_eq!(same["outcome"], "review");
    assert_eq!(review.id, t.one(client, cx).id);
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, true, cx));
    let created = pending.try_recv().unwrap();
    assert!(!created.error, "{}", created.text);
    let result: Value = serde_json::from_str(&created.text).unwrap();
    let handle = result["id"].as_str().unwrap();
    assert!(handle.starts_with("job-"));
    assert_eq!(same["id"], handle);
    assert_eq!(t.list(client, "task_submit", params, cx)["id"], handle);
    assert_eq!(
        t.list(
            client,
            "task_submit",
            json!({"key":"abc","text":"New question"}),
            cx
        )["outcome"],
        "conflict"
    );
    handle.to_owned()
}

#[gpui::test]
fn task_output_requires_consent_and_the_temporary_task_leaves_no_history(cx: &mut TestAppContext) {
    let (t, client, server) = setup(
        false,
        events(&[json!({"say":"A pumpkin"}), json!({"done":"stop"})]),
        cx,
    );
    let handle = grant_and_start(&t, &client, cx);
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.task("task-1")
                .is_some_and(|t| matches!(t.state, State::Done { .. }))
        })
    });
    let arg = json!({"id":handle});
    let listing = t.list(&client, "task_list", json!({}), cx);
    assert_eq!(listing["tasks"].as_array().unwrap().len(), 1);
    assert!(!listing.to_string().contains("pumpkin"));
    let read = call(&t.a, &client.id, "task_read", arg.clone(), cx);
    let prompt = t.one(&client, cx);
    assert_eq!(prompt.confirm, "Share once");
    assert!(prompt.detail.contains("A pumpkin"));
    t.a.update(cx, |v, cx| {
        assert!(v.task("task-1").unwrap().temporary);
        assert!(v.tasks.kept.of("task-1").is_none());
        assert!(v.take_ended(cx).is_empty());
        v.answer_tool_in(1, prompt.id, true, cx)
    });
    assert!(read.try_recv().unwrap().text.contains("A pumpkin"));
    assert_eq!(server.seen.lock().unwrap().len(), 2);
    let other = t.grant(Scope::Skills, cx);
    assert!(
        call(&t.a, &other.id, "task_read", arg.clone(), cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.b.front.set(Some(3));
    assert!(
        call(&t.a, &client.id, "task_status", arg, cx)
            .try_recv()
            .unwrap()
            .error
    );
    t.b.front.set(Some(1));
    t.a.update(cx, |v, cx| {
        assert!(v.revoke_local(1, &client.id, cx));
        assert!(v.task("task-1").is_none());
        let shown = format!("{:?}", v.inspect_activity("Default"));
        for leak in [
            "orange gourd",
            "pumpkin",
            "Terminal fixture",
            &client.id,
            &handle,
        ] {
            assert!(!shown.contains(leak));
        }
    });
}

#[gpui::test]
fn retrying_a_failed_first_turn_reviews_the_original_prompt_and_never_resends_on_decline(
    cx: &mut TestAppContext,
) {
    let (t, client, server) = setup(
        false,
        Answer::Send(
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ),
        cx,
    );
    let id = grant_and_start(&t, &client, cx);
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.task("task-1")
                .is_some_and(|t| matches!(t.state, State::Failed { .. }))
        })
    });
    let retry = call(&t.a, &client.id, "task_resume", json!({"id":id}), cx);
    let review = t.one(&client, cx);
    assert_eq!(review.confirm, "Retry task");
    assert!(
        review
            .detail
            .contains("Last message:\nFollow the orange gourd")
    );
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, false, cx));
    assert!(retry.try_recv().unwrap().error);
    assert_eq!(server.seen.lock().unwrap().len(), 2);
}

#[gpui::test]
fn review_is_bound_to_the_route_and_cancelled_when_the_connection_closes(cx: &mut TestAppContext) {
    let (t, client, server) = setup(false, events(&[]), cx);
    let args = json!({"key":"k","text":"Take one"});
    let ask = call(&t.a, &client.id, "task_submit", args.clone(), cx);
    let review = t.one(&client, cx);
    t.a.update(cx, |v, cx| {
        v.tasks.personal.preferred = Some(("fake-key".into(), "fake-2".into()));
        v.answer_tool_in(1, review.id, true, cx);
        assert!(v.task("task-1").is_none());
        v.tasks.personal.preferred = Some(("fake-key".into(), "fake-1".into()));
    });
    assert!(ask.try_recv().unwrap().error);
    let pending = call(&t.a, &client.id, "task_submit", args.clone(), cx);
    t.a.update(cx, |v, cx| {
        v.cancel_local_connection(&client.id, 1, cx);
        assert!(v.tool_reviews(None).is_empty());
        assert!(v.task("task-1").is_none());
        v.save_rule(Rule::new("task_*", Decision::Deny).unwrap(), false, cx)
            .unwrap();
    });
    assert!(pending.try_recv().unwrap().error);
    assert!(
        call(&t.a, &client.id, "task_submit", args, cx)
            .try_recv()
            .unwrap()
            .error
    );
    assert_eq!(server.seen.lock().unwrap().len(), 1);
}

#[gpui::test]
fn active_jobs_survive_idle_expiry_and_stop_on_revoke_without_losing_a_saved_task(
    cx: &mut TestAppContext,
) {
    let (t, client, _server) = setup(true, Answer::Hang, cx);
    let handle = grant_and_start(&t, &client, cx);
    let id = json!({"id":handle});
    t.a.update(cx, |v, _| {
        v.local_access.expire(&client.id);
        assert!(v.local_active(&client.id));
        assert!(v.tasks.kept.of("task-1").is_some());
    });
    assert_eq!(
        t.list(&client, "task_wait", json!({"id":handle,"seconds":0}), cx)["outcome"],
        "timeout"
    );
    for tool in ["task_archive", "task_delete", "task_resume"] {
        assert_eq!(t.list(&client, tool, id.clone(), cx)["outcome"], "active");
    }
    let waiting = call(&t.a, &client.id, "task_wait", id, cx);
    assert!(waiting.try_recv().is_err());
    t.a.update(cx, |v, cx| {
        v.cancel_local_connection(&client.id, 1, cx);
        assert_eq!(v.task("task-1").unwrap().state, State::Working);
        assert!(v.revoke_local(1, &client.id, cx));
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        assert!(v.tasks.kept.of("task-1").is_some());
    });
}

#[gpui::test]
fn ask_rules_keep_one_real_approval_and_follow_the_current_wait_status(cx: &mut TestAppContext) {
    let (t, client, _server) = setup(false, Answer::Hang, cx);
    let params = json!({"key":"same","text":"Synthetic orchard"});
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("task_*", Decision::Ask).unwrap(), false, cx)
            .unwrap()
    });
    let first = call(&t.a, &client.id, "task_submit", params.clone(), cx);
    let review = t.one(&client, cx);
    let same = t.list(&client, "task_submit", params, cx);
    assert_eq!(same["outcome"], "review");
    let other = t.list(
        &client,
        "task_submit",
        json!({"key":"next","text":"Different task"}),
        cx,
    );
    assert_eq!(other["outcome"], "active");
    assert_eq!(t.one(&client, cx).id, review.id);
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, true, cx));
    let created = first.try_recv().unwrap();
    assert!(!created.error, "{}", created.text);
    assert_eq!(
        serde_json::from_str::<Value>(&created.text).unwrap()["id"],
        same["id"]
    );
    let waiting = call(
        &t.a,
        &client.id,
        "task_wait",
        json!({"id":same["id"],"seconds":20}),
        cx,
    );
    let review = t.one(&client, cx);
    assert_eq!(review.confirm, "Allow once");
    t.a.update(cx, |v, cx| {
        v.stop_task("task-1", cx);
        v.answer_tool_in(1, review.id, true, cx);
    });
    let answer = waiting.try_recv().unwrap();
    assert!(!answer.error, "{}", answer.text);
    assert_eq!(
        serde_json::from_str::<Value>(&answer.text).unwrap()["outcome"],
        "cancelled"
    );
}

#[gpui::test]
fn excluding_the_profile_revokes_its_task_grant_and_answers_waiters(cx: &mut TestAppContext) {
    let (t, client, _server) = setup(false, Answer::Hang, cx);
    t.b.profile_list
        .borrow_mut()
        .extend([(1, "Default", "Home"), (3, "Work", "Work")]);
    let handle = grant_and_start(&t, &client, cx);
    let other = t.grant(Scope::Skills, cx);
    let waiting = call(&t.a, &client.id, "task_wait", json!({"id":handle}), cx);
    assert!(matches!(waiting.try_recv(), Err(mpsc::TryRecvError::Empty)));
    t.a.update(cx, |v, cx| {
        v.set_profile_allowed(crate::agents::profiles::THREADS, "Default", false, cx);
        assert!(v.task("task-1").is_none());
        assert!(v.check_local_scope(1, Scope::Tasks).is_err());
        assert!(!v.local_active(&client.id));
        assert!(v.local_active(&other.id));
    });
    let result = waiting.try_recv().unwrap();
    assert!(result.error);
    assert_eq!(result.text, DISABLED);
}

#[gpui::test]
fn temporary_tasks_cannot_be_promoted_or_given_context_by_the_composer(cx: &mut TestAppContext) {
    let (t, client, _server) = setup(false, Answer::Hang, cx);
    grant_and_start(&t, &client, cx);
    t.a.update(cx, |v, cx| {
        v.stop_task("task-1", cx);
        assert!(
            v.organize(
                1,
                "task-1",
                crate::agents::task::Organization::Pin(true),
                cx
            )
            .is_err()
        );
        let reply = v.send_from_composer(
            "task-1",
            "Follow-up",
            "private fixture",
            Vec::new(),
            false,
            cx,
        );
        assert!(reply.unwrap_err().contains("text only"));
        v.dismiss_task("task-1", cx);
        assert_eq!(
            v.restore_task(Some("task-1"), cx).as_deref(),
            Some("task-1")
        );
        let task = v.task("task-1").unwrap();
        assert!(task.labels.listed && !task.labels.saved);
        assert!(v.tasks.kept.of("task-1").is_none());
    });
}
