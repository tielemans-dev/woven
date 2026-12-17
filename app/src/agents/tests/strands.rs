use super::kept::{Run, after};
use super::*;
use crate::agents::runner::{Cli, Failure, Out};
use crate::agents::task::ilo::{HelpersLimit, IloKind};
use crate::agents::task::{Line, State, TraceItem};
use crate::agents::tier::Tier;
use crate::agents::wall::{Wall, WallFor};
use crate::tokens::agents::helpers::MOST;

fn strand(
    run: &Run,
    thread: &str,
    goal: &str,
    cx: &mut TestAppContext,
) -> mpsc::Receiver<ToolResult> {
    call(
        &run.agents,
        thread,
        tools::STRAND,
        json!({ "goal": goal }),
        cx,
    )
}

fn ended(reason: &str) -> String {
    format!("The helper ended: {reason} Check what's already done and finish its part yourself.")
}

fn name_of(run: &Run, thread: &str, cx: &mut TestAppContext) -> String {
    (run.agents).read_with(cx, |agents, _| {
        agents.task(thread).unwrap().name.to_string()
    })
}

fn said(run: &Run, strand: &str, out: Out, cx: &mut TestAppContext) {
    let event = runner::Event {
        agent: strand.into(),
        run: (run.agents).read_with(cx, |agents, _| agents.strand_run(strand)),
        out,
    };
    (run.agents).update(cx, |agents, cx| agents.task_said(event, cx));
}

fn strands(run: &Run, thread: &str, cx: &mut TestAppContext) -> Vec<String> {
    (run.agents).read_with(cx, |agents, _| agents.strands_of(thread))
}

fn stops(run: &Run, thread: &str, cx: &mut TestAppContext) -> Vec<HelpersLimit> {
    (run.ilo_lines(thread, cx).into_iter())
        .filter_map(|kind| match kind {
            IloKind::Helpers { limit, .. } => Some(limit),
            _ => None,
        })
        .collect()
}

#[test]
fn a_strands_id_is_its_threads_with_a_number() {
    assert_eq!(strand_parent("task-3-1"), Some("task-3"));
    assert_eq!(strand_parent("task-12-40"), Some("task-12"));
    for not in [
        "task-3",
        "task-3-",
        "task--1",
        "task-x-1",
        "task-3-1-2",
        "claude-code-1-1",
    ] {
        assert_eq!(strand_parent(not), None, "{not}");
    }
    assert_eq!(server::side("task-3-1"), Some(server::Side::Inside));
    assert!(is_task("task-3-1"));
}

#[test]
fn a_strands_tools_leave_out_the_threads_own() {
    let (thread, strand) = (tools::names("task-3"), tools::names("task-3-1"));
    for own in tools::THE_THREADS_OWN {
        assert!(thread.contains(&own.to_string()), "{own}");
        assert!(!strand.contains(&own.to_string()), "{own}");
        assert!(!tools::has("task-3-1", own, Default::default()), "{own}");
    }
    let shared: Vec<&String> = (thread.iter())
        .filter(|tool| !tools::THE_THREADS_OWN.contains(&tool.as_str()))
        .collect();
    assert_eq!(strand.iter().collect::<Vec<_>>(), shared);
    assert!(strand.contains(&tools::SEARCHED.to_string()));
}

#[gpui::test]
fn a_strand_starts_as_its_threads_assistant_with_its_tools_alone(cx: &mut TestAppContext) {
    let run = Run::new("strand-starts", cx);
    let thread = run.start(Cli::Claude, cx);
    let answer = strand(&run, &thread, "Find the fare on the first result", cx);
    let id = format!("{thread}-1");
    assert_eq!(strands(&run, &thread, cx), [id.clone()]);
    let goal = "Find the fare on the first result";
    let (args, first) = [run.ran(1), run.ran(2)]
        .into_iter()
        .find(|(_, first)| first == goal)
        .expect("the strand's run");
    assert_eq!(after(&args, "--tools"), Some(""));
    let allowed = after(&args, "--allowedTools").expect("its tools");
    assert!(allowed.contains("__open_tab"), "{allowed}");
    for own in tools::THE_THREADS_OWN {
        assert!(!allowed.contains(&format!("__{own}")), "{allowed}");
    }
    assert_eq!(first, goal);
    assert!(answer.try_recv().is_err());
    let none = call(
        &run.agents,
        &format!("{thread}-9"),
        "list_tabs",
        json!({}),
        cx,
    );
    assert_eq!(none.recv().unwrap().text, "This agent isn't connected.");
}

#[gpui::test]
fn a_strands_last_message_answers_its_call(cx: &mut TestAppContext) {
    let run = Run::new("strand-answers", cx);
    let thread = run.start(Cli::Claude, cx);
    let answer = strand(&run, &thread, "Find the fare on the first result", cx);
    let id = format!("{thread}-1");
    said(&run, &id, Out::Said("Looking at the page.".into()), cx);
    said(&run, &id, Out::Said("The fare is 42 euros.".into()), cx);
    assert!(answer.try_recv().is_err());
    said(&run, &id, Out::Ended(None), cx);
    let answered = answer.try_recv().expect("answered");
    assert_eq!(
        (answered.text.as_str(), answered.error),
        ("The fare is 42 euros.", false)
    );
    assert!(strands(&run, &thread, cx).is_empty());
    let gone = call(&run.agents, &id, "list_tabs", json!({}), cx);
    assert_eq!(gone.recv().unwrap().text, "This agent isn't connected.");
    assert_eq!(run.state(&thread, cx), State::Working);
}

#[gpui::test]
fn a_strand_that_fails_answers_with_what_went_wrong(cx: &mut TestAppContext) {
    let run = Run::new("strand-fails", cx);
    let thread = run.start(Cli::Claude, cx);
    let answer = strand(&run, &thread, "Find the fare", cx);
    said(
        &run,
        &format!("{thread}-1"),
        Out::Ended(Some(Failure::SignedOut)),
        cx,
    );
    let answered = answer.try_recv().expect("answered");
    assert!(answered.error);
    assert_eq!(
        answered.text,
        ended(&format!("{} isn't signed in.", Cli::Claude.name()))
    );
    assert_eq!(run.state(&thread, cx), State::Working);
}

#[gpui::test]
fn a_strand_with_tools_of_its_own_ends_and_its_thread_is_told(cx: &mut TestAppContext) {
    let run = Run::new("strand-not-our-tools", cx);
    let thread = run.start(Cli::Claude, cx);
    let answer = strand(&run, &thread, "Find the fare", cx);
    said(
        &run,
        &format!("{thread}-1"),
        Out::Refused("WebSearch".into()),
        cx,
    );
    let answered = answer.try_recv().expect("answered");
    let name = name_of(&run, &thread, cx);
    let ap17 = format!("{PRODUCT} stopped {name}: it started with tools {PRODUCT} doesn't allow.");
    assert_eq!((answered.text, answered.error), (ended(&ap17), true));
    assert!(strands(&run, &thread, cx).is_empty());
    assert_eq!(run.state(&thread, cx), State::Working);
}

#[gpui::test]
fn the_strand_past_most_is_refused_and_starts_nothing(cx: &mut TestAppContext) {
    let run = Run::new("strand-most", cx);
    let thread = run.start(Cli::Claude, cx);
    let started: Vec<_> = (0..MOST)
        .map(|_| strand(&run, &thread, "Find the fare", cx))
        .collect();
    assert_eq!(strands(&run, &thread, cx).len(), MOST as usize);
    let past = strand(&run, &thread, "Find the fare", cx);
    let refused = past.try_recv().expect("refused at once");
    assert!(refused.error);
    assert!(
        refused
            .text
            .starts_with(&format!("{PRODUCT} stopped that turn.")),
        "{}",
        refused.text
    );
    assert_eq!(strands(&run, &thread, cx).len(), MOST as usize);
    assert_eq!(stops(&run, &thread, cx), [HelpersLimit::Count]);
    assert!(started.iter().all(|answer| answer.try_recv().is_err()));
}

#[gpui::test]
fn a_strand_ends_with_its_thread(cx: &mut TestAppContext) {
    let run = Run::new("strand-ends", cx);
    let thread = run.start(Cli::Claude, cx);
    let answer = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    (run.agents).update(cx, |agents, cx| agents.stop_task(&thread, cx));
    assert_eq!(run.state(&thread, cx), State::Stopped);
    let answered = answer.try_recv().expect("answered");
    assert_eq!(
        (answered.kind, answered.text.as_str()),
        (Some(tools::Kind::Stopped), STOPPED)
    );
    assert!(strands(&run, &thread, cx).is_empty());
    said(&run, &id, Out::Said("The fare is 42 euros.".into()), cx);
    assert_eq!(run.state(&thread, cx), State::Stopped);
}

#[gpui::test]
fn a_strand_calling_what_it_hasnt_stops_its_thread(cx: &mut TestAppContext) {
    for (tool, limit) in [
        (tools::STRAND, HelpersLimit::Depth),
        ("finish", HelpersLimit::Kind),
    ] {
        let run = Run::new("strand-not-allowed", cx);
        let thread = run.start(Cli::Claude, cx);
        let answer = strand(&run, &thread, "Find the fare", cx);
        let id = format!("{thread}-1");
        let refused = call(&run.agents, &id, tool, json!({ "goal": "Find more" }), cx);
        assert_eq!(
            refused.recv().unwrap().text,
            format!("There's no tool {tool}.")
        );
        assert_eq!(run.state(&thread, cx), State::Stopped, "{tool}");
        assert_eq!(stops(&run, &thread, cx), [limit], "{tool}");
        assert_eq!(
            answer.try_recv().expect("answered").kind,
            Some(tools::Kind::Stopped)
        );
        assert!(strands(&run, &thread, cx).is_empty());
    }
}

#[gpui::test]
fn a_strands_search_opens_a_page_of_its_own(cx: &mut TestAppContext) {
    let run = Run::new("strand-searches", cx);
    let thread = run.start(Cli::Claude, cx);
    let _waits = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    let searched = call(
        &run.agents,
        &id,
        tools::SEARCHED,
        json!({ "words": "fares" }),
        cx,
    );
    let answer = page_done(&run.agents, &run.browser, searched, shop_tree(), cx);
    assert!(answer.text.starts_with("Opened tab 30."), "{}", answer.text);
    let space = run.browser.agent_space(&thread);
    assert!(
        run.browser
            .tabs
            .borrow()
            .iter()
            .any(|tab| (tab.0, tab.1) == (30, space))
    );
    let strands: Vec<_> = (run.talk(&thread, cx).lines.into_iter())
        .filter_map(|line| match line {
            Line::Trace(trace) => Some(trace.items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            TraceItem::Helper { name, tab, .. } => Some((name.to_string(), tab)),
            _ => None,
        })
        .collect();
    assert_eq!(strands, [("Find the fare".to_string(), Some(30))]);
}

#[gpui::test]
fn a_strands_start_is_its_threads_entry(cx: &mut TestAppContext) {
    let run = Run::new("strand-start-entry", cx);
    let thread = run.start(Cli::Claude, cx);
    let long = "Find the cheapest fare for two adults on the night train to Madrid";
    let _first = strand(&run, &thread, "Find the fare", cx);
    let _second = strand(&run, &thread, &format!("{long}\nThen note the seats."), cx);
    let started: Vec<(String, String, String)> = (run.agents).read_with(cx, |agents, _| {
        (agents.log.iter())
            .filter(|entry| entry.action == tools::STRAND)
            .map(|entry| {
                let did = tools::Did {
                    tool: entry.action.to_string(),
                    target: entry.target.to_string(),
                    ..Default::default()
                };
                let row = tools::step_title(&did, tools::Tense::Done);
                (entry.agent.to_string(), row, entry.strand.to_string())
            })
            .collect()
    });
    let row = |strand: u32| {
        let strand = format!("{thread}-{strand}");
        (thread.clone(), "Started a strand".to_string(), strand)
    };
    assert_eq!(started, [row(1), row(2)]);
    let kept = (run.agents).read_with(cx, |agents, _| {
        (agents.log.iter()).any(|entry| entry.target.contains("fare"))
    });
    assert!(!kept, "an entry kept a strand's goal");
}

#[gpui::test]
fn a_strands_entries_name_it_beside_its_thread(cx: &mut TestAppContext) {
    let run = Run::new("strand-entries", cx);
    let thread = run.start(Cli::Claude, cx);
    let _waits = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    let by_strand = call(
        &run.agents,
        &id,
        tools::SEARCHED,
        json!({ "words": "fares" }),
        cx,
    );
    page_done(&run.agents, &run.browser, by_strand, shop_tree(), cx);
    let by_thread = call(
        &run.agents,
        &thread,
        tools::SEARCHED,
        json!({ "words": "trains" }),
        cx,
    );
    page_done(&run.agents, &run.browser, by_thread, shop_tree(), cx);
    let searches: Vec<(String, String, String)> = (run.agents).read_with(cx, |agents, _| {
        (agents.log.iter())
            .filter(|entry| entry.action == tools::SEARCHED)
            .map(|entry| {
                let (agent, target) = (entry.agent.to_string(), entry.target.to_string());
                (agent, target, entry.strand.to_string())
            })
            .collect()
    });
    assert_eq!(
        searches,
        [
            (thread.clone(), "1".to_string(), id),
            (thread.clone(), "1".to_string(), String::new()),
        ]
    );
}

#[gpui::test]
fn a_strand_that_never_answers_ends_as_its_thread_would(cx: &mut TestAppContext) {
    use crate::agents::task::NO_ANSWER;
    use std::time::Duration;
    let run = Run::new("strand-no-answer", cx);
    let thread = run.start(Cli::Claude, cx);
    let silent = strand(&run, &thread, "Find the fare", cx);
    let heard = strand(&run, &thread, "Find the seats", cx);
    let second = format!("{thread}-2");
    said(&run, &second, Out::Said("Looking at the page.".into()), cx);
    cx.executor()
        .advance_clock(NO_ANSWER - Duration::from_secs(1));
    cx.run_until_parked();
    assert!(silent.try_recv().is_err());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let answered = silent.try_recv().expect("answered");
    let name = name_of(&run, &thread, cx);
    assert_eq!(
        (answered.text, answered.error),
        (ended(&format!("{name} didn't answer.")), true)
    );
    assert_eq!(strands(&run, &thread, cx), [second]);
    assert!(heard.try_recv().is_err());
    assert_eq!(run.state(&thread, cx), State::Working);
}

type Boxes = std::rc::Rc<std::cell::RefCell<Vec<(String, String, bool)>>>;

fn boxed(name: &str, cx: &mut TestAppContext) -> (Run, Boxes, String) {
    let run = Run::new(name, cx);
    let boxes = Boxes::default();
    let asked = boxes.clone();
    (run.agents).update(cx, |agents, _| {
        agents.tasks.box_available = Some(Ok(()));
        agents.tasks.wall = Some(std::rc::Rc::new(move |wall: &WallFor| {
            assert!(
                wall.task_dir.is_dir(),
                "the strand's folder is made before its box"
            );
            let name = |path: &std::path::Path| path.file_name().unwrap().to_string_lossy().into();
            (asked.borrow_mut()).push((name(wall.task_dir), name(wall.config), wall.keeps));
            Ok(Wall::for_test(None))
        }));
    });
    let thread = run.start(Cli::Claude, cx);
    (run, boxes, thread)
}

#[gpui::test]
fn a_strands_box_is_its_own(cx: &mut TestAppContext) {
    let (run, boxes, thread) = boxed("strand-boxed", cx);
    let _answer = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    let asked = boxes.borrow().clone();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!((&asked[0].1, asked[0].2), (&format!("{thread}.json"), true));
    assert_eq!(asked[1], (id.clone(), format!("{id}.json"), false));
    assert_eq!(strands(&run, &thread, cx), [id]);
}

#[gpui::test]
fn a_change_of_level_ends_no_strand(cx: &mut TestAppContext) {
    let (run, boxes, thread) = boxed("strand-level", cx);
    let set = |tier, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| agents.set_tier(&thread, tier, cx))
    };
    set(Tier::Full, cx);
    let answer = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    set(Tier::Work, cx);
    assert!(answer.try_recv().is_err(), "the strand's call was answered");
    assert_eq!(boxes.borrow().len(), 2);
    assert_eq!(strands(&run, &thread, cx), [id]);
    assert_eq!(run.state(&thread, cx), State::Working);
}

#[gpui::test]
fn a_strands_time_runs_from_its_start_and_stops_as_it_ends(cx: &mut TestAppContext) {
    let run = Run::new("strand-times", cx);
    let thread = run.start(Cli::Claude, cx);
    let _first = strand(&run, &thread, "Find the fare", cx);
    let _second = strand(&run, &thread, "Find the seats", cx);
    let times = |cx: &mut TestAppContext| -> Vec<(bool, bool)> {
        (run.talk(&thread, cx).lines.into_iter())
            .filter_map(|line| match line {
                Line::Trace(trace) => Some(trace.items),
                _ => None,
            })
            .flatten()
            .filter_map(|item| match item {
                TraceItem::Helper { began, ended, .. } => Some((began.is_some(), ended.is_some())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(times(cx), [(true, false), (true, false)]);
    said(&run, &format!("{thread}-1"), Out::Ended(None), cx);
    assert_eq!(times(cx), [(true, true), (true, false)]);
}

#[gpui::test]
fn a_strands_answer_ends_its_step_on_its_threads_trace(cx: &mut TestAppContext) {
    let run = Run::new("strand-answered", cx);
    let thread = run.start(Cli::Claude, cx);
    let _waits = strand(&run, &thread, "Find the fare", cx);
    let id = format!("{thread}-1");
    let _listed = call(&run.agents, &id, "list_tabs", json!({}), cx);
    let step = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, _| {
            let task = agents.task(&thread).unwrap();
            (task.trace.iter().rev())
                .find(|step| step.did.tool == "list_tabs")
                .map(|step| (step.ended.is_some(), step.error.clone()))
        })
    };
    assert_eq!(step(cx), Some((false, None)), "its step, under way");
    let answered = Event::Answered {
        agent: id.clone(),
        id: 0,
        at: std::time::Instant::now(),
        error: Some("The page went away.".into()),
        kind: None,
        image: None,
        notes: None,
    };
    (run.agents).update(cx, |agents, cx| agents.handle(answered, cx));
    assert_eq!(step(cx), Some((true, Some("The page went away.".into()))));
}

#[gpui::test]
fn parallel_steps_without_a_tab_belong_to_the_calling_strand(cx: &mut TestAppContext) {
    use crate::agents::task::HelperStatus;
    let run = Run::new("strand-no-tab", cx);
    let thread = run.start(Cli::Claude, cx);
    let _a = strand(&run, &thread, "First timetable", cx);
    let _b = strand(&run, &thread, "Second timetable", cx);
    let second = format!("{thread}-2");
    let _step = call(&run.agents, &second, "list_tabs", json!({}), cx);
    said(&run, &second, Out::Ended(None), cx);
    let helpers: Vec<_> = run
        .talk(&thread, cx)
        .lines
        .into_iter()
        .filter_map(|line| match line {
            Line::Trace(trace) => Some(trace.items),
            _ => None,
        })
        .flatten()
        .filter_map(|item| match item {
            TraceItem::Helper {
                number,
                status,
                name,
                steps,
                ..
            } => Some((number, status, name.to_string(), steps.len())),
            TraceItem::Step(_) => panic!("a child step appeared under its parent"),
            _ => None,
        })
        .collect();
    assert_eq!(
        helpers,
        [
            (1, HelperStatus::Working, "First timetable".into(), 0),
            (2, HelperStatus::Done, "Second timetable".into(), 1),
        ]
    );
}

#[gpui::test]
fn quitting_keeps_the_stopped_threads_log_without_its_strands_goals(cx: &mut TestAppContext) {
    use crate::agents::kept::{cards, log};
    let run = Run::new("strand-quit", cx);
    let thread = run.start(Cli::Claude, cx);
    let first = strand(&run, &thread, "Personal account numbers", cx);
    let second = strand(&run, &thread, "Confidential timetable", cx);
    let _step = call(
        &run.agents,
        &format!("{thread}-2"),
        "list_tabs",
        json!({}),
        cx,
    );
    let id = run
        .agents
        .read_with(cx, |a, _| a.tasks.kept.of(&thread).unwrap().card.clone());
    run.agents.update(cx, |a, cx| a.end_tasks(true, cx));
    for answer in [first, second] {
        assert_eq!(answer.try_recv().unwrap().kind, Some(tools::Kind::Stopped));
    }
    let log =
        cards::read_log(&run.profile.join(cards::FOLDER), &id).expect("a stopped conversation");
    let text = log::write(&log).unwrap();
    assert!(
        text.contains("two seats to Lisbon")
            && text.contains("Strand 1")
            && text.contains("Strand 2"),
        "{text}"
    );
    assert!(!text.contains("Confidential") && !text.contains("Personal account"));
}

#[gpui::test]
fn a_finished_strand_cannot_leave_its_review_behind(cx: &mut TestAppContext) {
    use crate::agents::tool_policy::{Decision, Rule};
    let run = Run::new("strand-review", cx);
    run.agents
        .update(cx, |a, cx| {
            a.save_rule(Rule::new("list_tabs", Decision::Ask).unwrap(), false, cx)
        })
        .unwrap();
    let thread = run.start(Cli::Claude, cx);
    let _a = strand(&run, &thread, "Only this once", cx);
    let strand = format!("{thread}-1");
    let parent = call(&run.agents, &thread, "list_tabs", json!({}), cx);
    let child = call(&run.agents, &strand, "list_tabs", json!({}), cx);
    let reviews = |cx: &mut TestAppContext| {
        run.agents
            .read_with(cx, |a, _| a.tool_reviews(Some(&thread)))
    };
    let both = reviews(cx);
    assert_eq!(both.len(), 2);
    said(&run, &strand, Out::Ended(None), cx);
    let left = reviews(cx);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, both[0].id);
    assert!(child.try_recv().expect("refused").error);
    assert!(parent.try_recv().is_err());
    run.agents
        .update(cx, |a, cx| a.answer_tool(left[0].id, true, cx));
    assert!(!parent.try_recv().expect("the parent still runs").error);
}
