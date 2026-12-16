use super::*;
use crate::agents::task::State;
use woven_agents::peer::message::TOOL;

fn connect(t: &Local, extra: bool, cx: &mut TestAppContext) -> (Companion, String) {
    let mut device = Companion::listen(t.dir.join("paired"), "Laptop");
    let id = t.a.update(cx, |v, cx| {
        v.set_remote(1, Some(RemoteOptions::default()), cx).unwrap();
        let mut plan = v
            .review_peer(1, &device.invitation, "Office", Role::Owner)
            .unwrap();
        assert_eq!(plan.choices(), ["fake-2"]);
        assert!(plan.require_mentions && !plan.allow_models);
        plan.allow_models = extra;
        plan.require_mentions = !extra;
        writeln!(device.commands, "{}", plan.answer()).unwrap();
        v.approve_peer(1, &plan, cx).unwrap()
    });
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.peer_rows(1)
                .iter()
                .any(|r| r.id == id && r.state == ConnectionState::Online)
        })
    });
    (device, id)
}
fn packet(n: usize, text: &str) -> Value {
    json!({"kind":"direct","bot":"desk","thread":"alpha","sender":"Laptop","id":format!("item-{n}"),"author":"human","text":text})
}
fn msg(t: &Local, id: &str, data: Value, cx: &mut TestAppContext) -> Value {
    let result = call(&t.a, id, TOOL, data, cx).try_recv().unwrap();
    assert!(!result.error, "{}", result.text);
    serde_json::from_str(&result.text).unwrap()
}
fn decide(t: &Local, id: &str, allow: bool, cx: &mut TestAppContext) -> String {
    t.a.update(cx, |v, cx| {
        let reviews = v.tool_reviews_in(1, Some(id));
        assert_eq!(reviews.len(), 1);
        v.answer_tool_in(1, reviews[0].id, allow, cx);
        reviews[0].detail.to_string()
    })
}
fn disconnect(t: &Local, dev: Companion, cx: &mut TestAppContext) {
    t.a.update(cx, |v, cx| v.set_remote(1, None, cx).unwrap());
    dev.finish(cx);
}

#[gpui::test]
fn one_review_per_delivery_tracks_the_exact_model_effort_and_conversation(cx: &mut TestAppContext) {
    let (t, local, server) = jobs::setup(
        false,
        events(&[json!({"say":"A pumpkin"}), json!({"done":"stop"})]),
        cx,
    );
    let (dev, id) = connect(&t, true, cx);
    assert!(
        call(&t.a, &local.id, TOOL, packet(1, "/status"), cx)
            .try_recv()
            .unwrap()
            .error
    );
    let send = packet(2, "Describe the leaves");
    let pending = call(&t.a, &id, TOOL, send.clone(), cx);
    assert_eq!(msg(&t, &id, send.clone(), cx)["outcome"], "review");
    assert_eq!(
        msg(&t, &id, packet(2, "A different request"), cx)["outcome"],
        "conflict"
    );
    assert_eq!(
        msg(&t, &id, packet(3, "Unrelated second request"), cx)["outcome"],
        "active"
    );
    assert_eq!(msg(&t, &id, packet(4, "/model 2"), cx)["model"], "fake-2");
    let first = decide(&t, &id, true, cx);
    assert!(first.contains("Describe the leaves") && first.contains("@desk"));
    assert!(pending.try_recv().unwrap().error);
    let receipt = msg(&t, &id, send, cx);
    assert_eq!(receipt, json!({"outcome":"refused","duplicate":true}));
    let second = call(
        &t.a,
        &id,
        TOOL,
        packet(5, "Should be stale after reset"),
        cx,
    );
    assert_eq!(msg(&t, &id, packet(6, "/new"), cx)["state"], "new");
    decide(&t, &id, true, cx);
    assert!(second.try_recv().unwrap().error);
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    assert_eq!(
        msg(&t, &id, packet(7, "/model fake-1"), cx)["model"],
        "fake-1"
    );
    assert_eq!(
        msg(&t, &id, packet(8, "/effort deep"), cx)["effort"],
        "deep"
    );
    let mut pkt = packet(9, "@desk Study the label");
    pkt["kind"] = json!("group");
    pkt["attachments"] = json!([{"name":"Sample.md","text":"Local marker for leaves."}]);
    let mut old = packet(10, "Anonymous old post");
    old["kind"] = json!("group");
    assert_eq!(msg(&t, &id, old.clone(), cx)["outcome"], "ignored");
    let mut effort = packet(11, "@desk /effort quick");
    effort["kind"] = json!("group");
    assert_eq!(msg(&t, &id, effort, cx)["effort"], "quick");
    let pending = call(&t.a, &id, TOOL, pkt.clone(), cx);
    let review = decide(&t, &id, true, cx);
    assert!(
        review.contains("quick effort")
            && review.contains("Sample.md")
            && review.contains("Local marker for leaves.")
    );
    let answer = pending.try_recv().unwrap();
    assert!(!answer.error, "{}", answer.text);
    let result: Value = serde_json::from_str(&answer.text).unwrap();
    assert_eq!(msg(&t, &id, pkt, cx)["id"], result["id"]);
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.task("task-1")
                .is_some_and(|t| matches!(t.state, State::Done { .. }))
        })
    });
    t.a.read_with(cx, |v, _| {
        let task = v.task("task-1").unwrap();
        assert_eq!(task.effort.as_deref(), Some("quick"));
        assert!(task.temporary);
        assert!(v.tool_reviews_in(1, Some(&id)).is_empty());
        assert!(!format!("{:?}", v.log).contains("Local marker"));
    });
    assert_eq!(msg(&t, &id, old, cx)["outcome"], "ignored");
    let mut query = packet(12, "/status");
    assert_eq!(msg(&t, &id, query.clone(), cx)["state"], "new");
    query["kind"] = json!("group");
    assert_eq!(msg(&t, &id, query.clone(), cx)["state"], "done");
    query["bot"] = json!("other");
    query["text"] = json!("@other /status");
    assert_eq!(msg(&t, &id, query, cx)["state"], "new");
    assert_eq!(server.seen.lock().unwrap().len(), 2);
    disconnect(&t, dev, cx);
}

#[gpui::test]
fn messages_cannot_bypass_task_rules_and_replay_never_starts_a_declined_prompt(
    cx: &mut TestAppContext,
) {
    let (t, _, server) = jobs::setup(false, events(&[]), cx);
    let (dev, id) = connect(&t, false, cx);
    let fail = |data: Value, cx: &mut TestAppContext| {
        assert!(call(&t.a, &id, TOOL, data, cx).try_recv().unwrap().error)
    };
    assert_eq!(
        msg(&t, &id, packet(1, "/model"), cx)["models"],
        json!(["fake-1"])
    );
    fail(packet(2, "/model 2"), cx);
    let mut wrong = packet(3, "Other device");
    wrong["sender"] = json!("Tablet");
    fail(wrong, cx);
    let mut secret = packet(4, "A file");
    secret["attachments"] = json!([{"name":"Log.txt","text":"Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123456789"}]);
    fail(secret, cx);
    let data = packet(5, "Do not run");
    let pending = call(&t.a, &id, TOOL, data.clone(), cx);
    decide(&t, &id, false, cx);
    assert!(pending.try_recv().unwrap().error);
    assert_eq!(msg(&t, &id, data, cx)["outcome"], "refused");
    let old = packet(6, "/usage");
    assert_eq!(msg(&t, &id, old.clone(), cx)["calls"], 0);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("task_list", Decision::Ask).unwrap(), false, cx)
            .unwrap()
    });
    let listing = call(&t.a, &id, TOOL, packet(7, "/sessions"), cx);
    decide(&t, &id, true, cx);
    assert!(!listing.try_recv().unwrap().error);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("task_list", Decision::Ask).unwrap(), true, cx)
            .unwrap();
        v.save_rule(Rule::new("task_*", Decision::Deny).unwrap(), false, cx)
            .unwrap();
    });
    fail(old, cx);
    for (n, text) in [
        "/usage",
        "/status",
        "/sessions",
        "/stop",
        "Please start a task",
    ]
    .iter()
    .enumerate()
    {
        fail(packet(n + 8, text), cx);
    }
    t.b.front.set(Some(3));
    fail(packet(14, "/model"), cx);
    t.b.front.set(Some(1));
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    disconnect(&t, dev, cx);
}
