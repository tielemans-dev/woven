use super::*;
use crate::agents::runner::Failure;
use crate::agents::task::TaskAction;
use crate::agents::task::handed::NEW_THREAD;

fn quit(run: &Run, cx: &mut TestAppContext) {
    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
}

fn next(run: &Run, cx: &mut TestAppContext) -> Run {
    Run::again(run.profile.clone(), run.program.clone(), cx)
}

pub(in crate::agents::tests) fn relaunched(run: &Run, cx: &mut TestAppContext) -> Run {
    quit(run, cx);
    next(run, cx)
}

fn index(run: &Run) -> PathBuf {
    run.profile.join(kept::FOLDER).join("index.json")
}

fn rows(run: &Run) -> Vec<Value> {
    let saved = std::fs::read(index(run)).unwrap_or_default();
    let saved: Value = serde_json::from_slice(&saved).unwrap_or_default();
    saved.as_array().cloned().unwrap_or_default()
}

fn row(run: &Run, id: &Id) -> Value {
    let found = (rows(run).into_iter()).find(|row| row["id"] == json!(id.as_str()));
    found.unwrap_or_default()
}

fn archive(run: &Run, cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    (run.agents).read_with(cx, |agents, cx| {
        (agents.archived_tasks(cx).into_iter())
            .map(|task| {
                let when = crate::agents::time_or_day((task.ended / 1000.) as u64);
                (
                    task.agent.to_string(),
                    task.title.to_string(),
                    task.about_at(&when),
                )
            })
            .collect()
    })
}

fn listed(run: &Run, cx: &mut TestAppContext) -> Vec<(String, String, String)> {
    (run.agents).read_with(cx, |agents, cx| {
        (agents.kept_list(cx).into_iter())
            .map(|(agent, title, about)| (agent.to_string(), title.to_string(), about.to_string()))
            .collect()
    })
}

fn name_it(run: &Run, agent: &str, name: &str, cx: &mut TestAppContext) {
    _ = call(&run.agents, agent, "title", json!({ "text": name }), cx);
    cx.run_until_parked();
    let title = (run.agents).read_with(cx, |agents, _| agents.task(agent).unwrap().title.clone());
    assert_eq!(title, name);
}

fn start_in(run: &Run, home: u64, cx: &mut TestAppContext) -> String {
    (run.agents)
        .update(cx, |agents, cx| {
            let asked = "Find two seats to Lisbon for Saturday";
            agents.start_task(Cli::Claude, asked, None, home, Tier::default(), cx)
        })
        .expect("started")
}

fn act(run: &Run, agent: &str, action: TaskAction, cx: &mut TestAppContext) {
    (run.agents).update(cx, |agents, cx| _ = agents.task_action(agent, action, cx));
}

fn restore(run: &Run, agent: &str, cx: &mut TestAppContext) {
    let back = (run.agents).update(cx, |agents, cx| agents.restore_task(Some(agent), cx));
    assert_eq!(back.as_deref(), Some(agent));
}

fn reply(run: &Run, agent: &str, text: &str, cx: &mut TestAppContext) {
    (run.agents).update(cx, |agents, cx| agents.reply(agent, text, cx));
}

fn started(run: &Run, at: usize) -> bool {
    beside(&run.program, &format!("args.{at}")).exists()
}

#[gpui::test]
fn a_cut_short_file_of_ids_sweeps_nothing(cx: &mut TestAppContext) {
    let run = Run::new("cut-short", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&agent, cx);
    quit(&run, cx);
    cx.run_until_parked();
    let card = rows(&run)[0]["card"].as_str().unwrap().to_string();
    let card = run
        .profile
        .join(crate::agents::kept::cards::FOLDER)
        .join(card);
    assert!(card.join("log").exists());
    let whole = std::fs::read(index(&run)).unwrap();
    let cut = whole[..whole.len() / 2].to_vec();
    std::fs::write(index(&run), &cut).unwrap();

    let next = next(&run, cx);
    cx.run_until_parked();
    assert!(
        card.join("log").exists(),
        "a cut-short file swept the cards"
    );
    assert!(archive(&next, cx).is_empty());
    let kept = |run: &Run| {
        let folder = run.profile.join(kept::FOLDER);
        (std::fs::read_dir(&folder).unwrap())
            .filter_map(|entry| std::fs::read(entry.unwrap().path()).ok())
            .any(|bytes| bytes == cut)
    };
    assert!(kept(&next), "the cut-short file wasn't kept as it was");
    let again = Run::again(next.profile.clone(), next.program.clone(), cx);
    cx.run_until_parked();
    assert!(card.join("log").exists(), "a later launch swept the cards");
    assert!(kept(&again));
}

#[gpui::test]
fn only_a_task_brought_back_says_its_assistant_still_has_it(cx: &mut TestAppContext) {
    let run = Run::new("still-has", cx);
    let done = run.start(Cli::Claude, cx);
    run.ran(1);
    assert_eq!(run.ilo_lines(&done, cx), []);
    name_it(&run, &done, "Lisbon seats", cx);
    run.finish(&done, cx);
    assert_eq!(run.ilo_lines(&done, cx), []);
    assert!(!run.talk(&done, cx).lines.is_empty());
    let stopped = run.start(Cli::Claude, cx);
    run.ran(2);
    name_it(&run, &stopped, "Porto seats", cx);
    act(&run, &stopped, TaskAction::Stop, cx);
    assert_eq!(
        run.ilo_lines(&stopped, cx),
        [IloKind::YouStopped {
            pages: 0,
            client: None
        }]
    );

    quit(&run, cx);
    let next = next(&run, cx);
    let past = archive(&next, cx);
    assert_eq!(past.len(), 2);
    for (past, ..) in &past {
        assert_eq!(next.talk(past, cx).lines.len(), 1);
        assert_eq!(next.ilo_lines(past, cx), [IloKind::KeptHere]);
    }
}

#[gpui::test]
fn the_tasks_a_run_before_left_are_listed_by_their_profile(cx: &mut TestAppContext) {
    let run = Run::new("latest", cx);
    for (at, name) in ["Lisbon seats", "Porto seats", "Faro seats"]
        .into_iter()
        .enumerate()
    {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        run.finish(&agent, cx);
    }
    let kept = |run: &Run, cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| {
            (agents.kept_cards(cx).into_iter())
                .map(|card| (card.title.to_string(), card.home))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(kept(&run, cx), []);
    quit(&run, cx);
    let mut saved = rows(&run);
    for row in &mut saved {
        match row["title"].as_str() {
            Some("Porto seats") => row["ended"] = json!(row["ended"].as_u64().unwrap() - 3600),
            Some("Faro seats") => row["profile"] = json!("Profile 2"),
            _ => row["ended"] = json!(row["ended"].as_u64().unwrap() + 60),
        }
    }
    std::fs::write(index(&run), serde_json::to_vec(&saved).unwrap()).unwrap();

    let next = next(&run, cx);
    assert_eq!(archive(&next, cx).len(), 3);
    let both = [
        ("Lisbon seats".to_string(), 1),
        ("Porto seats".to_string(), 1),
    ];
    assert_eq!(kept(&next, cx), both);
    next.browser.profiles.borrow_mut().push((2, "Profile 2"));
    let all = kept(&next, cx);
    assert_eq!(all.len(), 3);
    assert!(all.contains(&("Faro seats".to_string(), 2)), "{all:?}");
    let cards = (next.agents).read_with(cx, |agents, cx| agents.kept_cards(cx));
    for card in &cards {
        assert!(card.replies && card.steps.is_empty() && card.pages.is_empty());
        assert_eq!(card.space, 0);
        assert!(card.ended_at.is_some(), "{} says no time", card.title);
        assert_eq!(
            (card.line.as_ref(), card.last_tab),
            (None, None),
            "{}",
            card.title
        );
    }
    assert!((next.agents).read_with(cx, |agents, cx| agents.shown_cards(cx).is_empty()));

    let lisbon = cards[0].agent.to_string();
    restore(&next, &lisbon, cx);
    assert!(!kept(&next, cx).iter().any(|card| card.0 == "Lisbon seats"));
    let shown = (next.agents).read_with(cx, |agents, cx| agents.shown_cards(cx));
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].agent.as_ref(), lisbon);
    (next.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert_eq!(kept(&next, cx), []);
}

#[gpui::test]
fn a_profile_has_no_more_kept_cards_than_the_composer_shows(cx: &mut TestAppContext) {
    let most = crate::tokens::shell::composer::CARDS as usize;
    let run = Run::new("cap", cx);
    for at in 0..most + 3 {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, &format!("Task {at}"), cx);
        run.finish(&agent, cx);
    }
    quit(&run, cx);
    let mut saved = rows(&run);
    assert_eq!(saved.len(), most + 3);
    for row in &mut saved {
        let title = row["title"].as_str().unwrap().to_string();
        let at: u64 = title.trim_start_matches("Task ").parse().unwrap();
        row["ended"] = json!(1_700_000_000 + at * 60);
        if at == 0 {
            row["profile"] = json!("Profile 2");
        }
    }
    std::fs::write(index(&run), serde_json::to_vec(&saved).unwrap()).unwrap();

    let next = next(&run, cx);
    next.browser.profiles.borrow_mut().push((2, "Profile 2"));
    let kept: Vec<(String, u64)> = (next.agents).read_with(cx, |agents, cx| {
        (agents.kept_cards(cx).into_iter())
            .map(|card| (card.title.to_string(), card.home))
            .collect()
    });
    let mut newest: Vec<(String, u64)> = (0..most)
        .map(|back| (format!("Task {}", most + 2 - back), 1))
        .collect();
    newest.push(("Task 0".to_string(), 2));
    assert_eq!(kept, newest);
    assert_eq!(archive(&next, cx).len(), most + 3);
}

pub(crate) fn after_a_quit(title: &str, cx: &mut TestAppContext) -> (Entity<Agents>, String) {
    let run = Run::new("road", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    name_it(&run, &agent, title, cx);
    opens_a_page(&run.agents, &agent, cx);
    run.finish(&agent, cx);
    let space = (run.agents).read_with(cx, |agents, _| agents.task(&agent).unwrap().space);
    let in_space = |browser: &Made, space: u64| -> Vec<_> {
        let tabs = browser.tabs.borrow();
        tabs.iter().filter(|tab| tab.1 == space).copied().collect()
    };
    let pages = in_space(&run.browser, space);
    assert_eq!(pages.len(), 1);
    (run.agents).update(cx, |agents, cx| agents.end_tasks(false, cx));
    assert!(run.browser.deleted.borrow().is_empty());

    let next = next(&run, cx);
    let users = in_space(&next.browser, 1);
    next.browser.task_spaces.borrow_mut().push(space);
    next.browser.tabs.borrow_mut().extend(pages);
    next.browser.agent_spaces.borrow_mut().clear();
    let copies = (next.agents).read_with(cx, |agents, _| agents.tasks_dir().join("task-9 files"));
    std::fs::create_dir_all(&copies).unwrap();
    std::fs::write(copies.join("seats.pdf"), "two seats").unwrap();
    (next.agents).update(cx, |agents, cx| agents.end_old_tasks(cx));
    assert!(!copies.exists(), "a crash's copies stayed");
    assert_eq!(*next.browser.deleted.borrow(), [space]);
    assert_eq!(in_space(&next.browser, 1), users);
    assert!(in_space(&next.browser, space).is_empty());
    let past = archive(&next, cx)[0].0.clone();
    (next.agents, past)
}

pub(crate) fn opens_a_page(agents: &Entity<Agents>, agent: &str, cx: &mut TestAppContext) -> u64 {
    let url = json!({ "url": "https://www.example.com/timetable" });
    _ = call(agents, agent, "open_tab", url, cx);
    cx.run_until_parked();
    agents.read_with(cx, |agents, _| agents.task(agent).unwrap().space)
}

#[gpui::test]
fn a_finished_task_is_there_after_a_quit_and_takes_a_reply(cx: &mut TestAppContext) {
    let run = Run::new("past", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    name_it(&run, &agent, "Lisbon seats", cx);
    let url = json!({ "url": "https://www.example.com/timetable" });
    _ = call(&run.agents, &agent, "open_tab", url, cx);
    cx.run_until_parked();
    run.finish(&agent, cx);

    let saved = rows(&run);
    assert_eq!(saved.len(), 1);
    let mut keys: Vec<&str> = (saved[0].as_object().unwrap().keys())
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["card", "cli", "ended", "id", "profile", "state", "title"]
    );
    assert_eq!(saved[0]["id"], json!(id.as_str()));
    let card = saved[0]["card"].as_str().unwrap();
    assert!(kept::cards::CardId::parse(card).is_some() && !card.contains(id.as_str()));
    assert_eq!(saved[0]["cli"], json!("claude"));
    assert_eq!(saved[0]["title"], json!("Lisbon seats"));
    assert_eq!(saved[0]["state"], json!("done"));
    assert_eq!(saved[0]["profile"], json!("Default"));
    assert!(
        saved[0]["ended"]
            .as_u64()
            .is_some_and(|at| at > 1_700_000_000)
    );
    let text = std::fs::read_to_string(index(&run)).unwrap();
    for never in [
        "Find two seats",
        "Saturday",
        "example.com",
        "Trains to Lisbon",
        "timetable",
        "car 4",
    ] {
        assert!(!text.contains(never), "the file has {never:?}");
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(index(&run)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    quit(&run, cx);
    assert_eq!(rows(&run), saved, "a quit changed a finished task's row");
    let next = next(&run, cx);
    assert!(next.purged(cx).is_empty());
    assert!(next.folder(&id).exists());
    assert_eq!(next.kept(cx), (1, 0));
    let archived = archive(&next, cx);
    assert_eq!(archived.len(), 1);
    let (past, title, about) = archived[0].clone();
    assert_eq!(title, "Lisbon seats");
    assert!(about.starts_with(&format!("{PRODUCT} · ")), "{about}");
    assert!(!about.contains("Done"), "{about}");
    assert_eq!(listed(&next, cx), archived);
    (next.agents).read_with(cx, |agents, _| {
        let task = agents.task(&past).unwrap();
        assert!(task.asked.is_empty() && task.page.is_none());
        assert!(task.messages.is_empty() && task.trace.is_empty());
        assert_eq!((task.home, task.space), (0, 0));
    });
    assert!(next.browser.made.borrow().is_empty());
    assert!(!started(&next, 2));
    let talk = next.talk(&past, cx);
    assert_eq!(talk.lines.len(), 1);
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::KeptHere]);
    assert!((next.agents).update(cx, |agents, cx| agents.take_ended(cx).is_empty()));

    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, first) = next.ran(2);
    assert_eq!(after(&args, "--resume"), Some(id.as_str()));
    assert!(!args.iter().any(|arg| arg == "--session-id"));
    assert_eq!(first, "And for Sunday?");
    assert_eq!(next.ran_in(2), next.folder(&id));
    assert_eq!(
        next.ilo_lines(&past, cx),
        [IloKind::Resumed {
            tier: Tier::default()
        }]
    );
    let url = json!({ "url": "https://www.example.com/sunday" });
    _ = call(&next.agents, &past, "open_tab", url, cx);
    cx.run_until_parked();
    assert_eq!(
        next.browser.made.borrow().last(),
        Some(&(past.clone(), "Claude like 1".to_string()))
    );
    next.said(&past, Out::Said("Two at 10:35.".into()), cx);
    next.said(&past, Out::Ended(None), cx);
    let again = row(&next, &id);
    assert_eq!(again["title"], json!("Lisbon seats"));
    assert_eq!(again["state"], json!("done"));
    assert!(again["ended"].as_u64() >= saved[0]["ended"].as_u64());
    assert!(
        !std::fs::read_to_string(index(&next))
            .unwrap()
            .contains("Sunday")
    );
    reply(&next, &past, "And Monday?", cx);
    let lines = next.ilo_lines(&past, cx);
    let resumed = |kind: &&IloKind| matches!(kind, IloKind::Resumed { .. });
    assert_eq!(lines.iter().filter(resumed).count(), 1, "{lines:?}");
}

#[gpui::test]
fn a_kept_cards_line_and_picture_come_back_after_a_quit(cx: &mut TestAppContext) {
    use super::cards::{last_page, picture, pictured};
    let run = Run::new("finding", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let tab = last_page(&run, &agent, cx);
    pictured(&run, &agent, tab, Some(picture()), cx);
    name_it(&run, &agent, "Lisbon seats", cx);
    run.finish(&agent, cx);
    let line = (run.agents).read_with(cx, |agents, cx| {
        agents.card(agents.task(&agent).unwrap(), cx).line
    });
    assert_eq!(line.as_deref(), Some("Two seats at 9:05, car 4."));

    quit(&run, cx);
    cx.run_until_parked();
    let next = next(&run, cx);
    let past = archive(&next, cx)[0].0.clone();
    let kept = |next: &Run, cx: &mut TestAppContext| {
        (next.agents).read_with(cx, |agents, cx| {
            let card = (agents.kept_cards(cx).into_iter()).find(|card| card.agent == past.as_str());
            card.expect("no kept card")
        })
    };
    let first = kept(&next, cx);
    assert_eq!(first.title, "Lisbon seats");
    assert!(
        first.line.is_none() && first.kept_picture.is_none(),
        "{first:?}"
    );

    cx.run_until_parked();
    let card = kept(&next, cx);
    assert_eq!(card.line.as_deref(), Some("Two seats at 9:05, car 4."));
    assert_eq!(
        card.kept_picture.as_ref().map(|plate| plate.size),
        Some((2, 2))
    );
    let back = (next.agents).read_with(cx, |agents, cx| {
        agents.card(agents.task(&past).unwrap(), cx)
    });
    assert_eq!(back.line, card.line);
    for (_, title, about) in listed(&next, cx).into_iter().chain(archive(&next, cx)) {
        assert!(
            !title.contains("car 4") && !about.contains("car 4"),
            "{title} {about}"
        );
    }
    let text = std::fs::read_to_string(index(&next)).unwrap();
    assert!(!text.contains("car 4"), "the file has the finding");

    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    next.ran(2);
    let replied = (next.agents).read_with(cx, |agents, cx| {
        agents.card(agents.task(&past).unwrap(), cx)
    });
    assert!(replied.line.is_none(), "{:?}", replied.line);
    assert!(replied.kept_picture.is_none());
}

#[gpui::test]
fn a_kept_threads_log_comes_back_only_when_it_is_shown(cx: &mut TestAppContext) {
    use crate::agents::task::Line;
    use crate::agents::task::ilo::IloKind;
    let run = Run::new("log-back", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    name_it(&run, &agent, "Lisbon seats", cx);
    let result = json!({ "result": "Two seats at 9:05, car 4." });
    _ = call(&run.agents, &agent, "finish", result, cx);
    cx.run_until_parked();
    run.finish(&agent, cx);
    quit(&run, cx);
    cx.run_until_parked();
    let next = next(&run, cx);
    let past = archive(&next, cx)[0].0.clone();
    cx.run_until_parked();
    let shown = |next: &Run, cx: &mut TestAppContext| {
        (next.agents).read_with(cx, |agents, cx| {
            let talk = agents.conversation(&past, cx).expect("no conversation");
            let answer = (talk.lines.iter())
                .position(|line| matches!(line, Line::Said(text) if text.contains("car 4")));
            let at = |at: usize| talk.finished.iter().any(|(line, _)| *line == at);
            let pressed = (talk.lines.iter()).any(|line| match line {
                Line::Ilo(line) => !line.settled && matches!(line.kind, IloKind::Kept { .. }),
                Line::Trace(trace) => trace.running,
                _ => false,
            });
            let asked_twice = (talk.lines.iter())
                .any(|line| matches!(line, Line::You(text, _) if *text == talk.asked));
            (answer.map(at), pressed, asked_twice)
        })
    };
    assert_eq!(shown(&next, cx), (None, false, false));

    (next.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
    cx.run_until_parked();
    assert_eq!(shown(&next, cx), (Some(true), false, false));

    (next.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    cx.run_until_parked();
    assert_eq!(shown(&next, cx).0, None);
}

#[gpui::test]
fn removing_a_kept_task_takes_its_cards_line_and_picture(cx: &mut TestAppContext) {
    let run = Run::new("finding-removed", cx);
    for at in 1..=2 {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at);
        run.finish(&agent, cx);
    }
    quit(&run, cx);
    cx.run_until_parked();
    let next = next(&run, cx);
    cx.run_until_parked();
    let findings = |next: &Run, cx: &mut TestAppContext| {
        (next.agents).read_with(cx, |agents, cx| {
            (agents.kept_cards(cx).into_iter())
                .map(|card| {
                    (
                        card.agent.to_string(),
                        card.line.unwrap_or_default().to_string(),
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let before = findings(&next, cx);
    assert_eq!(before.len(), 2, "{before:?}");
    assert!(
        before.iter().all(|(_, finding)| !finding.is_empty()),
        "{before:?}"
    );

    let first = before[0].0.clone();
    (next.agents).update(cx, |agents, cx| agents.remove_kept_task(&first, cx));
    cx.run_until_parked();
    let after = (next.agents).read_with(cx, |agents, cx| {
        agents.card(agents.task(&first).unwrap(), cx).line
    });
    assert!(after.is_none(), "{after:?}");
    let other = findings(&next, cx);
    assert!(
        other
            .iter()
            .any(|(agent, finding)| *agent != first && !finding.is_empty())
    );

    (next.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    cx.run_until_parked();
    let all = (next.agents).read_with(cx, |agents, cx| {
        (agents.tasks.tasks.iter())
            .map(|task| agents.card(task, cx).line.unwrap_or_default().to_string())
            .collect::<Vec<_>>()
    });
    assert!(all.iter().all(String::is_empty), "{all:?}");
}

#[gpui::test]
fn full_access_picked_on_an_ended_task_isnt_kept_across_a_quit(cx: &mut TestAppContext) {
    let run = Run::new("picked-quit", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&agent, cx);
    act(&run, &agent, TaskAction::PickTier(Tier::Full), cx);
    let tier = |run: &Run, agent: &str, cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| agents.task(agent).unwrap().tier)
    };
    assert_eq!(tier(&run, &agent, cx), Tier::Full);
    quit(&run, cx);
    let next = next(&run, cx);
    let past = archive(&next, cx)[0].0.clone();
    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    next.ran(2);
    assert_eq!(tier(&next, &past, cx), Tier::Work);
}

#[gpui::test]
fn a_past_task_whose_conversation_went_stays_as_it_ended(cx: &mut TestAppContext) {
    let run = Run::new("past-gone", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    name_it(&run, &agent, "Lisbon seats", cx);
    run.finish(&agent, cx);
    quit(&run, cx);
    let next = next(&run, cx);
    let past = archive(&next, cx)[0].0.clone();
    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, _) = next.ran(2);
    assert_eq!(after(&args, "--resume"), Some(id.as_str()));
    let said = format!("No conversation found with session ID: {}", id.as_str());
    next.said(&past, Out::Gone(said), cx);

    assert!(matches!(next.state(&past, cx), State::Done { .. }));
    let talk = next.talk(&past, cx);
    assert!(
        talk.about.starts_with(PRODUCT) && !talk.about.contains("Done"),
        "{}",
        talk.about
    );
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::Gone]);
    assert_eq!(
        talk.lines.len(),
        1,
        "the reply that never reached it stayed"
    );
    let Some(Line::Ilo(last)) = talk.lines.last() else {
        panic!("ilo's line isn't last");
    };
    assert!(ilo::in_field(&last.kind));
    assert_eq!(ilo::buttons(last), [IloButton::StartAgain]);
    assert_eq!(row(&next, &id)["title"], Value::Null);
    assert!(listed(&next, cx).is_empty());
    reply(&next, &past, "Hello?", cx);
    cx.run_until_parked();
    assert!(!started(&next, 3));
}

#[gpui::test]
fn a_task_its_agent_never_named_keeps_no_title(cx: &mut TestAppContext) {
    let run = Run::new("untitled", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&agent, cx);
    let title = (run.agents).read_with(cx, |agents, _| agents.task(&agent).unwrap().title.clone());
    assert_eq!(title, "Find two seats to Lisbon for Saturday");
    assert_eq!(rows(&run)[0]["title"], json!(""));
    assert!(
        !std::fs::read_to_string(index(&run))
            .unwrap()
            .contains("Lisbon")
    );
    quit(&run, cx);
    let next = next(&run, cx);
    let archived = archive(&next, cx);
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].1, NEW_THREAD);
    assert!(archived[0].2.starts_with(&format!("{PRODUCT} · ")));
    act(&next, &archived[0].0, TaskAction::Delete, cx);
    act(&next, &archived[0].0, TaskAction::Undelete, cx);
    assert_eq!(rows(&next)[0]["title"], json!(""));
    assert_eq!(rows(&next)[0]["state"], json!("done"));
}

#[gpui::test]
fn each_end_comes_back_as_its_own_word(cx: &mut TestAppContext) {
    let run = Run::new("ends", cx);
    let names = ["Failed", "Limit", "Stopped", "Working", "Done"];
    let mut made = Vec::new();
    for (at, name) in names.into_iter().enumerate() {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        made.push((agent.clone(), run.id(&agent, cx)));
    }
    for (name, (agent, _)) in names.into_iter().zip(&made) {
        match name {
            "Failed" => {
                let failure = Failure::Other("It broke.".into());
                run.said(agent, Out::Ended(Some(failure)), cx)
            }
            "Limit" => {
                let resets = Failure::Limit(Some(1_900_000_000));
                run.said(agent, Out::Ended(Some(resets)), cx)
            }
            "Stopped" => act(&run, agent, TaskAction::Stop, cx),
            "Done" => run.finish(agent, cx),
            _ => {}
        }
    }
    let states = |run: &Run| -> Vec<Value> {
        (made.iter())
            .map(|(_, id)| row(run, id)["state"].clone())
            .collect()
    };
    assert_eq!(
        states(&run),
        [
            json!("failed"),
            json!("limit"),
            json!("stopped"),
            json!("failed"),
            json!("done")
        ]
    );
    let text = std::fs::read_to_string(index(&run)).unwrap();
    assert!(!text.contains("1900000000") && !text.contains("It broke"));
    quit(&run, cx);
    assert_eq!(states(&run)[3], json!("stopped"));

    let next = next(&run, cx);
    assert!(next.purged(cx).is_empty());
    let archived = archive(&next, cx);
    let about = |title: &str| {
        let found = archived.iter().find(|task| task.1 == title);
        found.unwrap_or_else(|| panic!("no {title}")).2.clone()
    };
    for (title, word) in [
        ("Failed", "Interrupted"),
        ("Limit", "At limit"),
        ("Stopped", "Stopped"),
        ("Working", "Stopped"),
        ("Done", ""),
    ] {
        let about = about(title);
        let lead = match word {
            "" => format!("{PRODUCT} · "),
            word => format!("{PRODUCT} · {word} "),
        };
        assert!(about.starts_with(&lead), "{about}");
    }
    let limit = (archived.iter().find(|task| task.1 == "Limit").unwrap())
        .0
        .clone();
    assert_eq!(next.state(&limit, cx), State::Limit { resets: None });
    assert_eq!(next.ilo_lines(&limit, cx), [IloKind::KeptHere]);
    restore(&next, &limit, cx);
    act(&next, &limit, TaskAction::Retry, cx);
    let (args, _) = next.ran(6);
    assert_eq!(after(&args, "--resume"), Some(made[1].1.as_str()));
}

#[gpui::test]
fn a_threads_entry_keeps_how_its_last_turn_ended(cx: &mut TestAppContext) {
    use crate::agents::kept::End;
    let run = Run::new("entry-ends", cx);
    let names = ["Failed", "Limit", "Stopped", "Working", "Done"];
    let mut made = Vec::new();
    for (at, name) in names.into_iter().enumerate() {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        made.push(agent);
    }
    for (name, agent) in names.into_iter().zip(&made) {
        match name {
            "Failed" => {
                let failure = Failure::Other("It broke.".into());
                run.said(agent, Out::Ended(Some(failure)), cx)
            }
            "Limit" => {
                let resets = Failure::Limit(Some(1_900_000_000));
                run.said(agent, Out::Ended(Some(resets)), cx)
            }
            "Stopped" => act(&run, agent, TaskAction::Stop, cx),
            "Done" => run.finish(agent, cx),
            _ => {}
        }
    }
    let kept = (run.agents).update(cx, |agents, cx| agents.take_ended(cx));
    let mut ends: Vec<(String, Option<End>)> = (kept.into_iter())
        .map(|(_, past)| (past.title, past.end))
        .collect();
    ends.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        ends,
        [
            ("Done".to_string(), Some(End::Done)),
            ("Failed".to_string(), Some(End::Failed)),
            ("Stopped".to_string(), Some(End::Stopped)),
        ],
        "the entries kept, by title, with how each ended"
    );
}

#[gpui::test]
fn a_task_at_work_when_the_browser_went_comes_back_interrupted(cx: &mut TestAppContext) {
    let run = Run::new("cut-off", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    let at_start = row(&run, &id);
    assert_eq!(at_start["title"], json!(""));
    assert_eq!(at_start["state"], json!("failed"));
    name_it(&run, &agent, "Lisbon seats", cx);
    let saved = rows(&run);
    assert_eq!(saved.len(), 1);
    let mut keys: Vec<&str> = (saved[0].as_object().unwrap().keys())
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["card", "cli", "ended", "id", "profile", "state", "title"]
    );
    assert_eq!(saved[0]["title"], json!("Lisbon seats"));
    assert_eq!(saved[0]["state"], json!("failed"));
    assert_eq!(saved[0]["profile"], json!("Default"));
    assert_eq!(saved[0]["ended"], at_start["ended"]);
    assert!(
        saved[0]["ended"]
            .as_u64()
            .is_some_and(|at| at > 1_700_000_000)
    );

    let file = std::fs::read(index(&run)).unwrap();
    std::fs::remove_file(index(&run)).unwrap();
    let url = json!({ "url": "https://www.example.com/timetable" });
    _ = call(&run.agents, &agent, "open_tab", url, cx);
    cx.run_until_parked();
    run.said(&agent, Out::Said("The 9:05 has two.".into()), cx);
    name_it(&run, &agent, "Lisbon seats", cx);
    assert!(!index(&run).exists(), "a step wrote the file");
    std::fs::write(index(&run), &file).unwrap();
    let text = String::from_utf8(file).unwrap();
    for never in ["Find two seats", "Saturday", "example.com", "timetable"] {
        assert!(!text.contains(never), "the file has {never:?}");
    }
    assert!(listed(&run, cx).is_empty());
    assert!(archive(&run, cx).is_empty());

    let next = next(&run, cx);
    assert!(next.purged(cx).is_empty());
    assert!(next.folder(&id).exists());
    assert_eq!(next.kept(cx), (1, 0));
    let archived = archive(&next, cx);
    assert_eq!(archived.len(), 1);
    let (past, title, about) = archived[0].clone();
    assert_eq!(title, "Lisbon seats");
    assert!(
        about.starts_with(&format!("{PRODUCT} · Interrupted ")),
        "{about}"
    );
    assert_eq!(listed(&next, cx), archived);
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::KeptHere]);
    assert!(next.browser.made.borrow().is_empty());
    assert!(!started(&next, 2));

    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, first) = next.ran(2);
    assert_eq!(after(&args, "--resume"), Some(id.as_str()));
    assert_eq!(first, "And for Sunday?");
    assert!(listed(&next, cx).is_empty());
    assert!(archive(&next, cx).is_empty());
    assert_eq!(rows(&next).len(), 1);
    quit(&next, cx);
    assert_eq!(row(&next, &id)["state"], json!("stopped"));
    assert_eq!(row(&next, &id)["title"], json!("Lisbon seats"));
}

#[gpui::test]
fn a_task_taken_up_and_cut_off_comes_back_interrupted(cx: &mut TestAppContext) {
    let run = Run::new("cut-off-again", cx);
    let mut made = Vec::new();
    for (at, name) in ["Lisbon seats", "Porto seats"].into_iter().enumerate() {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        made.push((agent.clone(), run.id(&agent, cx)));
    }
    run.finish(&made[0].0, cx);
    let resets = Failure::Limit(Some(1_900_000_000));
    run.said(&made[1].0, Out::Ended(Some(resets)), cx);
    quit(&run, cx);
    let before: Vec<Value> = made.iter().map(|(_, id)| row(&run, id)).collect();
    assert_eq!(before[0]["state"], json!("done"));
    assert_eq!(before[1]["state"], json!("limit"));

    let next = next(&run, cx);
    let archived = archive(&next, cx);
    let past = |title: &str| {
        let found = archived.iter().find(|task| task.1 == title);
        found.unwrap_or_else(|| panic!("no {title}")).0.clone()
    };
    let (done, limit) = (past("Lisbon seats"), past("Porto seats"));
    restore(&next, &done, cx);
    reply(&next, &done, "And for Sunday?", cx);
    next.ran(3);
    restore(&next, &limit, cx);
    act(&next, &limit, TaskAction::Retry, cx);
    next.ran(4);
    for ((_, id), before) in made.iter().zip(&before) {
        let now = row(&next, id);
        assert_eq!(now["state"], json!("failed"));
        assert_eq!(now["title"], before["title"]);
        assert_eq!(now["profile"], before["profile"]);
        assert!(now["ended"].as_u64() >= before["ended"].as_u64());
    }

    let last = Run::again(next.profile.clone(), next.program.clone(), cx);
    assert!(last.purged(cx).is_empty());
    let archived = archive(&last, cx);
    assert_eq!(archived.len(), 2);
    for (_, title, about) in &archived {
        assert!(
            about.starts_with(&format!("{PRODUCT} · Interrupted ")),
            "{title}: {about}"
        );
    }
}

#[gpui::test]
fn remove_takes_a_task_that_broke_off_and_its_conversation(cx: &mut TestAppContext) {
    let run = Run::new("cut-off-out", cx);
    let mut made = Vec::new();
    for (at, name) in ["Lisbon seats", "Porto seats"].into_iter().enumerate() {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        made.push(run.id(&agent, cx));
    }
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert!(run.purged(cx).is_empty());
    assert_eq!(rows(&run).len(), 2);

    let next = next(&run, cx);
    let archived = archive(&next, cx);
    assert_eq!(listed(&next, cx).len(), 2);
    let lisbon = (archived.iter().find(|task| task.1 == "Lisbon seats"))
        .unwrap()
        .0
        .clone();
    (next.agents).update(cx, |agents, cx| agents.remove_kept_task(&lisbon, cx));
    let alone = |id: &Id| json!({ "id": id.as_str(), "cli": "claude" });
    assert_eq!(row(&next, &made[0]), alone(&made[0]));
    assert_eq!(listed(&next, cx).len(), 1);
    let folder = next.folder(&made[0]);
    assert_eq!(
        next.purged(cx),
        ["purge", folder.to_str().unwrap(), "--yes"]
    );
    assert!(!folder.exists());
    assert_eq!(row(&next, &made[0]), Value::Null);
    assert_eq!(next.ilo_lines(&lisbon, cx).last(), Some(&IloKind::Gone));

    (next.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert!(listed(&next, cx).is_empty());
    next.purged(cx);
    assert!(!index(&next).exists());
    assert!(!next.folder(&made[1]).exists());
    assert_eq!(next.kept(cx), (0, 0));
}

#[gpui::test]
fn the_next_launch_removes_what_a_task_deleted_from_the_archive_kept(cx: &mut TestAppContext) {
    let run = Run::new("launch", cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    run.finish(&agent, cx);
    act(&run, &agent, TaskAction::Dismiss, cx);
    act(&run, &agent, TaskAction::Delete, cx);
    assert!(run.folder(&id).exists());
    assert!(run.purged(cx).is_empty());

    let next = next(&run, cx);
    assert!(archive(&next, cx).is_empty());
    let folder = run.folder(&id);
    assert_eq!(
        next.purged(cx),
        ["purge", folder.to_str().unwrap(), "--yes"]
    );
    assert!(!folder.exists());
    assert_eq!(next.kept(cx), (0, 0));
    assert!(!next.profile.join(kept::FOLDER).exists());
}

#[gpui::test]
fn explicitly_saved_tasks_survive_the_temporary_archive_limit(cx: &mut TestAppContext) {
    use crate::agents::task::Organization;
    let run = Run::new("saved-archive", cx);
    for at in 1..=12 {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at);
        run.finish(&agent, cx);
        run.agents.update(cx, |agents, cx| {
            agents
                .organize(1, &agent, Organization::Pin(at == 1), cx)
                .unwrap();
            agents.dismiss_task(&agent, cx);
        });
    }
    quit(&run, cx);
    let next = next(&run, cx);
    assert!(next.purged(cx).is_empty());
    assert_eq!(rows(&next).len(), 12);
    assert_eq!(archive(&next, cx).len(), 12);
    assert_eq!(
        rows(&next)
            .iter()
            .filter(|row| row["pinned"] == true)
            .count(),
        1
    );
}

#[gpui::test]
fn the_ten_that_ended_last_come_back_and_the_others_go(cx: &mut TestAppContext) {
    let run = Run::new("ten", cx);
    let mut ids = Vec::new();
    for at in 1..=12 {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at);
        name_it(&run, &agent, &format!("Task {at}"), cx);
        ids.push(run.id(&agent, cx));
        run.finish(&agent, cx);
    }
    quit(&run, cx);
    let next = next(&run, cx);
    let purged = next.purged(cx);
    assert_eq!(purged.len(), 6, "{purged:?}");
    for id in &ids[..2] {
        let folder = next.folder(id);
        assert!(purged.iter().any(|arg| arg == folder.to_str().unwrap()));
        assert!(!folder.exists());
    }
    let titles: Vec<String> = (archive(&next, cx).into_iter())
        .map(|task| task.1)
        .collect();
    let want: Vec<String> = (3..=12).rev().map(|at| format!("Task {at}")).collect();
    assert_eq!(titles, want);
    assert_eq!(rows(&next).len(), 10);
    assert_eq!(next.kept(cx), (10, 0));
}

#[gpui::test]
fn delete_remove_and_remove_all_take_a_row_out_at_once(cx: &mut TestAppContext) {
    let run = Run::new("out", cx);
    let mut made = Vec::new();
    for (at, name) in ["Lisbon seats", "Porto seats", "Faro seats"]
        .into_iter()
        .enumerate()
    {
        let agent = run.start(Cli::Claude, cx);
        run.ran(at + 1);
        name_it(&run, &agent, name, cx);
        made.push((agent.clone(), run.id(&agent, cx)));
        run.finish(&agent, cx);
    }
    let alone = |id: &Id| json!({ "id": id.as_str(), "cli": "claude" });
    let (lisbon, porto, faro) = (&made[0], &made[1], &made[2]);
    assert_eq!(listed(&run, cx).len(), 3);

    act(&run, &lisbon.0, TaskAction::Dismiss, cx);
    act(&run, &lisbon.0, TaskAction::Delete, cx);
    assert_eq!(row(&run, &lisbon.1), alone(&lisbon.1));
    assert!(!listed(&run, cx).iter().any(|task| task.0 == lisbon.0));
    act(&run, &lisbon.0, TaskAction::Undelete, cx);
    assert_eq!(row(&run, &lisbon.1)["title"], json!("Lisbon seats"));
    assert_eq!(listed(&run, cx).len(), 3);
    act(&run, &lisbon.0, TaskAction::Delete, cx);

    (run.agents).update(cx, |agents, cx| agents.remove_kept_task(&porto.0, cx));
    assert_eq!(row(&run, &porto.1), alone(&porto.1));
    assert!(!listed(&run, cx).iter().any(|task| task.0 == porto.0));
    let folder = run.folder(&porto.1);
    assert_eq!(run.purged(cx), ["purge", folder.to_str().unwrap(), "--yes"]);
    assert_eq!(row(&run, &porto.1), Value::Null);
    assert_eq!(run.ilo_lines(&porto.0, cx).last(), None);
    assert_eq!(rows(&run).len(), 2);

    quit(&run, cx);
    let next = next(&run, cx);
    let folder = next.folder(&lisbon.1);
    assert!(
        next.purged(cx)
            .contains(&folder.to_str().unwrap().to_string())
    );
    let archived = archive(&next, cx);
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].1, "Faro seats");
    assert_eq!(rows(&next), [row(&next, &faro.1)]);

    (next.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    assert_eq!(rows(&next), [alone(&faro.1)]);
    assert!(listed(&next, cx).is_empty());
    next.purged(cx);
    assert!(!index(&next).exists());
    assert!(!next.folder(&faro.1).exists());
    assert_eq!(next.kept(cx), (0, 0));
    let past = archived[0].0.clone();
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::Gone]);
    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    cx.run_until_parked();
    assert!(!started(&next, 4));
    assert!(matches!(next.state(&past, cx), State::Done { .. }));

    quit(&next, cx);
    let last = Run::again(next.profile.clone(), next.program.clone(), cx);
    assert!(archive(&last, cx).is_empty());
}

#[gpui::test]
fn a_past_task_comes_back_in_its_own_profile(cx: &mut TestAppContext) {
    let run = Run::new("profile", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let agent = start_in(&run, 7, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    run.finish(&agent, cx);
    assert_eq!(row(&run, &id)["profile"], json!("Profile 2"));
    quit(&run, cx);

    let next = next(&run, cx);
    next.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let past = archive(&next, cx)[0].0.clone();
    restore(&next, &past, cx);
    (next.agents).read_with(cx, |agents, cx| {
        assert_eq!(agents.task(&past).unwrap().home, 7);
        assert_eq!(agents.cards(7, cx).len(), 1);
        assert!(agents.cards(1, cx).is_empty());
    });
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::KeptHere]);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, _) = next.ran(2);
    assert_eq!(after(&args, "--resume"), Some(id.as_str()));
    let url = json!({ "url": "https://www.example.com/sunday" });
    _ = call(&next.agents, &past, "open_tab", url, cx);
    cx.run_until_parked();
    assert_eq!(
        next.browser.made.borrow().last(),
        Some(&(past.clone(), "Claude like 7".to_string()))
    );
}

#[gpui::test]
fn a_past_task_whose_profile_has_no_space_left_says_so(cx: &mut TestAppContext) {
    let run = Run::new("no-space", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let agent = start_in(&run, 7, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    name_it(&run, &agent, "Lisbon seats", cx);
    run.finish(&agent, cx);
    quit(&run, cx);

    let next = next(&run, cx);
    next.browser.profiles.borrow_mut().push((0, "Profile 2"));
    let past = archive(&next, cx)[0].0.clone();
    restore(&next, &past, cx);
    let lines = next.talk(&past, cx).lines;
    let [Line::Ilo(line)] = &lines[..] else {
        panic!("{lines:?}");
    };
    assert_eq!(line.kind, IloKind::NoSpace);
    assert!(ilo::in_field(&line.kind));
    assert_eq!(ilo::buttons(line), [IloButton::StartAgain]);
    reply(&next, &past, "And for Sunday?", cx);
    cx.run_until_parked();
    assert!(!started(&next, 2));

    *next.browser.profiles.borrow_mut() = vec![(9, "Profile 2")];
    (next.agents).update(cx, |agents, cx| {
        agents.profiles_are(vec!["Default".into(), "Profile 2".into()], cx)
    });
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::KeptHere]);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, _) = next.ran(2);
    assert_eq!(after(&args, "--resume"), Some(id.as_str()));
    (next.agents).read_with(cx, |agents, _| {
        assert_eq!(agents.task(&past).unwrap().home, 9);
    });
}

#[gpui::test]
fn a_past_task_whose_profile_is_gone_offers_start_again_alone(cx: &mut TestAppContext) {
    let run = Run::new("no-profile", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let agent = start_in(&run, 7, cx);
    run.ran(1);
    let id = run.id(&agent, cx);
    run.said(&agent, Out::Ended(Some(Failure::Limit(None))), cx);
    let other = run.start(Cli::Claude, cx);
    run.ran(2);
    let others = run.id(&other, cx);
    name_it(&run, &other, "Porto seats", cx);
    run.finish(&other, cx);
    quit(&run, cx);

    let next = next(&run, cx);
    let archived = archive(&next, cx);
    assert_eq!(archived.len(), 2);
    let past = (archived.iter().find(|task| task.1 == NEW_THREAD))
        .unwrap()
        .0
        .clone();
    restore(&next, &past, cx);
    let lines = next.talk(&past, cx).lines;
    let [Line::Ilo(line)] = &lines[..] else {
        panic!("{lines:?}");
    };
    assert_eq!(line.kind, IloKind::NoProfile);
    assert!(ilo::in_field(&line.kind));
    assert_eq!(ilo::buttons(line), [IloButton::StartAgain]);
    reply(&next, &past, "And for Sunday?", cx);
    act(&next, &past, TaskAction::Retry, cx);
    cx.run_until_parked();
    assert!(!started(&next, 3));
    assert_eq!(next.state(&past, cx), State::Limit { resets: None });
    (next.agents).read_with(cx, |agents, _| {
        let task = agents.task(&past).unwrap();
        assert!(task.messages.is_empty() && task.space == 0);
    });
    assert!(next.browser.made.borrow().is_empty());
    assert_eq!(
        (next.agents).read_with(cx, |agents, cx| agents.cards(1, cx).len()),
        1
    );

    assert!(listed(&next, cx).iter().any(|task| task.0 == past));
    (next.agents).update(cx, |agents, cx| agents.remove_kept_task(&past, cx));
    let folder = next.folder(&id);
    assert_eq!(
        next.purged(cx),
        ["purge", folder.to_str().unwrap(), "--yes"]
    );
    assert_eq!(rows(&next), [row(&next, &others)]);
    assert_eq!(next.ilo_lines(&past, cx), [IloKind::Gone]);
    let porto = (archived.iter().find(|task| task.1 == "Porto seats"))
        .unwrap()
        .0
        .clone();
    reply(&next, &porto, "And for Sunday?", cx);
    let (args, _) = next.ran(3);
    assert_eq!(after(&args, "--resume"), Some(others.as_str()));
}

#[gpui::test]
fn a_profiles_deletion_removes_its_kept_tasks(cx: &mut TestAppContext) {
    let run = Run::new("deleted", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let before = start_in(&run, 7, cx);
    run.ran(1);
    let old = run.id(&before, cx);
    run.finish(&before, cx);
    let stays = run.start(Cli::Claude, cx);
    run.ran(2);
    let staying = run.id(&stays, cx);
    run.finish(&stays, cx);
    quit(&run, cx);

    let next = next(&run, cx);
    next.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let profiles = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>()
    };
    let both = profiles(&["Default", "Profile 2"]);
    (next.agents).update(cx, |agents, cx| agents.profiles_are(both.clone(), cx));
    let new = start_in(&next, 7, cx);
    next.ran(3);
    let newer = next.id(&new, cx);
    next.finish(&new, cx);
    assert_eq!(rows(&next).len(), 3);
    assert!(next.purged(cx).is_empty());
    (next.agents).update(cx, |agents, cx| agents.profiles_are(Vec::new(), cx));
    (next.agents).update(cx, |agents, cx| agents.profiles_are(both, cx));
    assert!(next.purged(cx).is_empty());

    let one = profiles(&["Default"]);
    (next.agents).update(cx, |agents, cx| agents.profiles_are(one, cx));
    assert_eq!(row(&next, &old).get("title"), None);
    assert_eq!(row(&next, &newer).get("title"), None);
    let purged = next.purged(cx);
    assert_eq!(purged.len(), 6, "{purged:?}");
    for id in [&old, &newer] {
        let folder = next.folder(id);
        assert!(purged.contains(&folder.to_str().unwrap().to_string()));
        assert!(!folder.exists());
    }
    assert_eq!(rows(&next), [row(&next, &staying)]);
    assert_eq!(listed(&next, cx).len(), 1);
    assert_eq!(next.ilo_lines(&new, cx).last(), None);
}

#[gpui::test]
fn a_past_task_has_no_token_while_threads_are_off(cx: &mut TestAppContext) {
    let run = Run::new("threads-off", cx);
    let done = run.start(Cli::Claude, cx);
    run.ran(1);
    name_it(&run, &done, "Lisbon seats", cx);
    run.finish(&done, cx);
    quit(&run, cx);
    let path = run.profile.join("agents.json");
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    saved["threads"] = json!(false);
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, Some(path), cx);
    agents.update(cx, |agents, cx| agents.load(&saved.to_string(), cx));
    let listed = agents.read_with(cx, |agents, cx| agents.archived_tasks(cx).len());
    assert_eq!(listed, 1, "the past task isn't listed");
    let tokens = |cx: &mut TestAppContext| {
        agents.read_with(cx, |agents, _| {
            let tokens = agents.tokens.lock().unwrap();
            tokens.values().filter(|agent| is_task_id(agent)).count()
        })
    };
    assert_eq!(tokens(cx), 0, "a past task has a token with threads off");
    agents.update(cx, |agents, cx| agents.set_threads(true, cx));
    assert_eq!(tokens(cx), 1, "on again, the past task has none");
}

fn kept_and_back(name: &str, cx: &mut TestAppContext) -> (Run, Run, String, PathBuf) {
    let run = Run::new(name, cx);
    let agent = run.start(Cli::Claude, cx);
    run.ran(1);
    name_it(&run, &agent, "Lisbon seats", cx);
    let result = json!({ "result": "Two seats at 9:05, car 4." });
    _ = call(&run.agents, &agent, "finish", result, cx);
    cx.run_until_parked();
    run.finish(&agent, cx);
    quit(&run, cx);
    cx.run_until_parked();
    let next = next(&run, cx);
    let past = archive(&next, cx)[0].0.clone();
    cx.run_until_parked();
    let card = (next.agents).read_with(cx, |agents, _| {
        (agents.tasks.kept.of(&past).expect("nothing kept"))
            .card
            .clone()
    });
    let log = next
        .profile
        .join(kept::cards::FOLDER)
        .join(card.as_str())
        .join("log");
    (run, next, past, log)
}

#[gpui::test]
fn a_past_thread_whose_conversation_went_goes_on_from_its_kept_log(cx: &mut TestAppContext) {
    let (_run, next, past, _) = kept_and_back("gone-from-log", cx);
    (next.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
    cx.run_until_parked();
    restore(&next, &past, cx);
    reply(&next, &past, "And for Sunday?", cx);
    let (args, _) = next.ran(2);
    let id = after(&args, "--resume").expect("it resumed").to_string();
    let said = format!("No conversation found with session ID: {id}");
    next.said(&past, Out::Gone(said), cx);
    let lines = next.ilo_lines(&past, cx);
    assert!(!lines.iter().any(ilo::in_field), "{lines:?}");

    reply(&next, &past, "Hello?", cx);
    let (args, first) = next.ran(3);
    assert_eq!(after(&args, "--resume"), None, "{args:?}");
    assert!(first.contains("Two seats at 9:05, car 4."), "{first}");
    assert!(first.ends_with("Me: Hello?"), "{first}");
}

fn stored(next: &Run, past: &str, cx: &mut TestAppContext) -> Vec<kept::log::Record> {
    cx.run_until_parked();
    let card = (next.agents).read_with(cx, |agents, _| {
        (agents.tasks.kept.of(past).expect("nothing kept"))
            .card
            .clone()
    });
    let root = next.profile.join(kept::cards::FOLDER);
    kept::cards::read_log(&root, &card).expect("its log")
}

fn answered(next: &Run, past: &str, cx: &mut TestAppContext) {
    next.said(past, Out::Said("Row 12 has a window seat.".into()), cx);
    next.said(past, Out::Ended(None), cx);
    assert!(matches!(next.state(past, cx), State::Done { .. }));
}

fn drawn_at(next: &Run, past: &str, texts: &[&str], cx: &mut TestAppContext) -> Vec<Option<usize>> {
    let talk = next.talk(past, cx);
    (texts.iter())
        .map(|text| {
            (talk.lines.iter()).position(|line| match line {
                Line::Said(said) | Line::You(said, _) => said.contains(text),
                _ => false,
            })
        })
        .collect()
}

#[gpui::test]
fn a_reply_keeps_a_kept_threads_log_over_its_new_turn(cx: &mut TestAppContext) {
    use kept::log::Record;
    let (_run, next, past, _) = kept_and_back("log-at-reply", cx);
    (next.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
    cx.run_until_parked();
    let earlier = stored(&next, &past, cx);

    restore(&next, &past, cx);
    reply(&next, &past, "And a window seat?", cx);
    let (_, first) = next.ran(2);
    assert_eq!(
        first, "And a window seat?",
        "the assistant was sent more than the reply"
    );
    cx.run_until_parked();
    let at = drawn_at(&next, &past, &["car 4", "a window seat?"], cx);
    assert!(
        matches!(at[..], [Some(old), Some(new)] if old < new),
        "the kept answer isn't drawn over the reply: {at:?}"
    );
    let talk = next.talk(&past, cx);
    assert!(
        talk.finished.iter().any(|(line, _)| Some(*line) == at[0]),
        "the kept answer lost its time"
    );

    answered(&next, &past, cx);
    let after = stored(&next, &past, cx);
    assert_eq!(
        after[..earlier.len()],
        earlier[..],
        "the earlier records changed"
    );
    let new = &after[earlier.len()..];
    assert!(
        new.iter()
            .any(|record| matches!(record, Record::You(text) if text == "And a window seat?")),
        "the reply's own words aren't kept under the earlier log: {new:?}"
    );
    assert!(
        new.iter().any(|record| matches!(record, Record::Said(text) | Record::Answer { text, .. } if text.contains("Row 12"))),
        "the new answer isn't kept: {new:?}"
    );
    let opens = |record: &Record| matches!(record, Record::Chip(_));
    assert_eq!(
        after.iter().filter(|record| opens(record)).count(),
        earlier.iter().filter(|record| opens(record)).count()
    );
    assert!(
        matches!(earlier.first(), Some(Record::You(text)) if text.starts_with("Find two seats")),
        "{earlier:?}"
    );
    let asked = |records: &[Record]| {
        (records.iter())
            .filter(
                |record| matches!(record, Record::You(text) if text.starts_with("Find two seats")),
            )
            .count()
    };
    assert_eq!(asked(&after), 1, "what was asked is kept twice: {after:?}");

    reply(&next, &past, "And on Sunday?", cx);
    let input = beside(&next.program, "in.2");
    for _ in 0..500 {
        if wait_for(&input).lines().count() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let sent = wait_for(&input);
    assert_eq!(
        sent.lines().count(),
        2,
        "the second reply wasn't sent: {sent}"
    );
    let so_far = (next.agents).read_with(cx, |agents, _| {
        crate::agents::task::conversation(agents.task(&past).expect("the thread"))
    });
    for text in [sent.as_str(), so_far.as_str()] {
        assert!(
            !text.contains("car 4"),
            "the kept log reached the assistant: {text}"
        );
    }
    assert!(so_far.contains("And a window seat?") && so_far.contains("And on Sunday?"));
    answered(&next, &past, cx);
    let twice = stored(&next, &past, cx);
    assert_eq!(twice[..after.len()], after[..], "the first turn changed");
    let asked = (twice.iter())
        .filter(|record| matches!(record, Record::You(text) if text == "And a window seat?"))
        .count();
    assert_eq!(asked, 1, "a second Done kept a turn twice: {twice:?}");
}

#[gpui::test]
fn a_kept_log_too_full_or_not_yet_read_at_a_done_is_left_as_it_was(cx: &mut TestAppContext) {
    use kept::log::{MOST, Record};
    let (_run, next, past, file) = kept_and_back("log-full", cx);
    let card = (next.agents).read_with(cx, |agents, _| {
        (agents.tasks.kept.of(&past).expect("nothing kept"))
            .card
            .clone()
    });
    let root = next.profile.join(kept::cards::FOLDER);
    let words = "a".repeat(1000);
    let records: Vec<Record> = (0..MOST / 1010)
        .map(|_| Record::You(words.clone()))
        .collect();
    let full = kept::log::write(&records).expect("under the cap");
    assert!(kept::cards::write(
        &root,
        &card,
        Some("Two seats."),
        &kept::cards::Picture::Leave,
        Some(&full)
    ));
    (next.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
    cx.run_until_parked();
    restore(&next, &past, cx);
    reply(&next, &past, "And a window seat?", cx);
    next.ran(2);
    next.said(&past, Out::Said("x".repeat(20_000)), cx);
    next.said(&past, Out::Ended(None), cx);
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        full,
        "the full log was replaced"
    );

    quit(&next, cx);
    cx.run_until_parked();
    let again = Run::again(next.profile.clone(), next.program.clone(), cx);
    let shown = archive(&again, cx)[0].0.clone();
    (again.agents).update(cx, |agents, cx| agents.task_shown(&shown, cx));
    cx.run_until_parked();
    let talk = again.talk(&shown, cx);
    let drawn = (talk.lines.iter())
        .filter(|line| matches!(line, Line::You(text, _) if *text == words))
        .count();
    assert_eq!(
        drawn,
        records.len(),
        "the next launch didn't draw the earlier log"
    );

    let (_run, late, past, file) = kept_and_back("log-late", cx);
    let before = std::fs::read(&file).unwrap();
    (late.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
    restore(&late, &past, cx);
    reply(&late, &past, "And a window seat?", cx);
    late.ran(2);
    late.said(&past, Out::Said("Row 12.".into()), cx);
    late.said(&past, Out::Ended(None), cx);
    cx.run_until_parked();
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "a Done before the read replaced the log"
    );
}

#[gpui::test]
fn removing_a_replied_kept_thread_takes_its_log(cx: &mut TestAppContext) {
    for all in [false, true] {
        let (_run, next, past, file) = kept_and_back(if all { "log-all" } else { "log-one" }, cx);
        (next.agents).update(cx, |agents, cx| agents.task_shown(&past, cx));
        cx.run_until_parked();
        restore(&next, &past, cx);
        reply(&next, &past, "And a window seat?", cx);
        next.ran(2);
        answered(&next, &past, cx);
        cx.run_until_parked();
        assert!(file.exists());
        (next.agents).update(cx, |agents, cx| match all {
            true => agents.remove_kept_tasks(cx),
            false => agents.remove_kept_task(&past, cx),
        });
        cx.run_until_parked();
        assert_eq!(drawn_at(&next, &past, &["car 4"], cx), [None], "all: {all}");
        assert!(!file.exists(), "all: {all}: the log is still there");
    }
}

#[gpui::test]
fn remove_all_and_clear_count_what_they_remove(cx: &mut TestAppContext) {
    let run = Run::new("count", cx);
    let done = run.start(Cli::Claude, cx);
    run.ran(1);
    run.finish(&done, cx);
    let working = run.start(Cli::Claude, cx);
    run.ran(2);
    assert_eq!(run.kept(cx).0, 2, "both threads are kept");
    let profile = (run.agents).read_with(cx, |agents, _| {
        agents.tasks.kept.of(&done).unwrap().profile.clone()
    });
    let counts = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| {
            (
                agents.removable_kept(None),
                agents.removable_kept(Some(&profile)),
            )
        })
    };
    assert_eq!(counts(cx), (1, 1), "the thread at work keeps its own");
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    cx.run_until_parked();
    assert_eq!(run.kept(cx).0, 1, "it removed what it asked for");
    assert_eq!(counts(cx), (0, 0));
    assert!(
        run.agents
            .read_with(cx, |agents, _| agents.task(&working).is_some())
    );
}
