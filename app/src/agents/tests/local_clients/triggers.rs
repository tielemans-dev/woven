use super::super::looped::{account, listing, until};
use super::*;
use crate::agents::{
    library::routines::{Automation, Limits, Repeat, Rule as Timing},
    model::tests::{Answer, Stand, events, stand},
    personal::{Source, Storage},
    task::State,
};
use std::time::Duration;

fn setup(answer: Answer, cx: &mut TestAppContext) -> (Local, Reader, Pick, Stand) {
    cx.executor().allow_parking();
    let t = Local::new(cx);
    let server = stand(vec![listing(), answer]);
    let setup = account(&server);
    let project = t.save(Kind::Project, "Studio", "Project facts only.", cx);
    let (pick, reader) = t.a.update(cx, |v, cx| {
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
        let pick = v
            .edit_library(
                1,
                "Default",
                Edit::Save {
                    original: None,
                    kind: Kind::Routine,
                    name: "Orchard".into(),
                    body: "Approved gourd prompt".into(),
                    project: Some(project.id),
                    memory: "Private routine memory".into(),
                },
                cx,
            )
            .unwrap()
            .unwrap();
        let model = v
            .routine_models()
            .into_iter()
            .find(|m| m.model == "fake-1")
            .unwrap();
        let event = Automation {
            rule: Timing {
                repeat: Repeat::Event,
                at: "Builds work".into(),
                utc: false,
            },
            model,
            project: Some(project.version),
            limits: Limits {
                per_day: 1,
                minutes: 1,
            },
        };
        assert!(
            v.grant_client(1, "Default", "Builds work", Scope::Trigger, None, cx)
                .is_err()
        );
        assert!(
            v.set_schedule(
                1,
                &pick,
                Some(Automation {
                    project: None,
                    ..event.clone()
                }),
                cx
            )
            .is_err()
        );
        assert!(v.local_clients(1).is_empty());
        v.set_schedule(1, &pick, Some(event), cx).unwrap();
        let reader = v.local_clients(1).pop().unwrap();
        assert_eq!(reader.scope, Scope::Trigger);
        assert!(v.local_clients(3).is_empty());
        v.local_access.expire(&reader.id);
        assert!(v.local_active(&reader.id));
        (pick, reader)
    });
    (t, reader, pick, server)
}

fn send(t: &Local, client: &Reader, key: &str, cx: &mut TestAppContext) -> Value {
    t.list(client, "routine_fire", json!({"key":key}), cx)
}

fn refused(t: &Local, client: &Reader, tool: &str, args: Value, cx: &mut TestAppContext) {
    let reply = call(&t.a, &client.id, tool, args, cx).try_recv().unwrap();
    assert!(reply.error, "{} unexpectedly returned {}", tool, reply.text);
}

#[gpui::test]
fn the_sender_cannot_choose_the_prompt_profile_or_model_and_only_sees_an_opaque_receipt(
    cx: &mut TestAppContext,
) {
    let (t, client, pick, server) = setup(
        events(&[json!({"say":"Secret result"}), json!({"done":"stop"})]),
        cx,
    );
    let guide = t.list(&client, "guide", json!({}), cx);
    assert_eq!(guide["commands"], json!(["guide", "routine_fire"]));
    assert!(guide["expires_at"].is_number() && guide.get("idle_minutes").is_none());
    for (name, args) in [
        ("routine_fire", json!({"key":"1","text":"Incoming text"})),
        (
            "routine_fire",
            json!({"key":"1","profile":"Work","model":"fake-2"}),
        ),
        ("routine_fire", json!({"key":"contains spaces"})),
        ("memory_search", json!({"query":"Orchard"})),
        ("open_tab", json!({})),
        ("task_list", json!({})),
    ] {
        refused(&t, &client, name, args, cx);
    }
    t.b.front.set(Some(3));
    let first = send(&t, &client, "delivery-782", cx);
    assert_eq!(first["outcome"], "started");
    let run = first["run"].as_str().unwrap();
    assert_eq!(run.len(), 32);
    assert_eq!(first.as_object().unwrap().len(), 2);
    assert_eq!(
        send(&t, &client, "delivery-782", cx),
        json!({"outcome":"duplicate","run":run})
    );
    until(cx, |cx| {
        t.a.read_with(cx, |v, _| {
            v.task("task-1")
                .is_some_and(|t| matches!(t.state, State::Done { .. }))
        })
    });
    cx.run_until_parked();
    let capped = send(&t, &client, "delivery-783", cx);
    assert_eq!(capped["outcome"], "capped");
    assert!(capped["retry_after"].as_i64().unwrap() > 86000);
    t.a.read_with(cx, |v, _| {
        let task = v.task("task-1").unwrap();
        assert!(task.labels.restricted && task.page.is_none() && task.home == 1);
        let history = v.routine_runs(1, &pick.id);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].source.as_deref(), Some("Builds work"));
        assert!(v.routine_runs(3, &pick.id).is_empty());
        assert!(
            v.log
                .iter()
                .filter(|a| a.agent.starts_with("local-client-"))
                .all(|a| {
                    let text = format!("{a:?}");
                    [
                        "Builds work",
                        "delivery-782",
                        "gourd",
                        "Secret result",
                        &client.id,
                        run,
                    ]
                    .iter()
                    .all(|word| !text.contains(word))
                })
        );
    });
    let requests = server.seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let body = &requests[1].body;
    for part in [
        "Approved gourd prompt",
        "Project facts only.",
        "Private routine memory",
    ] {
        assert!(body.contains(part));
    }
    for secret in ["delivery-782", "Builds work", &client.id, "Incoming text"] {
        assert!(!body.contains(secret));
    }
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["tools"], 0);
    let saved = std::fs::read_to_string(t.dir.join("PersonalLibrary")).unwrap();
    assert!(!saved.contains("delivery-782"));
}

#[gpui::test]
fn suspending_blocks_events_and_a_changed_prompt_requires_new_approval(cx: &mut TestAppContext) {
    let (t, client, pick, server) = setup(Answer::Hang, cx);
    t.a.update(cx, |v, cx| v.set_schedule(1, &pick, None, cx).unwrap());
    refused(&t, &client, "routine_fire", json!({"key":"first"}), cx);
    t.a.update(cx, |v, cx| {
        assert!(v.resume_event(3, &pick, &client.id, cx).is_err());
        v.resume_event(1, &pick, &client.id, cx).unwrap();
        let newer = v
            .edit_library(
                1,
                "Default",
                Edit::Save {
                    original: Some(pick.clone()),
                    kind: Kind::Routine,
                    name: "Orchard".into(),
                    body: "Changed prompt".into(),
                    project: None,
                    memory: String::new(),
                },
                cx,
            )
            .unwrap()
            .unwrap();
        assert!(v.schedule(1, &pick.id).unwrap().attention);
        assert!(v.resume_event(1, &newer, &client.id, cx).is_err());
    });
    refused(&t, &client, "routine_fire", json!({"key":"first"}), cx);
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    t.a.update(cx, |v, cx| {
        assert!(v.revoke_local(1, &client.id, cx));
        assert!(v.schedule(1, &pick.id).unwrap().trigger.is_none());
    });
}

#[gpui::test]
fn one_ask_review_is_bound_to_the_source_and_revoke_stops_a_busy_run(cx: &mut TestAppContext) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    t.a.update(cx, |v, cx| {
        v.save_rule(
            Rule::new("routine_fire", Decision::Deny).unwrap(),
            false,
            cx,
        )
        .unwrap()
    });
    refused(&t, &client, "routine_fire", json!({"key":"first"}), cx);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("routine_fire", Decision::Ask).unwrap(), false, cx)
            .unwrap();
    });
    refused(&t, &client, "routine_fire", json!({"key":"first"}), cx);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("routine_fire", Decision::Deny).unwrap(), true, cx)
            .unwrap()
    });
    t.b.front.set(Some(3));
    refused(&t, &client, "routine_fire", json!({"key":"first"}), cx);
    t.b.front.set(Some(1));
    let pending = call(&t.a, &client.id, "routine_fire", json!({"key":"first"}), cx);
    let review = t.one(&client, cx);
    assert_eq!(review.confirm, "Start once");
    assert_eq!(send(&t, &client, "first", cx)["outcome"], "busy");
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, true, cx));
    let started = pending.try_recv().unwrap();
    assert!(!started.error, "{}", started.text);
    assert_eq!(send(&t, &client, "second", cx)["outcome"], "busy");
    t.a.update(cx, |v, cx| {
        assert!(v.revoke_local(1, &client.id, cx));
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        assert!(v.schedule(1, &pick.id).unwrap().trigger.is_none());
        assert!(v.local_clients(1).is_empty());
    });
}

#[gpui::test]
fn the_run_timeout_stops_the_model_and_prevents_further_events(cx: &mut TestAppContext) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    assert_eq!(send(&t, &client, "first", cx)["outcome"], "started");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(61));
    cx.run_until_parked();
    t.a.read_with(cx, |v, _| {
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        let s = v.schedule(1, &pick.id).unwrap();
        assert!(s.attention && s.paused());
    });
    refused(&t, &client, "routine_fire", json!({"key":"second"}), cx);
}

#[gpui::test]
fn quit_keeps_only_the_event_ticket_and_lock_revokes_it(cx: &mut TestAppContext) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    let ordinary = t.grant(Scope::Skills, cx);
    t.a.update(cx, |v, cx| {
        v.close_local_clients(cx);
        assert!(!v.local_active(&ordinary.id));
        v.restore_triggers(cx);
        assert!(v.local_active(&client.id));
        assert_eq!(v.local_clients(1).len(), 1);
        v.revoke_local_clients(cx);
        v.restore_triggers(cx);
        assert!(v.local_clients(1).is_empty());
        assert!(v.schedule(1, &pick.id).unwrap().trigger.is_none());
    });
}

#[gpui::test]
fn the_guide_never_opens_a_review_in_another_profile(cx: &mut TestAppContext) {
    let (t, client, _, _) = setup(Answer::Hang, cx);
    t.a.update(cx, |v, cx| {
        v.save_rule(Rule::new("guide", Decision::Ask).unwrap(), false, cx)
            .unwrap()
    });
    t.b.front.set(Some(3));
    refused(&t, &client, "guide", json!({}), cx);
    t.a.read_with(cx, |v, _| assert!(v.tool_reviews_in(3, None).is_empty()));
    t.b.front.set(Some(1));
    let pending = call(&t.a, &client.id, "guide", json!({}), cx);
    let review = t.one(&client, cx);
    t.b.front.set(Some(3));
    t.a.update(cx, |v, cx| {
        assert!(v.tool_reviews_in(3, None).is_empty());
        v.answer_tool_in(3, review.id, true, cx);
    });
    assert!(pending.try_recv().is_err());
    t.b.front.set(Some(1));
    t.a.update(cx, |v, cx| v.answer_tool_in(1, review.id, true, cx));
    assert!(!pending.try_recv().unwrap().error);
}

#[gpui::test]
fn archiving_and_removing_a_routine_stops_its_event_run_and_releases_the_connection(
    cx: &mut TestAppContext,
) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    assert_eq!(send(&t, &client, "first", cx)["outcome"], "started");
    t.a.update(cx, |v, cx| {
        let old = v
            .edit_library(1, "Default", Edit::Archive(pick.clone(), true), cx)
            .unwrap()
            .unwrap();
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        assert!(v.schedule(1, &pick.id).unwrap().trigger.is_none());
        assert!(!v.local_active(&client.id));
        v.edit_library(1, "Default", Edit::Remove(old), cx).unwrap();
        assert!(v.schedule(1, &pick.id).is_none());
    });
    refused(&t, &client, "routine_fire", json!({"key":"fresh"}), cx);
}

#[gpui::test]
fn profile_exclusion_stops_the_routine_and_leaves_independent_client_grants_alone(
    cx: &mut TestAppContext,
) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    t.b.profile_list
        .borrow_mut()
        .extend([(1, "Default", "Home"), (3, "Work", "Work")]);
    let other = t.grant(Scope::Skills, cx);
    assert_eq!(send(&t, &client, "delivery", cx)["outcome"], "started");
    t.a.update(cx, |v, cx| {
        v.set_profile_allowed(crate::agents::profiles::THREADS, "Default", false, cx);
        assert!(!v.local_active(&client.id));
        assert!(v.local_active(&other.id));
        assert!(v.schedule(1, &pick.id).unwrap().trigger.is_none());
        assert!(!v.task("task-1").is_some_and(|t| t.state == State::Working));
    });
}

#[gpui::test]
fn replacing_one_of_sixteen_clients_rotates_its_handle_at_capacity(cx: &mut TestAppContext) {
    let (t, client, pick, _) = setup(Answer::Hang, cx);
    t.a.update(cx, |v, cx| {
        for i in 1..16 {
            v.grant_local(1, "Default", &format!("Fixture {i}"), Scope::Skills, cx)
                .unwrap();
        }
        assert!(
            v.grant_local(1, "Default", "Overflow", Scope::Skills, cx)
                .is_err()
        );
        let s = v.schedule(1, &pick.id).unwrap();
        let approved = Automation {
            rule: s.rule.clone(),
            model: s.model.clone(),
            limits: s.limits,
            project: Some(1),
        };
        v.set_schedule(1, &pick, Some(approved), cx).unwrap();
        assert_eq!(v.local_clients(1).len(), 16);
        assert!(!v.local_active(&client.id));
        let grant = &v
            .schedule(1, &pick.id)
            .unwrap()
            .trigger
            .as_ref()
            .unwrap()
            .id;
        assert!(v.local_active(grant));
        assert_ne!(*grant, client.id);
    });
}
#[gpui::test]
fn project_archive_stops_a_linked_trigger_and_restore_never_rearms_it(cx: &mut TestAppContext) {
    let (t, client, routine, _stand) = setup(Answer::Hang, cx);
    assert_eq!(send(&t, &client, "first", cx)["outcome"], "started");
    t.a.update(cx, |v, cx| {
        let project = v
            .library(1)
            .unwrap()
            .iter()
            .find(|e| e.kind == Kind::Project)
            .unwrap()
            .pick();
        let archived = v
            .edit_library(1, "Default", Edit::Archive(project, true), cx)
            .unwrap()
            .unwrap();
        assert_eq!(v.task("task-1").unwrap().state, State::Stopped);
        assert!(v.schedule(1, &routine.id).unwrap().paused());
        assert!(v.schedule(1, &routine.id).unwrap().trigger.is_none());
        assert!(!v.local_active(&client.id));
        v.edit_library(1, "Default", Edit::Archive(archived, false), cx)
            .unwrap();
        assert!(v.schedule(1, &routine.id).unwrap().paused());
        assert!(v.schedule(1, &routine.id).unwrap().trigger.is_none());
        assert!(v.task("task-1").is_some());
    });
    refused(&t, &client, "routine_fire", json!({"key":"fresh"}), cx);
}
