use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};

use super::past::opens_a_page;
use super::*;
use crate::agents::kept::cards::{self, CardId};

pub(super) fn picture() -> Arc<RenderImage> {
    let pixels = RgbaImage::from_pixel(2, 2, image::Rgba([40, 80, 120, 255]));
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

pub(super) fn last_page(run: &Run, agent: &str, cx: &mut TestAppContext) -> u64 {
    let space = opens_a_page(&run.agents, agent, cx);
    let tabs = run.browser.tabs.borrow();
    tabs.iter()
        .rev()
        .find(|tab| tab.1 == space)
        .expect("its page")
        .0
}

pub(super) fn pictured(
    run: &Run,
    agent: &str,
    tab: u64,
    picture: Option<Arc<RenderImage>>,
    cx: &mut TestAppContext,
) {
    (run.agents).update(cx, |agents, cx| {
        agents.card_pictured(agent, tab, picture, cx)
    });
}

fn root(run: &Run) -> PathBuf {
    run.profile.join(cards::FOLDER)
}

fn card_id(run: &Run, agent: &str, cx: &mut TestAppContext) -> CardId {
    (run.agents).read_with(cx, |agents, _| {
        (agents.tasks.kept.of(agent).expect("nothing kept"))
            .card
            .clone()
    })
}

fn card(run: &Run, agent: &str, cx: &mut TestAppContext) -> cards::Card {
    cx.run_until_parked();
    cards::read(&root(run), &card_id(run, agent, cx))
}

fn kept_log(
    run: &Run,
    agent: &str,
    cx: &mut TestAppContext,
) -> Option<Vec<crate::agents::kept::log::Record>> {
    cx.run_until_parked();
    cards::read_log(&root(run), &card_id(run, agent, cx))
}

fn size(card: &cards::Card) -> Option<(u32, u32)> {
    (card.picture.as_ref()).map(|picture| (picture.width, picture.height))
}

fn at_work(run: &Run, at: usize, cx: &mut TestAppContext) -> (String, u64) {
    let agent = run.start(Cli::Claude, cx);
    run.ran(at);
    let tab = last_page(run, &agent, cx);
    (agent, tab)
}

#[gpui::test]
fn a_done_kept_task_keeps_its_line_and_its_last_pages_picture(cx: &mut TestAppContext) {
    let run = Run::new("card", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    pictured(&run, &agent, tab, Some(picture()), cx);
    run.finish(&agent, cx);
    let card = card(&run, &agent, cx);
    assert_eq!(card.line.as_deref(), Some("Two seats at 9:05, car 4."));
    assert_eq!(size(&card), Some((2, 2)));
    let id = card_id(&run, &agent, cx);
    let index = std::fs::read_to_string(run.profile.join(kept::FOLDER).join("index.json")).unwrap();
    assert!(index.contains(id.as_str()));
    for (path, text) in run.files() {
        if !path.starts_with(root(&run)) {
            assert!(!text.contains("car 4"), "{}", path.display());
        }
    }
}

#[gpui::test]
fn a_task_with_no_picture_keeps_its_line_alone(cx: &mut TestAppContext) {
    let run = Run::new("card-line", cx);
    let (agent, _) = at_work(&run, 1, cx);
    run.finish(&agent, cx);
    let card = card(&run, &agent, cx);
    assert_eq!(card.line.as_deref(), Some("Two seats at 9:05, car 4."));
    assert_eq!(card.picture, None);
}

#[gpui::test]
fn a_card_keeps_no_older_picture_nor_another_pages(cx: &mut TestAppContext) {
    let run = Run::new("card-later", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    pictured(&run, &agent, tab, Some(picture()), cx);
    pictured(&run, &agent, tab, None, cx);
    run.finish(&agent, cx);
    assert_eq!(card(&run, &agent, cx).picture, None);

    let (other, tab) = at_work(&run, 2, cx);
    pictured(&run, &other, tab + 1000, Some(picture()), cx);
    run.finish(&other, cx);
    let card = card(&run, &other, cx);
    assert_eq!(card.picture, None);
    assert!(card.line.is_some());
}

#[gpui::test]
fn a_card_goes_with_its_task_and_remove_all_leaves_none(cx: &mut TestAppContext) {
    let run = Run::new("card-out", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let mut made = Vec::new();
    for at in 1..=3 {
        let (agent, tab) = at_work(&run, at, cx);
        pictured(&run, &agent, tab, Some(picture()), cx);
        run.finish(&agent, cx);
        made.push((agent.clone(), card_id(&run, &agent, cx)));
    }
    let elsewhere = (run.agents)
        .update(cx, |agents, cx| {
            let asked = "Find two seats to Porto for Sunday";
            agents.start_task(Cli::Claude, asked, None, 7, Tier::default(), cx)
        })
        .expect("started");
    run.ran(4);
    run.finish(&elsewhere, cx);
    let elsewhere = card_id(&run, &elsewhere, cx);
    cx.run_until_parked();
    let card_folder = |id: &CardId| root(&run).join(id.as_str());
    assert!(
        made.iter()
            .all(|(_, id)| card_folder(id).join("log").exists())
    );
    assert!(card_folder(&elsewhere).exists());

    let index = || std::fs::read_to_string(run.profile.join(kept::FOLDER).join("index.json"));
    let (deleted, removed, left) = (&made[0], &made[1], &made[2]);
    (run.agents).update(cx, |agents, cx| {
        _ = agents.task_action(&deleted.0, TaskAction::Dismiss, cx);
        _ = agents.task_action(&deleted.0, TaskAction::Delete, cx);
    });
    (run.agents).update(cx, |agents, cx| agents.remove_kept_task(&removed.0, cx));
    run.purged(cx);
    assert!(card_folder(&removed.1).symlink_metadata().is_err());
    assert!(!index().unwrap().contains(removed.1.as_str()));

    let both = vec!["Default".to_string(), "Profile 2".to_string()];
    (run.agents).update(cx, |agents, cx| agents.profiles_are(both, cx));
    let one = vec!["Default".to_string()];
    (run.agents).update(cx, |agents, cx| agents.profiles_are(one, cx));
    run.purged(cx);
    assert!(!card_folder(&elsewhere).exists());
    assert!(card_folder(&left.1).exists());

    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    run.purged(cx);
    assert!(!root(&run).exists());
}

#[gpui::test]
fn clearing_a_profiles_threads_removes_their_kept_files(cx: &mut TestAppContext) {
    let run = Run::new("card-clear", cx);
    run.browser.profiles.borrow_mut().push((7, "Profile 2"));
    let mut cleared = Vec::new();
    for at in 1..=2 {
        let (agent, _) = at_work(&run, at, cx);
        run.finish(&agent, cx);
        cleared.push(card_id(&run, &agent, cx));
    }
    let elsewhere = (run.agents)
        .update(cx, |agents, cx| {
            let asked = "Find two seats to Porto for Sunday";
            agents.start_task(Cli::Claude, asked, None, 7, Tier::default(), cx)
        })
        .expect("started");
    run.ran(3);
    run.finish(&elsewhere, cx);
    let elsewhere = card_id(&run, &elsewhere, cx);
    let (working, _) = at_work(&run, 4, cx);
    cx.run_until_parked();
    let card_folder = |id: &CardId| root(&run).join(id.as_str());
    assert!(
        cleared
            .iter()
            .all(|id| card_folder(id).join("log").exists())
    );

    (run.agents).update(cx, |agents, cx| {
        agents.remove_kept_threads_of("Default", cx)
    });
    run.purged(cx);
    let index = std::fs::read_to_string(run.profile.join(kept::FOLDER).join("index.json"));
    let index = index.unwrap();
    for id in &cleared {
        assert!(
            card_folder(id).symlink_metadata().is_err(),
            "its card stayed"
        );
        assert!(
            !index.contains(id.as_str()),
            "the file of ids still names it"
        );
    }
    assert!(
        card_folder(&elsewhere).exists(),
        "another profile's card went"
    );
    assert!(index.contains(elsewhere.as_str()));
    let held = (run.agents).read_with(cx, |agents, _| agents.tasks.kept.of(&working).is_some());
    assert!(held, "a thread at work lost its conversation");
}

#[gpui::test]
fn a_page_held_since_its_picture_keeps_none_at_the_done(cx: &mut TestAppContext) {
    let run = Run::new("card-held", cx);
    let hold = |agent: &str, tab: u64, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| {
            agents.session_ended(agent, tab, "passkey", cx)
        });
        (run.agents).update(cx, |agents, cx| {
            agents.let_go(tab, held::Event::HandBack, cx)
        });
    };
    let (agent, tab) = at_work(&run, 1, cx);
    pictured(&run, &agent, tab, Some(picture()), cx);
    hold(&agent, tab, cx);
    run.finish(&agent, cx);
    let held = card(&run, &agent, cx);
    assert!(held.line.is_some());
    assert_eq!(held.picture, None);

    let run = Run::new("card-held-again", cx);
    let (other, tab) = at_work(&run, 1, cx);
    pictured(&run, &other, tab, Some(picture()), cx);
    run.finish(&other, cx);
    assert_eq!(size(&card(&run, &other, cx)), Some((2, 2)));
    (run.agents).update(cx, |agents, cx| agents.reply(&other, "And for Sunday?", cx));
    assert_eq!(run.state(&other, cx), State::Working);
    (run.agents).update(cx, |agents, cx| {
        agents.session_ended(&other, tab, "passkey", cx)
    });
    (run.agents).update(cx, |agents, cx| {
        agents.let_go(tab, held::Event::HandBack, cx)
    });
    run.finish(&other, cx);
    let after = card(&run, &other, cx);
    assert!(after.line.is_some());
    assert_eq!(after.picture, None);
}

#[gpui::test]
fn a_deleted_threads_card_goes_when_the_thread_goes_for_good(cx: &mut TestAppContext) {
    let run = Run::new("card-deleted", cx);
    let mut made = Vec::new();
    for at in 1..=2 {
        let (agent, tab) = at_work(&run, at, cx);
        pictured(&run, &agent, tab, Some(picture()), cx);
        run.finish(&agent, cx);
        let id = card_id(&run, &agent, cx);
        cx.run_until_parked();
        cards::write(
            &root(&run),
            &id,
            Some("As it was."),
            &cards::Picture::Leave,
            None,
        );
        (run.agents).update(cx, |agents, cx| {
            _ = agents.task_action(&agent, TaskAction::Dismiss, cx);
            _ = agents.task_action(&agent, TaskAction::Delete, cx);
        });
        let card = cards::read(&root(&run), &id);
        cx.run_until_parked();
        assert_eq!(card.line.as_deref(), Some("As it was."));
        assert_eq!(size(&card), Some((2, 2)));
        made.push((agent, id));
    }
    let (dropped, quit) = (&made[0], &made[1]);
    (run.agents).update(cx, |agents, cx| agents.drop_task(&dropped.0, cx));
    run.purged(cx);
    assert!(!root(&run).join(dropped.1.as_str()).exists());
    assert!(root(&run).join(quit.1.as_str()).exists());

    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
    let next = Run::again(run.profile.clone(), run.program.clone(), cx);
    next.purged(cx);
    assert!(!root(&next).join(quit.1.as_str()).exists());
}

#[gpui::test]
fn the_launch_takes_a_card_no_kept_task_holds(cx: &mut TestAppContext) {
    let run = Run::new("card-sweep", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    pictured(&run, &agent, tab, Some(picture()), cx);
    run.finish(&agent, cx);
    let kept = card_id(&run, &agent, cx);
    let stray = CardId::new();
    cx.run_until_parked();
    cards::write(
        &root(&run),
        &stray,
        Some("Left behind."),
        &cards::Picture::Remove,
        None,
    );
    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));

    let next = Run::again(run.profile.clone(), run.program.clone(), cx);
    cx.run_until_parked();
    assert!(!root(&next).join(stray.as_str()).exists());
    assert!(root(&next).join(kept.as_str()).exists());

    std::fs::remove_file(next.profile.join(kept::FOLDER).join("index.json")).unwrap();
    let last = Run::again(next.profile.clone(), next.program.clone(), cx);
    cx.run_until_parked();
    assert!(!root(&last).exists());
}

#[gpui::test]
fn a_picture_is_kept_only_while_an_agent_could_have_had_it(cx: &mut TestAppContext) {
    let run = Run::new("card-rules", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    let keeps = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| agents.keeps_picture(tab, cx))
    };
    let state = |url: &str, loading: bool, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| {
            agents.tab_state(tab, url, loading, true, cx)
        })
    };
    let new_document = |url: &str, cx: &mut TestAppContext| {
        state(url, true, cx);
        (run.agents).update(cx, |agents, cx| agents.tab_loaded(tab, url, cx));
        state(url, false, cx);
    };
    state("https://www.example.com/timetable", false, cx);
    assert!(keeps(cx));

    (run.agents).update(cx, |agents, cx| {
        agents.session_ended(&agent, tab, "passkey", cx)
    });
    assert!(!keeps(cx));
    (run.agents).update(cx, |agents, cx| {
        agents.let_go(tab, held::Event::HandBack, cx)
    });
    assert!(!keeps(cx), "letting go is no new document");
    state("https://www.example.com/timetable#seats", false, cx);
    assert!(!keeps(cx), "a same-document navigation");
    new_document("https://www.example.com/seats", cx);
    assert!(keeps(cx));

    let answered = |cx: &mut TestAppContext| {
        let tree = json!({ "nodes": [
            { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Seats" },
              "childIds": ["2", "3"] },
            { "nodeId": "2", "role": { "value": "textbox" }, "name": { "value": "Coach" },
              "backendDOMNodeId": 31, "secret": false, "autofilled": false },
            { "nodeId": "3", "role": { "value": "textbox" }, "name": { "value": "Passcode" },
              "backendDOMNodeId": 41, "secret": false, "autofilled": false },
        ]});
        let request = run.browser.pages.borrow().last().unwrap().1;
        (run.agents).update(cx, |agents, cx| {
            agents.page_done(request, tree.to_string(), None, cx)
        });
        cx.run_until_parked();
    };
    let act = |tool: &str, arguments: Value, cx: &mut TestAppContext| {
        _ = call(&run.agents, &agent, tool, arguments, cx);
        cx.run_until_parked();
        answered(cx);
    };
    answered(cx);
    act("snapshot", json!({ "tab": tab }), cx);
    act("type", json!({ "tab": tab, "ref": "e1", "text": "4" }), cx);
    act(
        "select",
        json!({ "tab": tab, "ref": "e1", "option": "4" }),
        cx,
    );
    act("press_key", json!({ "tab": tab, "key": "Tab" }), cx);
    assert!(keeps(cx), "what may be shown, a choice and a key keep it");
    act(
        "type",
        json!({ "tab": tab, "ref": "e2", "text": "4242" }),
        cx,
    );
    assert!(!keeps(cx));
    new_document("https://www.example.com/paid", cx);
    assert!(keeps(cx));
    act("snapshot", json!({ "tab": tab }), cx);
    let typed = json!({ "action": "type", "ref": "e2", "text": "4242" });
    act("run_steps", json!({ "tab": tab, "steps": [typed] }), cx);
    assert!(!keeps(cx));
    new_document("https://www.example.com/thanks", cx);
    assert!(keeps(cx));

    (run.agents).update(cx, |agents, cx| {
        _ = agents.fence("Default", "example.com", cx)
    });
    assert!(!keeps(cx));
}

#[gpui::test]
fn a_done_kept_task_keeps_its_log_and_remove_all_takes_it(cx: &mut TestAppContext) {
    use crate::agents::kept::log::Record;
    let run = Run::new("card-log", cx);
    let (agent, _) = at_work(&run, 1, cx);
    let result = json!({ "result": "Two seats at 9:05, car 4." });
    _ = call(&run.agents, &agent, "finish", result, cx);
    cx.run_until_parked();
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx).expect("a log");
    assert!(matches!(log.first(), Some(Record::You(_))), "{log:?}");
    assert!(
        log.iter()
            .any(|record| matches!(record, Record::Fold { .. })),
        "{log:?}"
    );
    assert!(
        log.iter().any(|record| matches!(record, Record::Page(_))),
        "{log:?}"
    );
    let answer = log.iter().find_map(|record| match record {
        Record::Answer { text, at } => Some((text.clone(), at.clone())),
        _ => None,
    });
    let (text, at) = answer.expect("the answer");
    assert!(text.contains("car 4") && !at.is_empty(), "{text} at {at}");
    for (path, text) in run.files() {
        if !path.starts_with(root(&run)) {
            assert!(!text.contains("car 4"), "{}", path.display());
        }
    }
    let file = root(&run)
        .join(card_id(&run, &agent, cx).as_str())
        .join("log");
    assert!(file.exists());
    (run.agents).update(cx, |agents, cx| agents.remove_kept_tasks(cx));
    run.purged(cx);
    assert!(!file.exists());
}

#[gpui::test]
fn a_kept_log_keeps_each_page_by_the_title_its_steps_saw(cx: &mut TestAppContext) {
    use crate::agents::kept::log::Record;
    let run = Run::new("card-log-titles", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    let goes = |title: &'static str, url: &'static str| {
        for each in (run.browser.tabs.borrow_mut().iter_mut()).filter(|each| each.0 == tab) {
            (each.2, each.3) = (title, url);
        }
    };
    let step = |tool: &str, arguments: Value, cx: &mut TestAppContext| {
        _ = call(&run.agents, &agent, tool, arguments, cx);
        cx.run_until_parked();
    };
    goes("Shop", "https://www.example.com/shop");
    step("snapshot", json!({ "tab": tab }), cx);
    step(
        "navigate",
        json!({ "tab": tab, "url": "https://slow.example/" }),
        cx,
    );
    goes("Slow page", "https://slow.example/");
    step("snapshot", json!({ "tab": tab }), cx);
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx).expect("a log");
    let pages: Vec<&str> = (log.iter())
        .filter_map(|record| match record {
            Record::Page(page) => Some(page.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(pages, ["Shop", "Slow page"], "{log:?}");
}

#[gpui::test]
fn a_page_off_limits_keeps_its_site_alone_in_the_log(cx: &mut TestAppContext) {
    use crate::agents::kept::log::Record;
    let run = Run::new("card-log-fenced", cx);
    let (agent, tab) = at_work(&run, 1, cx);
    let title = (run.agents).read_with(cx, |agents, cx| agents.browser.tab(tab, cx).title);
    (run.agents).update(cx, |agents, cx| {
        agents.fence("Default", "www.example.com", cx)
    });
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx).expect("a log");
    let pages: Vec<&String> = (log.iter())
        .filter_map(|record| match record {
            Record::Page(page) => Some(page),
            _ => None,
        })
        .collect();
    assert!(!pages.is_empty(), "{log:?}");
    for page in pages {
        assert!(
            page.ends_with("example.com") && !page.contains(' '),
            "{page}"
        );
        assert!(title.is_empty() || **page != *title, "{page}");
    }
    for record in &log {
        if let Record::Step { words, came, .. } = record {
            assert!(!words.contains("example"), "{words}");
            assert!(came.is_empty(), "{came}");
        }
    }
}

mod typed;

#[gpui::test]
fn an_archived_working_thread_comes_back_stopped_in_its_place(cx: &mut TestAppContext) {
    let run = Run::new("card-archived-working", cx);
    let (_, _) = at_work(&run, 1, cx);
    let (agent, _) = at_work(&run, 2, cx);
    let (_, _) = at_work(&run, 3, cx);
    let order = |cx: &mut TestAppContext| -> Vec<String> {
        (run.agents).read_with(cx, |agents, cx| {
            (agents.shown_cards(cx).into_iter())
                .map(|card| card.agent.to_string())
                .collect()
        })
    };
    let before = order(cx);
    assert_eq!(run.state(&agent, cx), State::Working);
    (run.agents).update(cx, |agents, cx| {
        _ = agents.task_action(&agent, TaskAction::Dismiss, cx)
    });
    assert_eq!(run.state(&agent, cx), State::Stopped);
    assert!(!order(cx).contains(&agent));
    (run.agents).update(cx, |agents, cx| {
        _ = agents.task_action(&agent, TaskAction::Restore, cx)
    });
    assert_eq!(run.state(&agent, cx), State::Stopped);
    assert_eq!(order(cx), before, "not back in its place");
}
