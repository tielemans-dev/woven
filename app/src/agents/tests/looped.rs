use std::sync::Arc;

use super::*;
use crate::agents::model::http;
use crate::agents::model::tests::{Answer, FAKE, Stand, endpoint, events, stand};
use crate::agents::task::{Road, Start, State};
use crate::agents::tier::Tier;
use crate::agents::turns::run::Account;
use crate::model_menu::{ModelPick, TaskAgents, account_agents, model_choices};

pub(super) fn listing() -> Answer {
    let listing = json!({ "models": [
        { "key": "fake-1", "title": "Fake One", "window": 64000, "levels": ["quick", "deep"] },
        { "key": "fake-2", "title": "Fake Two", "window": 32000 },
    ] })
    .to_string();
    Answer::Send(format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{listing}",
        listing.len()
    ))
}

pub(super) fn account(stand: &Stand) -> Account {
    let endpoint = Arc::new(endpoint(stand));
    let models = http::list(&FAKE, &endpoint).expect("its listing");
    Account {
        id: "fake-key".into(),
        maker: "Fake Maker".into(),
        wire: &FAKE,
        endpoint,
        models,
    }
}

pub(super) fn until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never happened");
}

#[test]
fn a_makers_account_is_a_group_of_the_model_menu_with_its_listings_levels() {
    let stand = stand(vec![listing()]);
    let agents = account_agents(&[account(&stand)]);
    let [agent] = agents.as_slice() else {
        panic!("{agents:?}")
    };
    assert_eq!(agent.efforts("fake-1"), ["quick", "deep"]);
    assert!(agent.efforts("fake-2").is_empty());
    let offered = TaskAgents {
        agents: agents.clone(),
        known: true,
        ..Default::default()
    };
    let (items, picks) = model_choices(&offered, None, false);
    let names: Vec<String> = items.iter().map(|item| item.title.to_string()).collect();
    let heading = names.iter().position(|name| name == "Fake Maker");
    let heading = heading.unwrap_or_else(|| panic!("no group: {names:?}"));
    assert!(items[heading].header);
    let rows: Vec<(&str, bool, &ModelPick)> = (items.iter().zip(&picks).skip(heading + 1))
        .map(|(item, pick)| (item.title.as_ref(), item.checked, pick))
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Fake One",
                true,
                &ModelPick::Model("fake-key".into(), String::new())
            ),
            (
                "Fake Two",
                false,
                &ModelPick::Model("fake-key".into(), "fake-2".into())
            ),
        ]
    );
    assert_eq!(agent.efforts(""), ["quick", "deep"], "its first model's");
}

#[gpui::test]
fn a_thread_on_a_makers_model_runs_its_tool_steps_through_the_one_gate(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let stand = stand(vec![
        listing(),
        events(&[
            json!({ "say": "Looking at your tabs." }),
            json!({ "use": { "id": "u1", "tool": "list_tabs", "with": {} } }),
            json!({ "done": "calls" }),
        ]),
        events(&[
            json!({ "say": "There's one tab." }),
            json!({ "done": "stop" }),
        ]),
    ]);
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, None, cx);
    let account = account(&stand);
    agents.update(cx, |agents, cx| {
        agents.set_threads(true, cx);
        agents.tasks.accounts.push(account);
    });
    let road = agents.read_with(cx, |agents, _| agents.loop_road("fake-key", None));
    let road = road.expect("its first model");
    assert_eq!(
        road,
        Road::Loop {
            account: "fake-key".into(),
            model: "fake-1".into()
        }
    );
    let start = Start {
        effort: Some("deep".into()),
        ..Start::from(Tier::default())
    };
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road, "Which tabs are open?", None, 1, start, cx)
        })
        .expect("started");
    until(cx, |cx| {
        agents.read_with(cx, |agents, _| {
            matches!(agents.task(&agent).unwrap().state, State::Done { .. })
        })
    });
    let seen = stand.seen.lock().unwrap();
    assert_eq!(seen.len(), 3, "the listing and two steps");
    let first: Value = serde_json::from_str(&seen[1].body).unwrap();
    assert_eq!(first["effort"], "deep");
    assert!(first["tools"].as_u64().unwrap() > 0, "{first}");
    let second: Value = serde_json::from_str(&seen[2].body).unwrap();
    let result = (second["log"].as_array().unwrap().iter())
        .find_map(|item| item.get("result"))
        .expect("the call's result");
    assert_eq!(result["id"], "u1");
    let text = result["text"].as_str().unwrap();
    assert!(!text.is_empty() && text != STOPPED, "{text}");
    drop(seen);
    let trace = agents.read_with(cx, |agents, _| agents.task(&agent).unwrap().trace.len());
    assert!(trace > 0, "no step in its trace");
}

fn on_profile(
    profile: &std::path::Path,
    account: Account,
    cx: &mut TestAppContext,
) -> (Rc<Made>, Entity<Agents>) {
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, Some(profile.join("agents.json")), cx);
    agents.update(cx, |agents, cx| {
        agents.set_threads(true, cx);
        agents.tasks.accounts.push(account);
    });
    (browser, agents)
}

fn profile(name: &str) -> std::path::PathBuf {
    let profile = std::env::temp_dir().join(format!("looped-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).unwrap();
    profile
}

fn transcript(
    profile: &std::path::Path,
    agents: &Entity<Agents>,
    agent: &str,
    cx: &mut TestAppContext,
) -> String {
    cx.run_until_parked();
    let card = agents.read_with(cx, |agents, _| {
        agents.tasks.kept.of(agent).unwrap().card.clone()
    });
    let root = profile.join(crate::agents::kept::cards::FOLDER);
    std::fs::read_to_string(root.join(card.as_str()).join("transcript.jsonl")).expect("its file")
}

#[gpui::test]
fn a_kept_thread_holds_no_held_pages_words_and_goes_on_from_its_file_after_a_quit(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    const SECRET: &str = "stand-in-vault-secret-7731";
    let stand = stand(vec![
        listing(),
        events(&[
            json!({ "use": { "id": "u1", "tool": "list_tabs", "with": {} } }),
            json!({ "done": "calls" }),
        ]),
        events(&[
            json!({ "say": "Your vault is open." }),
            json!({ "done": "stop" }),
        ]),
        listing(),
        events(&[json!({ "say": "Still there." }), json!({ "done": "stop" })]),
    ]);
    let profile = profile("held");
    let (browser, agents) = on_profile(&profile, account(&stand), cx);
    let road = agents
        .read_with(cx, |agents, _| agents.loop_road("fake-key", None))
        .unwrap();
    let agent = agents
        .update(cx, |agents, cx| {
            let agent = agents.start_task(road, "What's open?", None, 1, Tier::default(), cx)?;
            let space = agents.task(&agent).unwrap().space;
            browser
                .tabs
                .borrow_mut()
                .push((900, space, SECRET, "https://vault.example/"));
            agents.unkept.mark(900);
            Some(agent)
        })
        .expect("started");
    until(cx, |cx| {
        agents.read_with(cx, |agents, _| {
            matches!(agents.task(&agent).unwrap().state, State::Done { .. })
        })
    });
    let live = stand.seen.lock().unwrap()[2].body.clone();
    assert!(live.contains(SECRET), "{live}");
    let file = transcript(&profile, &agents, &agent, cx);
    assert!(!file.contains(SECRET), "{file}");
    assert!(
        file.contains(crate::agents::turns::WITHHELD) && file.contains("\"u1\""),
        "{file}"
    );
    assert!(file.contains("Your vault is open."));
    drop(agents);

    let again = account(&stand);
    let (_, next) = on_profile(&profile, again, cx);
    next.update(cx, |agents, cx| agents.take_old_kept(cx));
    cx.run_until_parked();
    let past = next.read_with(cx, |agents, _| {
        let listed: Vec<_> = agents.tasks.kept.listed().map(String::from).collect();
        listed
    });
    let [past] = past.as_slice() else {
        panic!("{past:?}")
    };
    next.update(cx, |agents, cx| {
        agents.restore_task(Some(past), cx);
        agents.reply(past, "Is it still open?", cx)
    });
    until(cx, |cx| {
        next.read_with(cx, |agents, _| {
            matches!(agents.task(past).unwrap().state, State::Done { .. })
        })
    });
    let resumed: Value = serde_json::from_str(&stand.seen.lock().unwrap()[4].body).unwrap();
    let log = resumed["log"].to_string();
    assert!(
        log.contains("What's open?") && log.contains("Your vault is open."),
        "{log}"
    );
    assert!(
        log.contains("Is it still open?") && !log.contains(SECRET),
        "{log}"
    );
    _ = std::fs::remove_dir_all(&profile);
}

#[gpui::test]
fn a_failed_call_in_the_loop_is_kept_as_a_failed_step(cx: &mut TestAppContext) {
    use super::switched::{account, browser_with, done, listing};
    let stand = stand(vec![
        listing("p", "P"),
        events(&[
            json!({ "use": { "id": "u1", "tool": "navigate", "with": {
                "tab": 300, "url": "https://shop.example/orders" } } }),
            json!({ "done": "calls" }),
        ]),
        events(&[
            json!({ "say": "It didn't load." }),
            json!({ "done": "stop" }),
        ]),
    ]);
    let (browser, agents) = browser_with(None, vec![account(&stand, "p-key", "Maker P")], cx);
    let road = agents.read_with(cx, |agents, _| agents.loop_road("p-key", None));
    let agent = agents
        .update(cx, |agents, cx| {
            let agent = agents.start_task(road?, "Open my orders", None, 1, Tier::default(), cx)?;
            let space = agents.task(&agent).unwrap().space;
            (browser.tabs.borrow_mut()).push((300, space, "Shop", "https://shop.example/"));
            Some(agent)
        })
        .expect("started");
    *browser.cant_go.borrow_mut() = true;
    done(&agents, &agent, cx);
    let failed = agents.read_with(cx, |agents, _| {
        (agents.log.iter())
            .filter(|each| each.agent == agent && each.action == "navigate")
            .map(|each| each.failed.is_some())
            .collect::<Vec<_>>()
    });
    assert_eq!(failed, [true]);
}

#[gpui::test]
fn a_loop_threads_header_names_the_model_its_chip_checks(cx: &mut TestAppContext) {
    use super::switched::{account, browser_with, done, listing};
    let stand = stand(vec![
        listing("p", "P"),
        events(&[json!({ "say": "Done." }), json!({ "done": "stop" })]),
    ]);
    let (_, agents) = browser_with(None, vec![account(&stand, "p-key", "Maker P")], cx);
    let road = agents.read_with(cx, |agents, _| agents.loop_road("p-key", Some("p-2")));
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road?, "Find a flight", None, 1, Tier::default(), cx)
        })
        .expect("started");
    done(&agents, &agent, cx);
    let (about, chip) = agents.read_with(cx, |agents, cx| {
        let talk = agents.conversation(&agent, cx).unwrap();
        (
            talk.about.to_string(),
            talk.model.map(|(_, word, ..)| word.to_string()),
        )
    });
    let about: Vec<&str> = about.split(" · ").collect();
    assert_eq!(chip.as_deref(), Some("P Two"));
    assert_eq!(about.get(1).copied(), chip.as_deref(), "{about:?}");
    assert!(
        !about.iter().any(|part| part.contains("Maker P")),
        "{about:?}"
    );
}

#[gpui::test]
fn a_tab_picked_in_a_reply_goes_to_the_loops_model_with_that_message(cx: &mut TestAppContext) {
    use crate::agents::task::{PickedPage, TaskAction, with_added};
    cx.executor().allow_parking();
    const PARKS: &str = "https://www.atlas.example/parks";
    let stop = || events(&[json!({ "say": "Noted." }), json!({ "done": "stop" })]);
    let stand = stand(vec![listing(), stop(), stop(), stop(), stop()]);
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, None, cx);
    agents.update(cx, |agents, cx| {
        agents.set_threads(true, cx);
        agents.tasks.accounts.push(account(&stand));
    });
    let road = agents.read_with(cx, |agents, _| agents.loop_road("fake-key", None));
    let start = Start::from(Tier::default());
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road.unwrap(), "Plan a walk", None, 1, start, cx)
        })
        .expect("started");
    let parks = PickedPage {
        url: PARKS.into(),
        title: "Parks".into(),
        site: "atlas.example".into(),
    };
    let reply = |text: &str, picked: bool, cx: &mut TestAppContext| {
        agents.update(cx, |agents, cx| {
            if picked {
                agents.task_action(&agent, TaskAction::Pages(vec![parks.clone()]), cx);
            }
            agents.reply(&agent, text, cx)
        })
    };
    let done = |cx: &mut TestAppContext| {
        agents.read_with(cx, |agents, _| {
            matches!(agents.task(&agent).unwrap().state, State::Done { .. })
        })
    };
    reply("Also these parks", true, cx);
    until(cx, done);
    reply("And the trains", false, cx);
    agents.update(cx, |agents, cx| agents.set_goes_in_now(true, cx));
    reply("Look at these too", true, cx);
    until(cx, |cx| done(cx) && stand.seen.lock().unwrap().len() >= 5);
    let seen = stand.seen.lock().unwrap();
    let last: Value = serde_json::from_str(&seen.last().unwrap().body).unwrap();
    let users: Vec<&str> = (last["log"].as_array().unwrap().iter())
        .filter_map(|item| item["user"].as_str())
        .collect();
    let parked = |text: &str| with_added(text.into(), &[PARKS.into()]);
    assert_eq!(
        users,
        [
            "Plan a walk",
            parked("Also these parks").as_str(),
            "And the trains",
            parked("Look at these too").as_str(),
        ]
    );
}

fn status(code: u16) -> Answer {
    Answer::Send(format!(
        "HTTP/1.1 {code} Status\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
    ))
}

fn started(
    stand: &Stand,
    asked: &str,
    effort: Option<&str>,
    cx: &mut TestAppContext,
) -> (Entity<Agents>, String) {
    cx.executor().allow_parking();
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, None, cx);
    agents.update(cx, |agents, cx| {
        agents.set_threads(true, cx);
        agents.tasks.accounts.push(account(stand));
    });
    let road = agents.read_with(cx, |agents, _| agents.loop_road("fake-key", None));
    let start = Start {
        effort: effort.map(String::from),
        ..Start::from(Tier::default())
    };
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road.unwrap(), asked, None, 1, start, cx)
        })
        .expect("started");
    (agents, agent)
}

fn state_of(agents: &Entity<Agents>, agent: &str, cx: &mut TestAppContext) -> State {
    agents.read_with(cx, |agents, _| agents.task(agent).unwrap().state.clone())
}

fn last_sent(stand: &Stand) -> Value {
    serde_json::from_str(&stand.seen.lock().unwrap().last().unwrap().body).unwrap()
}

#[gpui::test]
fn a_loop_thread_whose_maker_refuses_it_fails_and_retries(cx: &mut TestAppContext) {
    let stand = stand(vec![
        listing(),
        status(401),
        events(&[json!({ "say": "Back." }), json!({ "done": "stop" })]),
    ]);
    let (agents, agent) = started(&stand, "Find a flight", None, cx);
    until(cx, |cx| {
        !matches!(state_of(&agents, &agent, cx), State::Working)
    });
    let State::Failed { why, assistant } = state_of(&agents, &agent, cx) else {
        panic!("{:?}", state_of(&agents, &agent, cx))
    };
    assert_eq!(why.as_ref(), "Your Fake Maker key stopped working.");
    assert!(!assistant);
    let retry = agents.read_with(cx, |agents, cx| {
        agents.card(agents.task(&agent).unwrap(), cx).retry
    });
    assert!(retry, "no Retry");
    agents.update(cx, |agents, cx| agents.retry_task(&agent, cx));
    until(cx, |cx| {
        matches!(state_of(&agents, &agent, cx), State::Done { .. })
    });
    assert_eq!(stand.seen.lock().unwrap().len(), 3);
}

#[gpui::test]
fn a_loop_threads_effort_pick_runs_its_next_message_at_that_level(cx: &mut TestAppContext) {
    use crate::agents::task::TaskAction;
    let stop = || events(&[json!({ "say": "Done." }), json!({ "done": "stop" })]);
    let stand = stand(vec![listing(), stop(), stop()]);
    let (agents, agent) = started(&stand, "Plan a walk", Some("quick"), cx);
    let done =
        |cx: &mut TestAppContext| matches!(state_of(&agents, &agent, cx), State::Done { .. });
    until(cx, done);
    assert_eq!(last_sent(&stand)["effort"], "quick");
    agents.update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::PickEffort(Some("deep".into())), cx);
        agents.task_action(&agent, TaskAction::PickEffort(Some("max".into())), cx);
    });
    let effort = agents.read_with(cx, |agents, _| agents.task(&agent).unwrap().effort.clone());
    assert_eq!(effort.as_deref(), Some("deep"));
    agents.update(cx, |agents, cx| agents.reply(&agent, "And the trains", cx));
    until(cx, |cx| done(cx) && stand.seen.lock().unwrap().len() == 3);
    assert_eq!(last_sent(&stand)["effort"], "deep");
}

#[gpui::test]
fn a_loop_thread_is_told_its_access_changed(cx: &mut TestAppContext) {
    let stop = || events(&[json!({ "say": "Done." }), json!({ "done": "stop" })]);
    let stand = stand(vec![listing(), stop(), stop()]);
    let (agents, agent) = started(&stand, "Book a table", None, cx);
    agents.update(cx, |agents, cx| agents.set_tier(&agent, Tier::Full, cx));
    let done =
        |cx: &mut TestAppContext| matches!(state_of(&agents, &agent, cx), State::Done { .. });
    until(cx, |cx| done(cx) && stand.seen.lock().unwrap().len() == 3);
    let told = crate::agents::tier::changed_turn(Tier::Work, Tier::Full);
    let log = last_sent(&stand)["log"].clone();
    let turns = log.as_array().into_iter().flatten();
    let heard = turns.filter_map(|turn| turn["user"].as_str());
    assert!(heard.into_iter().any(|said| said.contains(&told)), "{log}");
}

#[gpui::test]
fn a_loop_threads_transcript_read_neither_outlives_a_stop_nor_drops_a_reply(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let stop = |said: &str| events(&[json!({ "say": said }), json!({ "done": "stop" })]);
    let stand = stand(vec![listing(), stop("First."), listing(), stop("Again.")]);
    let profile = profile("read");
    let (_, agents) = on_profile(&profile, account(&stand), cx);
    let road = agents
        .read_with(cx, |agents, _| agents.loop_road("fake-key", None))
        .unwrap();
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road, "Plan a walk", None, 1, Tier::default(), cx)
        })
        .expect("started");
    until(cx, |cx| {
        matches!(state_of(&agents, &agent, cx), State::Done { .. })
    });
    _ = transcript(&profile, &agents, &agent, cx);
    drop(agents);

    let (_, next) = on_profile(&profile, account(&stand), cx);
    next.update(cx, |agents, cx| agents.take_old_kept(cx));
    cx.run_until_parked();
    let past = next.read_with(cx, |agents, _| {
        agents.tasks.kept.listed().next().map(String::from)
    });
    let past = past.expect("listed");
    next.update(cx, |agents, cx| {
        agents.restore_task(Some(&past), cx);
        agents.reply(&past, "Is it sunny?", cx);
        agents.stop_task(&past, cx);
    });
    cx.run_until_parked();
    let (state, runs) = next.read_with(cx, |agents, _| {
        let task = agents.task(&past).unwrap();
        (task.state.clone(), agents.run_of(&past) != 0)
    });
    assert_eq!(state, State::Stopped);
    assert!(!runs, "a run started after the Stop");
    assert_eq!(
        stand.seen.lock().unwrap().len(),
        3,
        "a turn went to the model"
    );
    _ = std::fs::remove_dir_all(&profile);

    let stand = self::stand(vec![listing(), stop("First."), listing(), stop("Both.")]);
    let profile = self::profile("read-two");
    let (_, agents) = on_profile(&profile, account(&stand), cx);
    let road = agents
        .read_with(cx, |agents, _| agents.loop_road("fake-key", None))
        .unwrap();
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road, "Plan a walk", None, 1, Tier::default(), cx)
        })
        .expect("started");
    until(cx, |cx| {
        matches!(state_of(&agents, &agent, cx), State::Done { .. })
    });
    _ = transcript(&profile, &agents, &agent, cx);
    drop(agents);
    let (_, next) = on_profile(&profile, account(&stand), cx);
    next.update(cx, |agents, cx| agents.take_old_kept(cx));
    cx.run_until_parked();
    let past = next.read_with(cx, |agents, _| {
        agents.tasks.kept.listed().next().map(String::from)
    });
    let past = past.expect("listed");
    next.update(cx, |agents, cx| {
        agents.restore_task(Some(&past), cx);
        agents.reply(&past, "Is it sunny?", cx);
        agents.reply(&past, "And windy?", cx);
    });
    until(cx, |cx| {
        matches!(state_of(&next, &past, cx), State::Done { .. })
            && stand.seen.lock().unwrap().len() == 4
    });
    let log = last_sent(&stand)["log"].to_string();
    assert!(
        log.contains("Is it sunny?") && log.contains("And windy?"),
        "{log}"
    );
    _ = std::fs::remove_dir_all(&profile);
}

fn connected_model(agents: &mut Agents) {
    use crate::agents::personal::{Source, Storage};
    let account = &agents.tasks.accounts[0];
    agents.tasks.personal.sources.push(Source {
        id: account.id.clone(),
        name: account.maker.to_string(),
        base: account.endpoint.base.clone(),
        wire: account.wire,
        models: account.models.clone(),
        storage: Storage::Session,
    });
}

fn detach_model(agents: &mut Agents, id: &str, cx: &mut gpui::Context<Agents>) {
    let token = agents.task(id).unwrap().token().to_owned();
    assert_ne!(agents.run_of(id), 0);
    agents
        .grants
        .entry(id.to_owned())
        .or_default()
        .insert("test.example".into(), true);
    agents.disconnect_model("fake-key", cx);
    assert_eq!(agents.run_of(id), 0);
    assert_ne!(agents.task(id).unwrap().token(), token);
    assert!(agents.grants(id).is_empty());
    assert!(!agents.live.contains(id));
    assert!(agents.loop_road("fake-key", None).is_none());
    assert!(
        agents
            .send_from_composer(id, "Keep going", "", Vec::new(), false, cx)
            .is_err()
    );
    agents.retry_task(id, cx);
    assert_eq!(agents.run_of(id), 0);
}

#[gpui::test]
fn disconnect_retires_an_active_request_and_the_cached_model_of_a_finished_task(
    cx: &mut TestAppContext,
) {
    for completed in [false, true] {
        let reply = if completed {
            events(&[json!({"say":"Done"}), json!({"done":"stop"})])
        } else {
            Answer::Hold("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {\"say\":\"Started\"}\n\n".into())
        };
        let stand = stand(vec![listing(), reply]);
        let (agents, id) = started(&stand, "Say hello", None, cx);
        until(cx, |cx| {
            stand.seen.lock().unwrap().len() == 2
                && (!completed || matches!(state_of(&agents, &id, cx), State::Done { .. }))
        });
        agents.update(cx, |a, cx| {
            connected_model(a);
            detach_model(a, &id, cx);
        });
        cx.run_until_parked();
        let state = state_of(&agents, &id, cx);
        if completed {
            assert!(matches!(state, State::Done { .. }));
        } else {
            assert!(matches!(state, State::Stopped));
        }
        assert_eq!(stand.seen.lock().unwrap().len(), 2);
    }
}

#[gpui::test]
fn disconnect_cancels_the_models_waiting_approval_and_ignores_a_late_allow(
    cx: &mut TestAppContext,
) {
    use crate::agents::tool_policy::{Decision, Rule};
    cx.executor().allow_parking();
    let stand = stand(vec![
        listing(),
        events(&[
            json!({"use":{"id":"call","tool":"list_tabs","with":{}}}),
            json!({"done":"calls"}),
        ]),
    ]);
    let agents = agents(
        &Made::with_agent_space(),
        &Arc::new(Configs::default()),
        None,
        cx,
    );
    let id = agents.update(cx, |a, cx| {
        a.set_threads(true, cx);
        a.tasks.accounts.push(account(&stand));
        connected_model(a);
        a.save_rule(Rule::new("list_tabs", Decision::Ask).unwrap(), false, cx)
            .unwrap();
        let road = a.loop_road("fake-key", None).unwrap();
        a.start_task(road, "Find tabs", None, 1, Tier::default(), cx)
            .unwrap()
    });
    until(cx, |cx| {
        agents.read_with(cx, |a, _| !a.tool_reviews(Some(&id)).is_empty())
    });
    agents.update(cx, |a, cx| {
        let review = a.tool_reviews(Some(&id))[0].id;
        detach_model(a, &id, cx);
        assert!(a.tool_reviews(None).is_empty());
        a.answer_tool(review, true, cx);
    });
    cx.run_until_parked();
    assert!(matches!(state_of(&agents, &id, cx), State::Stopped));
    assert_eq!(stand.seen.lock().unwrap().len(), 2);
}

#[gpui::test]
fn new_codex_session_keeps_the_daily_request_count_without_reusing_authority(
    cx: &mut TestAppContext,
) {
    use crate::agents::{model::codex, usage::Rule};
    cx.executor().allow_parking();
    let agents = agents(
        &Made::with_agent_space(),
        &Arc::new(Configs::default()),
        None,
        cx,
    );
    let stand = stand(vec![listing(), listing()]);
    agents.update(cx, |a, cx| {
        a.set_threads(true, cx);
        a.price_model(
            (codex::ID.into(), "fake-1".into()),
            Rule::parse("", "", "", "1").unwrap(),
            cx,
        )
        .unwrap();
        let (events, _receive) = futures::channel::mpsc::unbounded();
        for session in ["first", "next"] {
            let mut active = account(&stand);
            active.id = session.into();
            active.wire = &codex::Codex;
            a.tasks.accounts.push(active);
            connected_model(a);
            assert!(a.loop_road(session, None).is_some());
            let meter = a.meter(
                session,
                "Codex",
                "fake-1",
                None,
                "Test",
                false,
                events.clone(),
            );
            if session == "first" {
                let report = meter().unwrap().unwrap();
                report(Default::default());
            } else {
                assert!(meter().is_err());
            }
            a.disconnect_model(session, cx);
            assert!(a.loop_road(session, None).is_none());
        }
        assert_eq!(a.usage().rows().count(), 1);
    });
}

#[gpui::test]
fn removal_wins_over_pending_setup_and_failed_key_deletion_stays_disconnected(
    cx: &mut TestAppContext,
) {
    use crate::agents::personal::Connect;
    let agents = agents(
        &Made::with_agent_space(),
        &Arc::new(Configs::default()),
        None,
        cx,
    );
    let id = |n: u32| format!("source-{n:032x}");
    let form = || Connect {
        name: "Returning".into(),
        protocol: "compat".into(),
        base: "http://127.0.0.1:1234/v1".into(),
        model: "sample".into(),
        key: zeroize::Zeroizing::new("stand-in".into()),
        keep_key: false,
    };
    let source = |n, name, auth| {
        json!({
            "id":id(n), "name":name, "protocol":"compat","base":form().base,
            "authentication":auth, "models":[{"id":"sample"}]
        })
    };
    let saved = json!({"sources":[source(1,"Returning","session"),source(2,"Local","none"),source(3,"Stored","device")]});
    agents.update(cx, |a, cx| {
        a.set_threads(true, cx);
        a.restore_connections(Some(&saved), cx);
        assert!(a.model_connected(&id(2)));
        a.connect_model(form(), cx).unwrap();
        assert!(a.connections().saving());
        a.disconnect_model(&id(2), cx);
        assert!(!a.model_connected(&id(2)));
        a.disconnect_model(&id(1), cx);
        assert!(a.connections().removing(&id(1)));
    });
    cx.run_until_parked();
    agents.update(cx, |a, cx| {
        assert!(!a.model_connected(&id(1)));
        assert!(!a.connections().saving());
        assert_eq!(a.connections().sources.len(), 1);
        assert_eq!(a.connections().sources[0].id, id(3));
        a.disconnect_model(&id(3), cx);
        let saved = a.connections().saved();
        assert_eq!(saved["sources"][0]["authentication"], "disconnected");
        assert!(!saved.to_string().contains("stand-in"));
        a.restore_connections(Some(&saved), cx);
        assert!(!a.model_connected(&id(3)));
        assert!(
            a.connect_model(
                Connect {
                    name: "Stored".into(),
                    ..form()
                },
                cx
            )
            .is_err()
        );
    });
}

#[gpui::test]
fn codex_speed_is_scoped_to_the_reviewed_task_until_reset_or_change(cx: &mut TestAppContext) {
    use crate::agents::task::{Mode, TaskAction};
    cx.executor().allow_parking();
    let browser = Made::with_agent_space();
    browser.profiles.borrow_mut().push((2, "Other"));
    browser.private.borrow_mut().push(3);
    let agents = agents(&browser, &Arc::new(Configs::default()), None, cx);
    let sender = "fixture-codex";
    let target = (sender, "plain");
    let (observed, first, road, fast) = agents.update(cx, |a, cx| {
        a.set_threads(true, cx);
        let observed = a.add_test_codex();
        let road = a.loop_road(sender, Some("plain")).unwrap();
        let other = a.loop_road(sender, Some("other")).unwrap();
        let choices = &a.loop_model(sender, "plain").unwrap().caps.service_tiers;
        let fast = choices[1].clone();
        let missing = choices[2].clone();
        let start = Start {
            speed: Some(fast.clone()),
            effort: Some("high".into()),
            ..Start::from(Tier::Look)
        };
        assert!(
            a.start_scoped(
                road.clone(),
                "Routine",
                None,
                1,
                start.clone(),
                "",
                Mode::Routine,
                cx
            )
            .is_none()
        );
        assert!(
            a.start_scoped(
                road.clone(),
                "Client",
                None,
                1,
                start.clone(),
                "",
                Mode::Client { save: true },
                cx
            )
            .is_none()
        );
        assert!(
            a.start_task(road.clone(), "Private", None, 3, start.clone(), cx)
                .is_none()
        );
        assert!(
            a.start_task(other, "Wrong model", None, 1, start.clone(), cx)
                .is_none()
        );
        assert!(
            a.start_task(
                road.clone(),
                "No quote",
                None,
                1,
                Start {
                    speed: Some(missing),
                    ..start.clone()
                },
                cx
            )
            .is_none()
        );
        assert!(observed.try_recv().is_err());
        let id = a
            .start_task(road.clone(), "First", None, 1, start, cx)
            .unwrap();
        assert!(!a.set_task_speed(&id, 1, target, None, cx));
        (observed, id, road, fast)
    });
    let done =
        |id: &str, cx: &mut TestAppContext| matches!(state_of(&agents, id, cx), State::Done { .. });
    until(cx, |cx| done(&first, cx));
    assert_eq!(
        observed.try_recv().unwrap(),
        json!({"model":"plain","speed":"priority","effort":"high"})
    );
    let second = agents.update(cx, |a, cx| {
        assert_eq!(a.task_speed(&first), Some(&fast));
        assert!(!a.set_task_speed(&first, 2, target, None, cx));
        assert!(!a.set_task_speed(&first, 1, (sender, "other"), None, cx));
        assert_eq!(a.task_speed(&first), Some(&fast));
        a.start_task(road, "Second", None, 1, Tier::Look, cx)
            .unwrap()
    });
    until(cx, |cx| done(&second, cx));
    assert_eq!(observed.try_recv().unwrap()["speed"], "default");
    agents.update(cx, |a, cx| {
        assert!(a.task_speed(&second).is_none());
        a.reply(&first, "Follow up", cx);
    });
    until(cx, |cx| done(&first, cx));
    assert_eq!(observed.try_recv().unwrap()["speed"], "priority");
    agents.update(cx, |a, cx| {
        assert!(a.set_task_speed(&first, 1, target, None, cx));
        assert!(a.task_speed(&first).is_none());
        assert!(observed.try_recv().is_err());
        a.reply(&first, "Normal speed", cx);
    });
    until(cx, |cx| done(&first, cx));
    assert_eq!(
        observed.try_recv().unwrap(),
        json!({"model":"plain","speed":"default","effort":"high"})
    );
    agents.update(cx, |a, cx| {
        assert!(a.set_task_speed(&first, 1, target, Some(fast), cx));
        a.task_action(
            &first,
            TaskAction::PickModel(sender.into(), "other".into()),
            cx,
        );
        assert!(a.task_speed(&first).is_none());
        assert!(a.task_effort(&first).is_none());
        assert!(!a.set_task_speed(&first, 1, target, None, cx));
        assert!(observed.try_recv().is_err());
    });
}

#[gpui::test]
fn side_chat_runs_beside_the_original_and_only_gets_the_reviewed_question(cx: &mut TestAppContext) {
    let hold = || {
        Answer::Hold("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {\"say\":\"Private progress\"}\n\n".into())
    };
    let original = stand(vec![listing(), hold()]);
    let side = stand(vec![
        listing(),
        events(&[json!({"say":"Side reply"}), json!({"done":"stop"})]),
        hold(),
    ]);
    let (agents, main) = started(
        &original,
        "Review https://example.test/plan\npassword: hidden-value",
        Some("deep"),
        cx,
    );
    until(cx, |_| original.seen.lock().unwrap().len() == 2);
    let (topic, child, id) = agents.update(cx, |a, cx| {
        let mut other = account(&side);
        other.id = "second".into();
        a.tasks.accounts.push(other);
        let topic = a.side_topic(1, &main).unwrap();
        let preview = a.side_question(1, &topic).unwrap();
        assert_eq!(preview, "Review [hidden]\n[line hidden]");
        let choice = ("second", "fake-2");
        assert!(
            a.start_discussion(1, &topic, choice, "Side", Some("Unreviewed"), cx)
                .is_err()
        );
        let child = a
            .start_discussion(1, &topic, choice, "Side", Some(&preview), cx)
            .unwrap();
        let id = a.discussion(1, &child).unwrap().to_string();
        assert_ne!(id, main);
        assert!(a.side_topic(1, &id).is_none());
        let task = a.task(&id).unwrap();
        assert!(task.labels.restricted && task.labels.listed);
        assert_eq!(task.tier, Tier::Look);
        assert!(
            task.folder_session.is_none() && a.task_speed(&id).is_none() && task.effort.is_none()
        );
        assert_ne!(task.space, a.task(&main).unwrap().space);
        (topic, child, id)
    });
    until(cx, |cx| {
        matches!(state_of(&agents, &id, cx), State::Done { .. })
    });
    let body = last_sent(&side);
    let sent = body["log"][0]["user"].as_str().unwrap();
    assert!(sent.starts_with("Side\n\n") && sent.contains("Review [hidden]"));
    assert_eq!(body["log"].as_array().unwrap().len(), 1);
    assert_eq!(body["tools"], 0);
    assert!(
        side.seen.lock().unwrap()[1]
            .head
            .starts_with("post /talk/fake-2 ")
    );
    for absent in ["hidden-value", "example.test", "Private progress"] {
        assert!(!body.to_string().contains(absent));
    }
    agents.update(cx, |a, cx| {
        assert!(
            a.send_from_composer(&id, "No", "file", vec![], false, cx)
                .is_err()
        );
        a.discuss(1, &topic, &child, "Continue", cx).unwrap();
        assert!(a.discuss(1, &topic, &child, "Duplicate", cx).is_err());
    });
    until(cx, |_| side.seen.lock().unwrap().len() == 3);
    let body = last_sent(&side);
    assert_eq!(body["tools"], 0);
    assert_eq!(body["log"][2]["user"], "Continue");
    agents.update(cx, |a, cx| a.stop_task(&id, cx));
    assert_eq!(state_of(&agents, &id, cx), State::Stopped);
    assert_eq!(state_of(&agents, &main, cx), State::Working);
    agents.update(cx, |a, cx| a.stop_task(&main, cx));
    assert_eq!(original.seen.lock().unwrap().len(), 2);
}

#[gpui::test]
fn side_chat_stays_empty_by_default_and_rechecks_profile_task_and_model(cx: &mut TestAppContext) {
    let reply = || events(&[json!({"say":"Main answer"}), json!({"done":"stop"})]);
    let fixture = stand(vec![listing(), reply(), reply()]);
    let browser = Made::with_agent_space();
    browser.profiles.borrow_mut().push((2, "Other"));
    browser.private.borrow_mut().push(3);
    let agents = agents(&browser, &Arc::new(Configs::default()), None, cx);
    cx.executor().allow_parking();
    let main = agents.update(cx, |a, cx| {
        a.set_threads(true, cx);
        a.tasks.accounts.push(account(&fixture));
        let road = a.loop_road("fake-key", None).unwrap();
        a.start_task(road, "Main only", None, 1, Tier::Look, cx)
            .unwrap()
    });
    until(cx, |cx| {
        matches!(state_of(&agents, &main, cx), State::Done { .. })
    });
    let (topic, chat, id) = agents.update(cx, |a, cx| {
        let topic = a.side_topic(1, &main).unwrap();
        let choice = ("fake-key", "fake-2");
        for space in [0, 2, 3] {
            assert!(a.side_topic(space, &main).is_none());
            assert!(a.side_question(space, &topic).is_err());
            assert!(
                a.start_discussion(space, &topic, choice, "No", None, cx)
                    .is_err()
            );
        }
        for unavailable in [("fake-key", ""), ("fake-key", "gone"), ("other", "fake-2")] {
            assert!(
                a.start_discussion(1, &topic, unavailable, "No", None, cx)
                    .is_err()
            );
        }
        let task = a.task_mut(&main).unwrap();
        task.temporary = true;
        assert!(a.side_topic(1, &main).is_none());
        let task = a.task_mut(&main).unwrap();
        task.temporary = false;
        task.dismissed = true;
        assert!(
            a.start_discussion(1, &topic, choice, "No", None, cx)
                .is_err()
        );
        let task = a.task_mut(&main).unwrap();
        task.dismissed = false;
        task.labels.restricted = true;
        assert!(a.side_topic(1, &main).is_none());
        let task = a.task_mut(&main).unwrap();
        task.labels.restricted = false;
        task.asked = "password: never".into();
        assert!(a.side_question(1, &topic).is_err());
        a.task_mut(&main).unwrap().asked = "Main only".into();
        let chat = a
            .start_discussion(1, &topic, choice, "Independent", None, cx)
            .unwrap();
        let id = a.discussion(1, &chat).unwrap().to_string();
        (topic, chat, id)
    });
    until(cx, |cx| {
        matches!(state_of(&agents, &id, cx), State::Done { .. })
    });
    assert_eq!(last_sent(&fixture)["log"], json!([{"user":"Independent"}]));
    agents.update(cx, |a, cx| {
        assert!(a.discussion(2, &chat).is_none());
        assert!(a.discuss(3, &topic, &chat, "Private", cx).is_err());
        a.tasks.accounts.clear();
        assert!(a.discuss(1, &topic, &chat, "Gone", cx).is_err());
        a.task_mut(&id).unwrap().dismissed = true;
        assert!(a.discussion(1, &chat).is_none());
        a.task_mut(&main).unwrap().deleted = true;
        assert!(a.side_question(1, &topic).is_err());
    });
    assert_eq!(fixture.seen.lock().unwrap().len(), 3);
}
