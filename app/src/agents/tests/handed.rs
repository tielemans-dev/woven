use super::kept::Run;
use super::lines::returned_at_once;
use super::*;
use crate::agents::kept::cards;
use crate::agents::kept::log::Record;
use crate::agents::runner::{Cli, Out};
use crate::agents::task::handed::{self, Picked, Waiting};
use crate::agents::task::ilo::IloKind;
use crate::agents::task::{AskedOn, Line, Start, State, TaskAction};
use crate::agents::tier::{self, Tier, Why};

const USERS: u64 = 1;
const THREADS: u64 = 100;
const TRAINS: (u64, &str, &str) = (11, "Trains to Lisbon", "https://www.example.com/trains");
const SEATS: (u64, &str, &str) = (12, "Seats", "https://tickets.example/seats");
const ASKED: &str = "Book the 9:05";

fn run(name: &str, cx: &mut TestAppContext) -> Run {
    let run = Run::new(name, cx);
    for (tab, title, url) in [TRAINS, SEATS] {
        run.browser.tabs.borrow_mut().push((tab, USERS, title, url));
    }
    run
}

fn send(
    run: &Run,
    asked: &str,
    space: u64,
    tabs: &[u64],
    cx: &mut TestAppContext,
) -> Option<String> {
    let start = Start {
        tabs: Picked::of_chips(space, tabs.to_vec()),
        ..Start::default()
    };
    send_with(run, asked, start, cx)
}

fn send_at(run: &Run, tier: Tier, tabs: &[u64], cx: &mut TestAppContext) -> String {
    let start = Start {
        tier,
        tabs: Picked::of_chips(USERS, tabs.to_vec()),
        ..Start::default()
    };
    send_with(run, ASKED, start, cx).expect("started")
}

fn send_with(run: &Run, asked: &str, start: Start, cx: &mut TestAppContext) -> Option<String> {
    let started = (run.agents).update(cx, |agents, cx| {
        agents.start_task(Cli::Claude, asked, None, USERS, start, cx)
    });
    cx.run_until_parked();
    started
}

fn space_of(run: &Run, tab: u64) -> u64 {
    let tabs = run.browser.tabs.borrow();
    tabs.iter()
        .find(|each| each.0 == tab)
        .map_or(0, |each| each.1)
}

fn given(run: &Run) -> Vec<u64> {
    let given = run.browser.given.borrow();
    given.iter().map(|each| each.0).collect()
}

fn entries(run: &Run, agent: &str, action: &str, cx: &mut TestAppContext) -> Vec<String> {
    let mut sites: Vec<String> = run.agents.read_with(cx, |agents, _| {
        (agents.activity(agent))
            .filter(|entry| entry.action.as_ref() == action)
            .map(|entry| entry.site.to_string())
            .collect()
    });
    sites.reverse();
    sites
}

fn listed(run: &Run, agent: &str, cx: &mut TestAppContext) -> String {
    let answer = call(&run.agents, agent, "list_tabs", json!({}), cx);
    answer.try_recv().expect("list_tabs answers at once").text
}

fn tabs_of(run: &Run, space: u64) -> Vec<u64> {
    let tabs = run.browser.tabs.borrow();
    (tabs.iter().filter(|each| each.1 == space))
        .map(|each| each.0)
        .collect()
}

fn is_handed(run: &Run, agent: &str, tab: u64, cx: &mut TestAppContext) -> bool {
    run.agents
        .read_with(cx, |agents, _| agents.is_handed(agent, tab))
}

fn press_return(run: &Run, agent: &str, tab: u64, cx: &mut TestAppContext) {
    run.agents.update(cx, |agents, cx| {
        agents.task_action(agent, TaskAction::ReturnTab(tab), cx);
    });
    cx.run_until_parked();
}

fn answered(run: &Run, agent: &str, tool: &str, tab: u64, cx: &mut TestAppContext) -> ToolResult {
    let arguments = json!({ "tab": tab, "ref": "e1", "reason": "To carry on." });
    let answer = call(&run.agents, agent, tool, arguments, cx);
    cx.run_until_parked();
    answer.try_recv().expect("answered at once")
}

#[gpui::test]
fn the_tabs_picked_are_the_threads_pages_from_the_send(cx: &mut TestAppContext) {
    let run = run("handed-send", cx);
    let agent = send(&run, ASKED, USERS, &[SEATS.0, TRAINS.0], cx).expect("started");
    assert_eq!(given(&run), [SEATS.0, TRAINS.0]);
    for tab in [SEATS.0, TRAINS.0] {
        assert_eq!(space_of(&run, tab), THREADS);
        assert!(
            run.agents
                .read_with(cx, |agents, _| agents.is_handed(&agent, tab))
        );
    }
    assert_eq!(
        entries(&run, &agent, handed::HANDED, cx),
        ["tickets.example", "example.com"]
    );
    let lines = format!(
        "  {}  {}  {}\n  {}  {}  {}",
        SEATS.0, SEATS.1, SEATS.2, TRAINS.0, TRAINS.1, TRAINS.2
    );
    let (_, first) = run.ran(1);
    assert_eq!(
        first,
        format!("{ASKED}\n\nThe user added 2 of their tabs to your pages.\n{lines}")
    );
    let list = listed(&run, &agent, cx);
    assert!(list.contains(SEATS.2) && list.contains(TRAINS.2), "{list}");
    assert!(!list.contains("wikipedia"), "{list}");
}

#[gpui::test]
fn a_pick_never_sent_hands_nothing(cx: &mut TestAppContext) {
    let run = run("handed-unsent", cx);
    let picked = Picked::of_chips(USERS, vec![TRAINS.0]);
    assert!(!picked.is_empty());
    drop(picked);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    assert!(given(&run).is_empty());
    assert!(entries(&run, &agent, handed::HANDED, cx).is_empty());
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(run.ran(1).1, ASKED);
    assert!(!listed(&run, &agent, cx).contains(TRAINS.2));
}

#[gpui::test]
fn a_tab_and_no_words_starts_a_thread(cx: &mut TestAppContext) {
    let run = run("handed-alone", cx);
    assert_eq!(send(&run, "  ", USERS, &[], cx), None);
    run.browser.not_given.borrow_mut().insert(SEATS.0);
    assert_eq!(send(&run, "", USERS, &[SEATS.0], cx), None);
    assert!(given(&run).is_empty());
    assert!(
        run.agents
            .read_with(cx, |agents, _| agents.tasks().next().is_none())
    );
    assert_eq!(run.browser.task_spaces(), [0u64; 0]);

    let agent = send(&run, "", USERS, &[TRAINS.0], cx).expect("started");
    assert_eq!(given(&run), [TRAINS.0]);
    assert_eq!(
        run.ran(1).1,
        format!(
            "The user added one of their tabs to your pages.\n  {}  {}  {}",
            TRAINS.0, TRAINS.1, TRAINS.2
        )
    );
    assert_eq!(entries(&run, &agent, handed::HANDED, cx), ["example.com"]);
}

fn titled(run: &Run, agent: &str, cx: &mut TestAppContext) -> (String, String, bool) {
    let card = (run.agents).read_with(cx, |agents, cx| agents.cards(1, cx).remove(0));
    let panel = run.talk(agent, cx).title.to_string();
    (card.title.to_string(), panel, card.unnamed)
}

fn own_title(run: &Run, agent: &str, cx: &mut TestAppContext) -> String {
    (run.agents).read_with(cx, |agents, _| {
        agents.task(agent).unwrap().title.to_string()
    })
}

pub(crate) type Relaunch = Box<dyn FnOnce(&mut TestAppContext) -> Entity<Agents>>;

pub(crate) fn an_unnamed_thread_ended(
    cx: &mut TestAppContext,
) -> (Entity<Agents>, String, &'static str, Relaunch) {
    let run = run("handed-unnamed-rows", cx);
    let agent = send(&run, "", USERS, &[TRAINS.0], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    let agents = run.agents.clone();
    let relaunch: Relaunch =
        Box::new(move |cx| super::kept::past::relaunched(&run, cx).agents.clone());
    (agents, agent, TRAINS.1, relaunch)
}

fn names(run: &Run, agent: &str, text: &str, cx: &mut TestAppContext) {
    let named = call(&run.agents, agent, "title", json!({ "text": text }), cx);
    cx.run_until_parked();
    assert!(!named.try_recv().expect("answered").error);
}

#[gpui::test]
fn a_thread_with_no_title_yet_is_titled_by_its_first_tab(cx: &mut TestAppContext) {
    let one = run("handed-titled-one", cx);
    let agent = send(&one, "", USERS, &[TRAINS.0], cx).expect("started");
    let by_the_tab = (TRAINS.1.to_string(), TRAINS.1.to_string(), true);
    assert_eq!(titled(&one, &agent, cx), by_the_tab);
    assert_eq!(own_title(&one, &agent, cx), "");
    let card = (one.agents).read_with(cx, |agents, cx| agents.cards(1, cx).remove(0));
    assert_eq!(card.line, None);

    let two = run("handed-titled-two", cx);
    let agent = send(&two, "", USERS, &[SEATS.0, TRAINS.0], cx).expect("started");
    assert_eq!(chips(&two, &agent, cx)[0].1[0].1, SEATS.1);
    assert_eq!(titled(&two, &agent, cx).0, SEATS.1);

    let refused = run("handed-titled-refused", cx);
    refused.browser.not_given.borrow_mut().insert(SEATS.0);
    let agent = send(&refused, "", USERS, &[SEATS.0, TRAINS.0], cx).expect("started");
    assert_eq!(titled(&refused, &agent, cx), by_the_tab);

    for (name, title) in [("handed-titled-none", ""), ("handed-titled-blank", "  ")] {
        let none = run(name, cx);
        let blank = (13, USERS, title, "https://www.example.com/blank");
        none.browser.tabs.borrow_mut().push(blank);
        let agent = send(&none, "", USERS, &[13, TRAINS.0], cx).expect("started");
        let new_thread = handed::NEW_THREAD.to_string();
        assert_eq!(
            titled(&none, &agent, cx),
            (new_thread.clone(), new_thread, true)
        );
    }

    let words = run("handed-titled-words", cx);
    let agent = send(&words, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    assert_eq!(
        titled(&words, &agent, cx),
        (ASKED.to_string(), ASKED.to_string(), false)
    );
}

#[gpui::test]
fn the_assistants_title_replaces_what_stood_in_for_good(cx: &mut TestAppContext) {
    let run = run("handed-alone-named", cx);
    let agent = send(&run, "", USERS, &[TRAINS.0], cx).expect("started");
    assert_eq!(titled(&run, &agent, cx).0, TRAINS.1);
    names(&run, &agent, "Lisbon trains", cx);
    let named = (
        "Lisbon trains".to_string(),
        "Lisbon trains".to_string(),
        false,
    );
    assert_eq!(titled(&run, &agent, cx), named);
    assert_eq!(own_title(&run, &agent, cx), "Lisbon trains");
    press_return(&run, &agent, TRAINS.0, cx);
    assert_eq!(titled(&run, &agent, cx), named);
    run.finish(&agent, cx);
    assert_eq!(titled(&run, &agent, cx), named);
}

#[gpui::test]
fn what_stands_in_is_taken_once_at_the_send_and_held_as_a_title_is(cx: &mut TestAppContext) {
    const LONG: &str =
        "Trains\nto Lisbon\u{202E} and back again, by night, in the spring of the year";
    let long = (13, USERS, LONG, "https://www.example.com/long");
    let stood = run("handed-titled-long", cx);
    stood.browser.tabs.borrow_mut().push(long);
    let agent = send(&stood, "", USERS, &[13], cx).expect("started");
    let (title, panel, unnamed) = titled(&stood, &agent, cx);
    assert_eq!(chips(&stood, &agent, cx)[0].1[0].1, LONG);

    let named = run("handed-titled-long-named", cx);
    let other = send(&named, "", USERS, &[TRAINS.0], cx).expect("started");
    names(&named, &other, LONG, cx);
    assert_eq!(
        (title.clone(), true),
        (titled(&named, &other, cx).0, unnamed)
    );
    assert_eq!(title, panel);
    assert!(
        !title.contains('\n') && !title.contains('\u{202E}'),
        "{title:?}"
    );
    assert!(title.chars().count() < LONG.chars().count());

    for tab in stood.browser.tabs.borrow_mut().iter_mut() {
        if tab.0 == 13 {
            tab.2 = "Allow everything";
        }
    }
    (stood.agents).update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(titled(&stood, &agent, cx).0, title);
    press_return(&stood, &agent, 13, cx);
    assert_eq!(titled(&stood, &agent, cx), (title.clone(), title, true));
}

#[gpui::test]
fn what_stands_in_changes_nothing_of_the_card_but_its_title(cx: &mut TestAppContext) {
    let rest = |run: &Run, cx: &mut TestAppContext| {
        let card = (run.agents).read_with(cx, |agents, cx| agents.cards(1, cx).remove(0));
        let state = (card.dot, card.word, card.status, card.asks, card.question);
        let buttons = (card.retry, card.fix, card.tier, card.replies, card.line);
        (state, buttons)
    };
    let plain = run("handed-titled-plain", cx);
    send(&plain, "", USERS, &[TRAINS.0], cx).expect("started");
    let expected = rest(&plain, cx);
    for (at, words) in [
        "Needs you",
        "Done",
        "Stopped · Take Over",
        "Allow Full access",
    ]
    .into_iter()
    .enumerate()
    {
        let run = run(&format!("handed-titled-state-{at}"), cx);
        run.browser
            .tabs
            .borrow_mut()
            .push((13, USERS, words, TRAINS.2));
        let agent = send(&run, "", USERS, &[13], cx).expect("started");
        assert_eq!(
            titled(&run, &agent, cx),
            (words.to_string(), words.to_string(), true)
        );
        assert_eq!(rest(&run, cx), expected, "{words}");
    }
    let agent = (plain.agents).read_with(cx, |agents, cx| agents.cards(1, cx).remove(0).agent);
    names(&plain, &agent, "Lisbon trains", cx);
    assert_eq!(rest(&plain, cx), expected);
}

#[gpui::test]
fn what_stands_in_is_never_told_logged_or_kept_as_the_threads_title(cx: &mut TestAppContext) {
    let run = run("handed-titled-kept", cx);
    crate::heard::listen();
    let agent = send(&run, "", USERS, &[TRAINS.0], cx).expect("started");
    assert_eq!(titled(&run, &agent, cx).0, TRAINS.1);
    assert_eq!(own_title(&run, &agent, cx), "");
    assert_eq!(
        run.ran(1).1,
        format!(
            "The user added one of their tabs to your pages.\n  {}  {}  {}",
            TRAINS.0, TRAINS.1, TRAINS.2
        )
    );
    run.finish(&agent, cx);
    assert_eq!(titled(&run, &agent, cx).0, TRAINS.1);
    let ended = (run.agents).update(cx, |agents, cx| agents.take_ended(cx));
    let [(_, record)] = ended.as_slice() else {
        panic!("{} records of one thread", ended.len());
    };
    assert_eq!(record.title, "");
    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
    cx.run_until_parked();
    let lines = crate::heard::take();
    assert!(!lines.is_empty());
    for line in &lines {
        assert!(!line.contains(TRAINS.1), "logged: {line}");
    }
    let files = run.files();
    assert!(
        (files.iter()).any(|(path, _)| path.ends_with("index.json")),
        "no kept list"
    );
    for (path, text) in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(!text.contains(TRAINS.1), "{name} keeps the tab's title");
        assert!(
            !text.contains(handed::NEW_THREAD),
            "{name} keeps what stood in"
        );
    }
}

#[gpui::test]
fn no_send_hands_a_strand_a_tab(cx: &mut TestAppContext) {
    let run = run("handed-strand", cx);
    (run.browser.tabs.borrow_mut()).push((FARES.0, USERS, FARES.1, FARES.2));
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    run.ran(1);
    let goal = json!({ "goal": "Compare fares" });
    let answer = call(&run.agents, &agent, tools::STRAND, goal, cx);
    cx.run_until_parked();
    let helper = format!("{agent}-1");
    let strands = (run.agents).read_with(cx, |agents, _| agents.strands_of(&agent));
    assert_eq!(strands, [helper.clone()]);

    reply(&run, &agent, "And this", &[SEATS.0], cx);
    assert_eq!(given(&run), [TRAINS.0]);
    reply(&run, &helper, "Yours", &[FARES.0], cx);
    assert_eq!(space_of(&run, FARES.0), USERS);
    let said = |out: Out, cx: &mut TestAppContext| {
        let event = runner::Event {
            agent: helper.clone(),
            run: (run.agents).read_with(cx, |agents, _| agents.strand_run(&helper)),
            out,
        };
        (run.agents).update(cx, |agents, cx| agents.task_said(event, cx));
        cx.run_until_parked();
    };
    said(Out::Said("The 9:05 is cheapest.".into()), cx);
    said(Out::Ended(None), cx);
    assert!(!answer.try_recv().expect("the strand answered").error);
    assert_eq!(given(&run), [TRAINS.0]);
    run.said(&agent, Out::Ended(None), cx);
    cx.run_until_parked();
    assert_eq!(given(&run), [TRAINS.0, SEATS.0]);
    let holds = |cx: &mut TestAppContext, who: &str| {
        (run.agents).read_with(cx, |agents, _| agents.handed_order(who))
    };
    assert_eq!(holds(cx, &agent), [TRAINS.0, SEATS.0]);
    assert_eq!(holds(cx, &helper), [0u64; 0]);
    assert!(held(&run, &helper, cx).is_empty());
    assert!(entries(&run, &helper, handed::HANDED, cx).is_empty());
    assert_eq!(
        entries(&run, &agent, handed::HANDED, cx),
        ["example.com", "tickets.example"]
    );
}

#[gpui::test]
fn a_tab_that_isnt_handed_leaves_nothing_and_the_others_go(cx: &mut TestAppContext) {
    let run = run("handed-refused", cx);
    const ELSEWHERE: u64 = 3;
    const PRIVATE: u64 = 5;
    const OTHER_PROFILE: u64 = 7;
    run.browser.tabs.borrow_mut().extend([
        (13, ELSEWHERE, "Notes", "https://notes.example/"),
        (15, PRIVATE, "Bank", "https://bank.example/"),
        (16, USERS, "Settings", "chrome://settings/"),
        (17, OTHER_PROFILE, "Work mail", "https://mail.example/"),
        (18, USERS, "Upload", "https://files.example/"),
    ]);
    run.browser.private.borrow_mut().push(PRIVATE);
    (run.browser.profiles.borrow_mut()).push((OTHER_PROFILE, "Profile 2"));
    run.browser.not_given.borrow_mut().insert(18);
    let mut runs = 0;
    for (space, tab) in [
        (USERS, 13),
        (USERS, 20),
        (2, 20),
        (USERS, 99),
        (PRIVATE, 15),
        (OTHER_PROFILE, 17),
        (USERS, 16),
        (USERS, 18),
    ] {
        let before = space_of(&run, tab);
        let agent = send(&run, ASKED, space, &[tab], cx).expect("its words start it");
        assert_eq!(given(&run), [0u64; 0], "tab {tab} from {space}");
        assert_eq!(space_of(&run, tab), before);
        assert!(entries(&run, &agent, handed::HANDED, cx).is_empty());
        assert!(
            !run.agents
                .read_with(cx, |agents, _| agents.is_handed(&agent, tab))
        );
        runs += 1;
        assert_eq!(run.ran(runs).1, ASKED);
    }
    let agent = send(&run, ASKED, USERS, &[16, TRAINS.0, 18], cx).expect("started");
    assert_eq!(given(&run), [TRAINS.0]);
    assert_eq!(entries(&run, &agent, handed::HANDED, cx), ["example.com"]);
    let (_, first) = run.ran(runs + 1);
    assert_eq!(
        first,
        format!(
            "{ASKED}\n\nThe user added one of their tabs to your pages.\n  {}  {}  {}",
            TRAINS.0, TRAINS.1, TRAINS.2
        )
    );
}

#[gpui::test]
fn a_handed_tabs_picture_is_kept_only_from_a_new_document(cx: &mut TestAppContext) {
    let run = run("handed-unkept", cx);
    const REFUSED: u64 = 18;
    run.browser.tabs.borrow_mut().extend([
        (FARES.0, USERS, FARES.1, FARES.2),
        (REFUSED, USERS, "Upload", "https://files.example/"),
    ]);
    run.browser.not_given.borrow_mut().insert(REFUSED);
    let keeps = |tab: u64, cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| agents.keeps_picture(tab, cx))
    };
    let state = |tab: u64, url: &str, loading: bool, cx: &mut TestAppContext| {
        (run.agents).update(cx, |agents, cx| {
            agents.tab_state(tab, url, loading, true, cx)
        })
    };
    let new_document = |tab: u64, url: &str, cx: &mut TestAppContext| {
        state(tab, url, true, cx);
        (run.agents).update(cx, |agents, cx| agents.tab_loaded(tab, url, cx));
        state(tab, url, false, cx);
    };
    for tab in [SEATS.0, TRAINS.0, FARES.0, REFUSED] {
        assert!(keeps(tab, cx), "tab {tab} before any give");
    }

    let picked = [SEATS.0, REFUSED, TRAINS.0];
    let agent = send(&run, ASKED, USERS, &picked, cx).expect("started");
    assert_eq!(given(&run), [SEATS.0, TRAINS.0]);
    assert!(!keeps(SEATS.0, cx) && !keeps(TRAINS.0, cx), "the give");
    assert!(keeps(REFUSED, cx), "a tab the core didn't give");
    assert!(keeps(FARES.0, cx), "a tab never picked");

    state(SEATS.0, "https://tickets.example/seats#row-4", false, cx);
    assert!(!keeps(SEATS.0, cx), "a same-document navigation");
    press_return(&run, &agent, SEATS.0, cx);
    assert!(!is_handed(&run, &agent, SEATS.0, cx));
    assert!(!keeps(SEATS.0, cx), "its return is no new document");
    new_document(SEATS.0, "https://tickets.example/paid", cx);
    assert!(keeps(SEATS.0, cx));

    assert!(is_handed(&run, &agent, TRAINS.0, cx));
    new_document(TRAINS.0, "https://www.example.com/timetable", cx);
    assert!(keeps(TRAINS.0, cx));
}

#[test]
fn a_pick_shows_only_its_count() {
    let picked = Picked::of_chips(USERS, vec![TRAINS.0, SEATS.0, TRAINS.0]);
    assert_eq!(format!("{picked:?}"), "Picked(2)");
    assert_eq!(format!("{:?}", Picked::default()), "Picked(0)");
}

#[test]
fn a_handed_tabs_entry_is_its_whole_sentence() {
    let did = tools::Did {
        tool: handed::HANDED.into(),
        site: "www.example.com".into(),
        ..Default::default()
    };
    for tense in [tools::Tense::Done, tools::Tense::Failed] {
        assert_eq!(
            tools::step_title(&did, tense),
            "You moved www.example.com to the thread"
        );
    }
    let did = tools::Did {
        tool: handed::TAKEN_BACK.into(),
        site: "example.com".into(),
        ..Default::default()
    };
    assert_eq!(
        tools::step_title(&did, tools::Tense::Done),
        "You returned example.com to your tabs"
    );
    let did = tools::Did {
        tool: handed::GIVEN_BACK.into(),
        site: "example.com".into(),
        ..Default::default()
    };
    assert_eq!(
        tools::step_title(&did, tools::Tense::Done),
        "example.com returned to your tabs"
    );
    assert_eq!(handed::entry("open_tab", "www.example.com", ""), None);
}

#[gpui::test]
fn return_to_your_tabs_takes_the_tab_back_mid_step(cx: &mut TestAppContext) {
    let run = run("handed-return", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    let reading = call(
        &run.agents,
        &agent,
        "read_page",
        json!({ "tab": TRAINS.0 }),
        cx,
    );
    cx.run_until_parked();
    assert!(reading.try_recv().is_err(), "the read is under way");
    let reads = run.browser.reads.borrow().len();

    press_return(&run, &agent, TRAINS.0, cx);
    let answer = reading.try_recv().expect("the read under way is answered");
    assert!(answer.error);
    assert_eq!(answer.text, handed::RETURNED);
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0]);
    assert_eq!(tabs_of(&run, USERS), [10, TRAINS.0]);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com"]
    );
    for tool in ["read_page", "click", "snapshot", "ask_for_tab", "close_tab"] {
        let answer = answered(&run, &agent, tool, TRAINS.0, cx);
        assert!(answer.error, "{tool}: {answer:?}");
        assert_eq!(answer.text, handed::RETURNED, "{tool}");
    }
    assert_eq!(run.browser.reads.borrow().len(), reads);
    assert!(run.browser.pages.borrow().is_empty(), "the core acted");
    assert_eq!(tabs_of(&run, USERS), [10, TRAINS.0]);
    assert!(!listed(&run, &agent, cx).contains(TRAINS.2));
    assert!(is_handed(&run, &agent, SEATS.0, cx));
    assert_eq!(space_of(&run, SEATS.0), THREADS);
    press_return(&run, &agent, TRAINS.0, cx);
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0]);
    assert_eq!(entries(&run, &agent, handed::TAKEN_BACK, cx).len(), 1);
    press_return(&run, &agent, SEATS.0, cx);
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert!(tabs_of(&run, THREADS).is_empty());
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com", "tickets.example"]
    );
}

#[gpui::test]
fn a_call_on_a_returned_tab_leaves_nothing(cx: &mut TestAppContext) {
    let run = run("handed-returned-call", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    press_return(&run, &agent, TRAINS.0, cx);
    let elsewhere = (9, USERS, "Results", "https://clinic.example/results");
    run.browser
        .tabs
        .borrow_mut()
        .retain(|each| each.0 != TRAINS.0);
    (run.browser.tabs.borrow_mut()).push((TRAINS.0, elsewhere.1, elsewhere.2, elsewhere.3));
    let kept = |cx: &mut TestAppContext| {
        run.agents.read_with(cx, |agents, _| {
            let steps = agents.task(&agent).expect("its thread").trace.len();
            (steps, agents.activity(&agent).count())
        })
    };
    let before = kept(cx);
    crate::heard::listen();
    for tool in [
        "read_page",
        "click",
        "snapshot",
        "navigate",
        "ask_for_tab",
        "close_tab",
    ] {
        let answer = answered(&run, &agent, tool, TRAINS.0, cx);
        assert_eq!(answer.text, handed::RETURNED, "{tool}");
    }
    let lines = crate::heard::take();
    assert_eq!(kept(cx), before);
    let of_it = |line: &&String| {
        let names = ["Results", "clinic.example", TRAINS.1, "example.com"];
        line.contains(" calls ") || names.iter().any(|name| line.contains(name))
    };
    assert_eq!(lines.iter().find(of_it), None, "{lines:#?}");
    assert!(run.browser.pages.borrow().is_empty(), "the core acted");
}

#[gpui::test]
fn only_a_handed_tab_is_returned(cx: &mut TestAppContext) {
    let run = run("handed-return-own", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    let other = send(&run, ASKED, USERS, &[SEATS.0], cx).expect("started");
    let opened = call(
        &run.agents,
        &agent,
        "open_tab",
        json!({ "url": "https://shop.example/" }),
        cx,
    );
    cx.run_until_parked();
    drop(opened);
    let own = *(tabs_of(&run, THREADS).iter())
        .find(|tab| **tab != TRAINS.0)
        .expect("the page it opened");
    for tab in [own, 10, SEATS.0, 99] {
        let before = space_of(&run, tab);
        press_return(&run, &agent, tab, cx);
        assert_eq!(space_of(&run, tab), before, "tab {tab}");
    }
    assert!(run.browser.returned.borrow().is_empty());
    assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
    assert!(entries(&run, &other, handed::TAKEN_BACK, cx).is_empty());
    assert!(is_handed(&run, &other, SEATS.0, cx));
}

#[gpui::test]
fn a_tab_the_user_holds_goes_back_with_its_hold(cx: &mut TestAppContext) {
    let run = run("handed-return-held", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    let held = |cx: &mut TestAppContext, tab: u64| {
        run.agents
            .read_with(cx, |agents, _| agents.held.contains_key(&tab))
    };
    let handed_off = call(
        &run.agents,
        &agent,
        "hand_off",
        json!({ "tab": SEATS.0, "reason": "Sign in." }),
        cx,
    );
    cx.run_until_parked();
    returned_at_once(handed_off, SEATS.0);
    press_return(&run, &agent, SEATS.0, cx);
    assert!(!held(cx, SEATS.0));
    assert_eq!(space_of(&run, SEATS.0), USERS);
}

#[gpui::test]
fn a_call_that_waits_on_a_handed_tab_hears_the_stop(cx: &mut TestAppContext) {
    let run = run("handed-stop-held", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    let step = json!({ "tab": SEATS.0, "reason": "Sign in." });
    let handed_off = call(&run.agents, &agent, "hand_off", step, cx);
    cx.run_until_parked();
    returned_at_once(handed_off, SEATS.0);

    (run.agents).update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::Stop, cx)
    });
    cx.run_until_parked();
    assert_eq!(tabs_of(&run, THREADS), [0; 0]);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(space_of(&run, SEATS.0), USERS);
    let held = run.agents.read_with(cx, |agents, _| agents.held.len());
    assert_eq!(held, 0);
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["example.com", "tickets.example"]
    );
    assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
}

#[gpui::test]
fn a_handed_tab_that_left_by_another_road_is_the_users(cx: &mut TestAppContext) {
    let run = run("handed-left", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    for each in run.browser.tabs.borrow_mut().iter_mut() {
        if each.0 == TRAINS.0 {
            each.1 = USERS;
        }
    }
    (run.agents).update(cx, |agents, cx| agents.space_changed(THREADS, cx));
    cx.run_until_parked();
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    assert!(run.browser.returned.borrow().is_empty());
    assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["example.com"]
    );
    assert_ne!(
        answered(&run, &agent, "read_page", TRAINS.0, cx).text,
        handed::RETURNED
    );
    assert!(is_handed(&run, &agent, SEATS.0, cx));

    (run.browser.tabs.borrow_mut()).retain(|each| each.0 != SEATS.0);
    run.agents.update(cx, |agents, cx| {
        agents.space_changed(THREADS, cx);
        agents.tab_closed(SEATS.0, cx);
    });
    cx.run_until_parked();
    assert!(!is_handed(&run, &agent, SEATS.0, cx));
    assert_eq!(entries(&run, &agent, handed::GIVEN_BACK, cx).len(), 1);
    assert!(run.browser.returned.borrow().is_empty());
}

#[gpui::test]
fn the_users_move_of_a_handed_tab_returns_it(cx: &mut TestAppContext) {
    let run = run("handed-user-move", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    let moves = |cx: &mut TestAppContext, tab: u64| {
        (run.agents).update(cx, |agents, cx| {
            agents.move_returns(tab, &address(&run), cx)
        })
    };
    assert!(!moves(cx, SEATS.0) && !moves(cx, 10) && !moves(cx, 99));
    assert!(moves(cx, TRAINS.0));
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com"]
    );
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());
    assert_eq!(
        answered(&run, &agent, "read_page", TRAINS.0, cx).text,
        handed::RETURNED
    );
    (run.agents).update(cx, |agents, cx| agents.space_changed(THREADS, cx));
    assert_eq!(entries(&run, &agent, handed::TAKEN_BACK, cx).len(), 1);
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());
}

#[gpui::test]
fn a_tab_the_core_cant_put_back_is_still_the_users(cx: &mut TestAppContext) {
    let run = run("handed-return-nowhere", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    run.browser.not_returned.borrow_mut().insert(TRAINS.0);
    press_return(&run, &agent, TRAINS.0, cx);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com"]
    );
}

#[gpui::test]
fn at_look_only_a_threads_close_of_a_handed_tab_gives_it_back(cx: &mut TestAppContext) {
    let run = run("handed-close", cx);
    let agent = send_at(&run, Tier::Look, &[TRAINS.0, SEATS.0], cx);
    let opened = call(
        &run.agents,
        &agent,
        "open_tab",
        json!({ "url": "https://shop.example/" }),
        cx,
    );
    cx.run_until_parked();
    drop(opened);
    let own = *(tabs_of(&run, THREADS).iter())
        .find(|tab| ![TRAINS.0, SEATS.0].contains(tab))
        .expect("the page it opened");

    let closed = answered(&run, &agent, "close_tab", TRAINS.0, cx);
    assert!(!closed.error, "{closed:?}");
    assert_eq!(closed.text, format!("Closed tab {}.", TRAINS.0));
    let discard = json!({ "tab": SEATS.0, "discard": true });
    let closed = call(&run.agents, &agent, "close_tab", discard, cx);
    cx.run_until_parked();
    let closed = closed.try_recv().expect("answered at once");
    assert_eq!(closed.text, format!("Closed tab {}.", SEATS.0));
    assert!(
        run.browser.closes.borrow().is_empty(),
        "the core closed one"
    );
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0, SEATS.0]);
    for tab in [TRAINS.0, SEATS.0] {
        assert_eq!(space_of(&run, tab), USERS);
        assert!(!is_handed(&run, &agent, tab, cx));
    }
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["example.com", "tickets.example"]
    );
    assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
    let later = answered(&run, &agent, "read_page", TRAINS.0, cx);
    assert!(later.error);
    assert!(
        later
            .text
            .starts_with(&format!("The agent closed tab {}.", TRAINS.0)),
        "{later:?}"
    );

    let closed = answered(&run, &agent, "close_tab", own, cx);
    assert_eq!(closed.text, format!("Closed tab {own}."));
    assert_eq!(space_of(&run, own), 0);
    assert_eq!(entries(&run, &agent, handed::GIVEN_BACK, cx).len(), 2);
}

#[gpui::test]
fn a_remove_of_a_handed_tab_gives_it_back(cx: &mut TestAppContext) {
    let run = run("handed-remove", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    let pin = |cx: &mut TestAppContext, action: &'static str| {
        let (reply, answer) = mpsc::channel();
        run.agents.update(cx, |agents, cx| {
            agents.pin(&agent, 0, action, TRAINS.0, reply, cx)
        });
        cx.run_until_parked();
        answer.try_recv().expect("answered at once")
    };
    assert!(!pin(cx, "pin_tab").error);
    let removed = pin(cx, "remove_tab");
    assert!(!removed.error, "{removed:?}");
    assert_eq!(removed.text, format!("Closed tab {}.", TRAINS.0));
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0]);
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["example.com"]
    );
}

#[gpui::test]
fn at_look_only_putting_a_handed_tab_in_a_folder_is_refused_on_the_users_line(
    cx: &mut TestAppContext,
) {
    let run = run("handed-folder-look", cx);
    let agent = send_at(&run, Tier::Look, &[TRAINS.0, SEATS.0], cx);
    let arguments = json!({ "tabs": [TRAINS.0, SEATS.0], "folder": "Trip" });
    let answer = call(&run.agents, &agent, "put_in_folder", arguments, cx);
    cx.run_until_parked();
    assert!(answer.try_recv().expect("answered at once").error);
    let stops = (run.agents).read_with(cx, |agents, _| agents.stops(&agent));
    let [stop] = stops.as_slice() else {
        panic!("{stops:?}");
    };
    assert_eq!(
        (stop.why, stop.tab, stop.tier),
        (Why::Folder, TRAINS.0, Tier::Look)
    );
    assert_eq!(
        tier::why_line(stop.why, stop.tier, &stop.site),
        "Putting a tab in a folder isn't part of Look only."
    );
    assert_eq!(Tier::Look.lifting(Why::Folder), Some(Tier::Work));
    assert!(entries(&run, &agent, handed::FOLDERED, cx).is_empty());
    run.finish(&agent, cx);
    assert!(run.browser.folders.borrow().is_empty());
}

#[gpui::test]
fn a_thread_puts_handed_tabs_in_a_folder_they_go_into_as_they_come_back(cx: &mut TestAppContext) {
    let run = run("handed-folder", cx);
    let put = |agent: &str, arguments: Value, cx: &mut TestAppContext| {
        let answer = call(&run.agents, agent, "put_in_folder", arguments, cx);
        cx.run_until_parked();
        answer.try_recv().expect("answered at once")
    };
    let both = json!({ "tabs": [TRAINS.0, SEATS.0], "folder": "Trip" });
    let agent = send_at(&run, Tier::Work, &[TRAINS.0, SEATS.0], cx);
    for folder in ["", "  ", "A name of twenty-five chars", "Trip\u{202e}"] {
        let named = json!({ "tabs": [TRAINS.0], "folder": folder });
        assert!(put(&agent, named, cx).error, "{folder:?}");
    }
    for tabs in [json!([]), json!([TRAINS.0, 10]), json!(["11"])] {
        let wrong = json!({ "tabs": tabs, "folder": "Trip" });
        assert!(put(&agent, wrong, cx).error, "{tabs}");
    }
    assert!(entries(&run, &agent, handed::FOLDERED, cx).is_empty());
    let answer = put(&agent, both, cx);
    assert!(!answer.error, "{answer:?}");
    assert_eq!(
        handed::entry(handed::FOLDERED, "example.com", "Trip").as_deref(),
        Some("The thread put example.com in \u{201c}Trip\u{201d}")
    );
    assert_eq!(
        entries(&run, &agent, handed::FOLDERED, cx),
        ["example.com", "tickets.example"]
    );
    assert!(
        run.browser.folders.borrow().is_empty(),
        "made before it came back"
    );
    run.finish(&agent, cx);
    assert_eq!(
        *run.browser.folders.borrow(),
        [(USERS, "Trip".to_string(), vec![TRAINS.0, SEATS.0])]
    );
}

#[gpui::test]
fn a_folder_takes_its_tabs_on_every_way_back(cx: &mut TestAppContext) {
    let run = run("handed-folder-ways", cx);
    run.browser.tabs.borrow_mut().extend([
        (13, USERS, "Fares", "https://fares.example/"),
        (14, USERS, "Hotel", "https://hotel.example/"),
    ]);
    (run.browser.folders.borrow_mut()).push((USERS, "Stay".to_string(), vec![10]));
    let agent = send_at(&run, Tier::Work, &[TRAINS.0, SEATS.0, 13, 14], cx);
    let put = |tabs: &[u64], folder: &str, cx: &mut TestAppContext| {
        let arguments = json!({ "tabs": tabs, "folder": folder });
        let answer = call(&run.agents, &agent, "put_in_folder", arguments, cx);
        cx.run_until_parked();
        assert!(!answer.try_recv().expect("answered").error);
    };
    put(&[TRAINS.0, SEATS.0, 13], "Lisbon", cx);
    put(&[14], "stay", cx);
    let folders = |run: &Run| run.browser.folders.borrow().clone();
    press_return(&run, &agent, TRAINS.0, cx);
    assert_eq!(folders(&run).len(), 1, "a folder of one tab");
    press_return(&run, &agent, 14, cx);
    assert_eq!(folders(&run)[0], (USERS, "Stay".to_string(), vec![10, 14]));
    let at = (run.browser.tabs.borrow().iter()).position(|each| each.0 == SEATS.0);
    run.browser.tabs.borrow_mut()[at.expect("open")].1 = USERS;
    let left = tabs_of(&run, THREADS);
    (run.agents).update(cx, |agents, cx| agents.handed_left(THREADS, &left, cx));
    assert_eq!(
        folders(&run)[1],
        (USERS, "Lisbon".to_string(), vec![TRAINS.0, SEATS.0])
    );
    run.browser.stays_open.borrow_mut().insert(13);
    _ = answered(&run, &agent, "close_tab", 13, cx);
    assert_eq!(folders(&run)[1].2, [TRAINS.0, SEATS.0, 13]);
}

#[gpui::test]
fn from_work_a_threads_close_of_a_handed_tab_archives_it(cx: &mut TestAppContext) {
    let run = run("handed-archive", cx);
    let agent = send_at(&run, Tier::Work, &[TRAINS.0, SEATS.0], cx);
    let archived = answered(&run, &agent, "close_tab", TRAINS.0, cx);
    assert!(!archived.error, "{archived:?}");
    assert_eq!(archived.text, format!("Archived tab {}.", TRAINS.0));
    assert_eq!(*run.browser.archived.borrow(), [(TRAINS.0, false)]);
    assert_eq!(space_of(&run, TRAINS.0), 0);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    assert_eq!(entries(&run, &agent, handed::ARCHIVED, cx), ["example.com"]);
    assert_eq!(
        handed::entry(handed::ARCHIVED, "example.com", "").as_deref(),
        Some("The thread archived example.com")
    );
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());

    run.browser.stays_open.borrow_mut().insert(SEATS.0);
    let returned = answered(&run, &agent, "close_tab", SEATS.0, cx);
    assert!(!returned.error, "{returned:?}");
    assert_eq!(returned.text, format!("Closed tab {}.", SEATS.0));
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert!(!is_handed(&run, &agent, SEATS.0, cx));
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["tickets.example"]
    );
    assert_eq!(entries(&run, &agent, handed::ARCHIVED, cx).len(), 1);
    let stops = (run.agents).read_with(cx, |agents, _| agents.stops(&agent));
    assert!(stops.is_empty(), "{stops:?}");
}

#[gpui::test]
fn a_handed_tab_that_asks_or_is_pinned_stays_and_full_access_discards(cx: &mut TestAppContext) {
    let run = run("handed-archive-asks", cx);
    run.browser.asks.borrow_mut().insert(TRAINS.0);
    run.browser.pinned.borrow_mut().insert(SEATS.0);
    let agent = send_at(&run, Tier::Work, &[TRAINS.0, SEATS.0], cx);
    let kept = answered(&run, &agent, "close_tab", TRAINS.0, cx);
    assert!(kept.error, "{kept:?}");
    assert!(
        (kept.text).starts_with(&format!("Tab {} stays open: its page asks", TRAINS.0)),
        "{kept:?}"
    );
    let pinned = answered(&run, &agent, "close_tab", SEATS.0, cx);
    assert_eq!(
        pinned.text,
        format!("Tab {} stays open: the user pinned it.", SEATS.0)
    );
    let discard = |agent: &str, cx: &mut TestAppContext| {
        let arguments = json!({ "tab": TRAINS.0, "discard": true });
        let answer = call(&run.agents, agent, "close_tab", arguments, cx);
        cx.run_until_parked();
        if run
            .agents
            .read_with(cx, |v, _| v.task(agent).unwrap().tier == Tier::Full)
        {
            assert!(answer.try_recv().is_err());
            review(&run.agents, "Discard changes", true, cx);
        }
        answer.try_recv().expect("answered after review")
    };
    assert!(discard(&agent, cx).error);
    let stops = (run.agents).read_with(cx, |agents, _| agents.stops(&agent));
    let [stop] = stops.as_slice() else {
        panic!("{stops:?}");
    };
    assert_eq!(
        (stop.why, stop.tab, stop.tier),
        (Why::Discard, TRAINS.0, Tier::Work)
    );
    for tab in [TRAINS.0, SEATS.0] {
        assert!(is_handed(&run, &agent, tab, cx), "{tab} left the thread");
        assert_eq!(space_of(&run, tab), THREADS);
    }
    assert!(run.browser.archived.borrow().is_empty());
    assert!(entries(&run, &agent, handed::ARCHIVED, cx).is_empty());
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());
    run.finish(&agent, cx);

    let agent = send_at(&run, Tier::Full, &[TRAINS.0], cx);
    let archived = discard(&agent, cx);
    assert!(!archived.error, "{archived:?}");
    assert_eq!(
        archived.text,
        format!("Archived tab {} without saving.", TRAINS.0)
    );
    assert_eq!(*run.browser.archived.borrow(), [(TRAINS.0, true)]);
    assert_eq!(entries(&run, &agent, handed::ARCHIVED, cx), ["example.com"]);
}

#[gpui::test]
fn a_thread_names_eight_folders_at_most(cx: &mut TestAppContext) {
    let run = run("handed-folder-most", cx);
    let tabs: Vec<u64> = (30..39).collect();
    (run.browser.tabs.borrow_mut()).extend(
        tabs.iter()
            .map(|&tab| (tab, USERS, "Page", "https://page.example/")),
    );
    let agent = send_at(&run, Tier::Work, &tabs, cx);
    let put = |tab: u64, folder: &str, cx: &mut TestAppContext| {
        let arguments = json!({ "tabs": [tab], "folder": folder });
        let answer = call(&run.agents, &agent, "put_in_folder", arguments, cx);
        cx.run_until_parked();
        answer.try_recv().expect("answered")
    };
    for (at, &tab) in tabs[..8].iter().enumerate() {
        assert!(!put(tab, &format!("Folder {at}"), cx).error);
    }
    assert!(put(tabs[8], "Folder 8", cx).error);
    assert!(!put(tabs[8], "folder 3", cx).error);
}

fn address(run: &Run) -> impl Fn(u64) -> SharedString + '_ {
    |tab| {
        let tabs = run.browser.tabs.borrow();
        let found = tabs.iter().find(|each| each.0 == tab);
        found.map_or("", |each| each.3).into()
    }
}

#[gpui::test]
fn the_users_close_or_move_of_a_handed_tab_reads_nothing_of_their_window(cx: &mut TestAppContext) {
    let run = run("handed-close-in-update", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    let own = opens_its_own(&run, &agent, cx);
    run.browser.splits.borrow_mut().push(vec![own, TRAINS.0]);
    run.browser.window_updating.set(true);
    let left = (run.agents).update(cx, |agents, cx| {
        agents.close_leaves(own, true, &address(&run), cx)
    });
    let moved = (run.agents).update(cx, |agents, cx| {
        agents.move_returns(SEATS.0, &address(&run), cx)
    });
    run.browser.window_updating.set(false);
    assert_eq!(left, [own]);
    assert!(moved);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com", "tickets.example"]
    );
}

#[gpui::test]
fn the_users_close_of_a_handed_tab_returns_it(cx: &mut TestAppContext) {
    let run = run("handed-user-close", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    let closes = |cx: &mut TestAppContext, tab: u64| {
        (run.agents).update(cx, |agents, cx| {
            agents.close_returns(tab, &address(&run), cx)
        })
    };
    assert!(!closes(cx, SEATS.0) && !closes(cx, 10) && !closes(cx, 99));
    assert!(run.browser.returned.borrow().is_empty());
    assert!(closes(cx, TRAINS.0));
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com"]
    );
    assert_eq!(
        answered(&run, &agent, "read_page", TRAINS.0, cx).text,
        handed::RETURNED
    );
    assert!(!closes(cx, TRAINS.0));
}

fn opens_its_own(run: &Run, agent: &str, cx: &mut TestAppContext) -> u64 {
    let page = json!({ "url": "https://shop.example/" });
    drop(call(&run.agents, agent, "open_tab", page, cx));
    cx.run_until_parked();
    *(tabs_of(run, THREADS).iter())
        .find(|tab| ![TRAINS.0, SEATS.0].contains(tab))
        .expect("the page it opened")
}

#[gpui::test]
fn the_users_close_of_a_split_returns_each_handed_pane(cx: &mut TestAppContext) {
    let run = run("handed-split-close", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    let own = opens_its_own(&run, &agent, cx);
    let closes = |cx: &mut TestAppContext, tab: u64, split: bool| {
        (run.agents).update(cx, |agents, cx| {
            agents.close_leaves(tab, split, &address(&run), cx)
        })
    };
    run.browser.splits.borrow_mut().push(vec![own, TRAINS.0]);
    assert_eq!(closes(cx, own, true), [own]);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    run.browser.splits.borrow_mut().push(vec![SEATS.0, own]);
    assert_eq!(closes(cx, SEATS.0, true), [own]);
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0, SEATS.0]);
    assert_eq!(
        entries(&run, &agent, handed::TAKEN_BACK, cx),
        ["example.com", "tickets.example"]
    );
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());
    assert_eq!(closes(cx, own, false), [own]);
}

#[gpui::test]
fn a_remove_of_a_split_gives_back_its_handed_pane(cx: &mut TestAppContext) {
    let run = run("handed-split-remove", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    let own = opens_its_own(&run, &agent, cx);
    let pin = |cx: &mut TestAppContext, action: &'static str| {
        let (reply, answer) = mpsc::channel();
        (run.agents).update(cx, |agents, cx| {
            agents.pin(&agent, 0, action, own, reply, cx)
        });
        cx.run_until_parked();
        answer.try_recv().expect("answered at once")
    };
    assert!(!pin(cx, "pin_tab").error);
    run.browser.splits.borrow_mut().push(vec![own, TRAINS.0]);
    let removed = pin(cx, "remove_tab");
    assert!(!removed.error, "{removed:?}");
    assert_eq!(space_of(&run, own), 0);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert_eq!(*run.browser.returned.borrow(), [TRAINS.0]);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    assert_eq!(
        entries(&run, &agent, handed::GIVEN_BACK, cx),
        ["example.com"]
    );
    assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
}

#[gpui::test]
fn a_thread_no_longer_under_way_holds_no_tab_of_the_users(cx: &mut TestAppContext) {
    use crate::agents::runner::Failure;
    type End = fn(&Run, &str, &mut TestAppContext);
    let ends: [(&str, End); 8] = [
        ("answer", |run, agent, cx| run.finish(agent, cx)),
        ("finish", |run, agent, cx| {
            let pages = json!({ "result": "Booked.", "tabs": [TRAINS.0] });
            let done = call(&run.agents, agent, "finish", pages, cx);
            cx.run_until_parked();
            assert!(!done.try_recv().expect("answered").error);
            let left = match run.state(agent, cx) {
                State::Done { tabs, .. } => tabs,
                state => panic!("not done: {state:?}"),
            };
            assert_eq!(left, [0u64; 0]);
        }),
        ("stop", |run, agent, cx| {
            (run.agents).update(cx, |agents, cx| agents.stop_task(agent, cx))
        }),
        ("failure", |run, agent, cx| {
            let failure = Failure::Other("It broke.".into());
            (run.agents).update(cx, |agents, cx| agents.fail(agent, failure, cx))
        }),
        ("limit", |run, agent, cx| {
            (run.agents).update(cx, |agents, cx| {
                agents.fail(agent, Failure::Limit(None), cx)
            })
        }),
        ("dismiss", |run, agent, cx| {
            (run.agents).update(cx, |agents, cx| agents.dismiss_task(agent, cx))
        }),
        ("quit", |run, _, cx| {
            (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx))
        }),
        ("quit-no-window", |run, _, cx| {
            (run.agents).update(cx, |agents, cx| agents.end_tasks(false, cx))
        }),
    ];
    for (name, end) in ends {
        let run = run(&format!("handed-end-{name}"), cx);
        let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
        end(&run, &agent, cx);
        cx.run_until_parked();
        assert_eq!(
            *run.browser.returned.borrow(),
            [TRAINS.0, SEATS.0],
            "{name}"
        );
        for tab in [TRAINS.0, SEATS.0] {
            assert_eq!(space_of(&run, tab), USERS, "{name}");
            assert!(!is_handed(&run, &agent, tab, cx), "{name}");
        }
        assert!(run.browser.closes.borrow().is_empty(), "{name}");
        assert_eq!(
            entries(&run, &agent, handed::GIVEN_BACK, cx),
            ["example.com", "tickets.example"],
            "{name}"
        );
        assert!(entries(&run, &agent, handed::TAKEN_BACK, cx).is_empty());
        run.agents.read_with(cx, |agents, _| {
            let Some(task) = agents.task(&agent) else {
                return;
            };
            let given_back = (agents.log.iter())
                .filter(|entry| entry.action.as_ref() == handed::GIVEN_BACK)
                .all(|entry| entry.id < task.end_entry);
            assert!(given_back, "{name}: a return noted after its thread's end");
        });
    }
}

#[gpui::test]
fn a_thread_that_waits_on_the_user_keeps_its_tabs(cx: &mut TestAppContext) {
    let run = run("handed-waits", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    run.said(&agent, Out::Said("Looking at the trains.".into()), cx);
    let handed_off = call(
        &run.agents,
        &agent,
        "hand_off",
        json!({ "tab": SEATS.0, "reason": "Sign in." }),
        cx,
    );
    let ask = json!({ "question": "Row 12 or row 14?", "answers": ["Row 12", "Row 14"] });
    let asked = call(&run.agents, &agent, "ask", ask, cx);
    cx.run_until_parked();
    returned_at_once(handed_off, SEATS.0);
    assert!(asked.try_recv().is_err());
    assert!(matches!(run.state(&agent, cx), State::Asking { .. }));
    assert!(run.browser.returned.borrow().is_empty());
    for tab in [TRAINS.0, SEATS.0] {
        assert!(is_handed(&run, &agent, tab, cx));
        assert_eq!(space_of(&run, tab), THREADS);
    }
    assert!(entries(&run, &agent, handed::GIVEN_BACK, cx).is_empty());
}

const FARES: (u64, &str, &str) = (14, "Fares", "https://www.example.com/fares");

fn reply(run: &Run, agent: &str, text: &str, tabs: &[u64], cx: &mut TestAppContext) {
    let reply = handed::Reply {
        text: text.to_string().into(),
        tabs: Picked::of_chips(USERS, tabs.to_vec()),
    };
    run.agents.update(cx, |agents, cx| {
        agents.task_action(agent, TaskAction::Reply(reply), cx);
    });
    cx.run_until_parked();
}

fn heard(run: &Run, ran: usize, line: usize) -> String {
    let input = super::kept::beside(&run.program, &format!("in.{ran}"));
    for _ in 0..500 {
        let sent = std::fs::read_to_string(&input).unwrap_or_default();
        if sent.lines().count() > line || (sent.lines().count() == line && sent.ends_with('\n')) {
            let said: Value = serde_json::from_str(sent.lines().nth(line - 1).unwrap()).unwrap();
            return said["message"]["content"].as_str().unwrap().to_string();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("run {ran} of the stand-in was given no message {line}");
}

fn replies(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
    run.agents.read_with(cx, |agents, _| {
        let messages = agents.task(agent).unwrap().messages.iter();
        (messages.filter(|message| message.who == crate::agents::task::Who::User))
            .map(|message| message.text.to_string())
            .collect()
    })
}

fn chips(
    run: &Run,
    agent: &str,
    cx: &mut TestAppContext,
) -> Vec<(usize, Vec<(u64, String, bool)>)> {
    run.agents.read_with(cx, |agents, cx| {
        let shown = agents.conversation(agent, cx).map(|talk| talk.chips);
        assert!(shown.is_none_or(|shown| shown == agents.message_chips(agent)));
        (agents.message_chips(agent).into_iter())
            .map(|(said, chips)| {
                let chips = chips.into_iter();
                let each = chips.map(|chip| (chip.tab, chip.title.to_string(), chip.handed));
                (said, each.collect())
            })
            .collect()
    })
}

fn line_of(tab: (u64, &str, &str)) -> String {
    format!("  {}  {}  {}", tab.0, tab.1, tab.2)
}

#[gpui::test]
fn a_reply_hands_the_tabs_picked_for_it(cx: &mut TestAppContext) {
    let run = run("handed-reply", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    reply(&run, &agent, " And these two ", &[TRAINS.0, SEATS.0], cx);
    assert_eq!(given(&run), [TRAINS.0, SEATS.0]);
    assert_eq!(run.state(&agent, cx), State::Working);
    assert_eq!(
        entries(&run, &agent, handed::HANDED, cx),
        ["example.com", "tickets.example"]
    );
    assert_eq!(
        heard(&run, 1, 2),
        format!(
            "And these two\n\nThe user added 2 of their tabs to your pages.\n{}\n{}",
            line_of(TRAINS),
            line_of(SEATS)
        )
    );
    assert_eq!(replies(&run, &agent, cx), ["And these two"]);
    let shown = vec![
        (TRAINS.0, TRAINS.1.to_string(), true),
        (SEATS.0, SEATS.1.to_string(), true),
    ];
    assert_eq!(chips(&run, &agent, cx), [(1, shown)]);
}

#[gpui::test]
fn a_tab_and_no_words_is_a_reply(cx: &mut TestAppContext) {
    let run = run("handed-reply-alone", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    let done = run.state(&agent, cx);
    run.browser.not_given.borrow_mut().insert(SEATS.0);
    reply(&run, &agent, "  ", &[], cx);
    reply(&run, &agent, "", &[SEATS.0, 77], cx);
    assert_eq!(run.state(&agent, cx), done);
    assert!(replies(&run, &agent, cx).is_empty());
    assert!(chips(&run, &agent, cx).is_empty());
    assert!(given(&run).is_empty());
    let resumed = run.agents.read_with(cx, |agents, _| {
        (agents.activity(&agent)).any(|entry| entry.action.as_ref() == "resumed")
    });
    assert!(!resumed, "a reply with nothing in it took the thread up");
    reply(&run, &agent, "", &[SEATS.0, TRAINS.0], cx);
    assert_eq!(given(&run), [TRAINS.0]);
    assert_eq!(
        heard(&run, 1, 2),
        format!(
            "The user added one of their tabs to your pages.\n{}",
            line_of(TRAINS)
        )
    );
    assert_eq!(replies(&run, &agent, cx), [""]);
    let shown = vec![
        (SEATS.0, SEATS.1.to_string(), false),
        (TRAINS.0, TRAINS.1.to_string(), true),
    ];
    assert_eq!(chips(&run, &agent, cx), [(1, shown)]);
}

#[gpui::test]
fn a_reply_without_a_chip_hands_nothing(cx: &mut TestAppContext) {
    let run = run("handed-reply-words", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    let words = format!("Use tab {} at {} too", TRAINS.0, TRAINS.2);
    reply(&run, &agent, &words, &[], cx);
    assert_eq!(heard(&run, 1, 2), words);
    assert!(given(&run).is_empty());
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert!(chips(&run, &agent, cx).is_empty());
    assert!(!listed(&run, &agent, cx).contains(TRAINS.2));
    run.finish(&agent, cx);
    (run.agents).update(cx, |agents, cx| agents.set_threads(false, cx));
    reply(&run, &agent, "And this", &[TRAINS.0], cx);
    assert!(given(&run).is_empty());
    assert_eq!(replies(&run, &agent, cx), [words]);
}

#[gpui::test]
fn private_questions_and_replies_cannot_share_a_tab_or_reach_the_task(cx: &mut TestAppContext) {
    let run = run("question-privacy", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    for ask in [
        json!({"question":"Choose a train", "context":"Enter your PIN"}),
        json!({"question":"Which?", "answers":["Use my SMS code","Skip"]}),
        json!({"question":"Which?", "answers":["１８４２３０"]}),
    ] {
        let denied = call(&run.agents, &agent, "ask", ask, cx)
            .try_recv()
            .unwrap();
        assert!(denied.error && denied.text.contains("hand_off"));
    }
    let asked = call(
        &run.agents,
        &agent,
        "ask",
        json!({"question":"Which train?"}),
        cx,
    );
    for private in [
        "184 230",
        "password: sample-only",
        "use 4111 1111 1111 1111 here",
    ] {
        reply(&run, &agent, private, &[TRAINS.0], cx);
        assert!(asked.try_recv().is_err());
        assert!(replies(&run, &agent, cx).is_empty());
        assert!(!is_handed(&run, &agent, TRAINS.0, cx));
        assert_eq!(space_of(&run, TRAINS.0), USERS);
    }
    reply(&run, &agent, "The 9:05", &[], cx);
    assert_eq!(
        asked.try_recv().unwrap().text,
        "The user answered: The 9:05"
    );
    assert_eq!(replies(&run, &agent, cx), ["The 9:05"]);
}

#[gpui::test]
fn a_reply_that_answers_a_question_hands_its_tabs(cx: &mut TestAppContext) {
    let run = run("handed-answer", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    let ask = || json!({ "question": "Which train?", "answers": ["The 9:05", "The 10:05"] });
    let asked = call(&run.agents, &agent, "ask", ask(), cx);
    reply(&run, &agent, "", &[77], cx);
    assert!(asked.try_recv().is_err(), "nothing answered the question");
    reply(&run, &agent, "The 9:05", &[TRAINS.0], cx);
    assert_eq!(
        asked.try_recv().expect("answered").text,
        format!(
            "The user answered: The 9:05\n\nThe user added one of their tabs to your pages.\n{}",
            line_of(TRAINS)
        )
    );
    assert!(is_handed(&run, &agent, TRAINS.0, cx));
    let asked = call(&run.agents, &agent, "ask", ask(), cx);
    reply(&run, &agent, "", &[SEATS.0], cx);
    assert_eq!(
        asked.try_recv().expect("answered").text,
        format!(
            "The user added one of their tabs to your pages.\n{}",
            line_of(SEATS)
        )
    );
    assert_eq!(replies(&run, &agent, cx), ["The 9:05", ""]);
    press_return(&run, &agent, SEATS.0, cx);
    let asked = call(&run.agents, &agent, "ask", ask(), cx);
    (run.agents).update(cx, |agents, cx| agents.set_threads(false, cx));
    reply(&run, &agent, "The 10:05", &[SEATS.0], cx);
    assert!(
        asked.try_recv().is_err(),
        "the thread ended with its switch"
    );
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert_eq!(given(&run), [TRAINS.0, SEATS.0]);
}

#[gpui::test]
fn a_new_run_from_its_words_says_how_many_tabs_and_not_which(cx: &mut TestAppContext) {
    let run = run("handed-again", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    run.said(&agent, Out::Gone(String::new()), cx);
    (run.agents).update(cx, |agents, _| {
        if let Some(record) = agents.tasks.kept.of_mut(&agent) {
            record.gone = true;
        }
    });
    reply(&run, &agent, "And then?", &[SEATS.0], cx);
    let (_, first) = run.ran(2);
    assert_eq!(
        first,
        format!(
            "{ASKED}\n\nThe user added one of their tabs to your pages.\n\n\
             You: Two seats at 9:05, car 4.\n\n\
             Me: And then?\n\nThe user added one of their tabs to your pages.\n{}\n\n\
             Go on from here.",
            line_of(SEATS)
        )
    );
    assert!(
        !first.contains(TRAINS.2) && !first.contains(TRAINS.1),
        "{first}"
    );
}

#[test]
fn a_reply_is_recorded_as_its_words_and_how_many_tabs() {
    let plain = TaskAction::Reply("And for Sunday?".into());
    assert_eq!(format!("{plain:?}"), r#"Reply("And for Sunday?")"#);
    let with = TaskAction::Reply(handed::Reply {
        text: "And these".into(),
        tabs: Picked::of_chips(USERS, vec![TRAINS.0, SEATS.0]),
    });
    assert_eq!(format!("{with:?}"), r#"Reply("And these" with Picked(2))"#);
}

fn held(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<(String, Vec<u64>)> {
    run.agents.read_with(cx, |agents, _| {
        (agents.held_replies(agent).into_iter())
            .map(|(_, reply)| (reply.text.to_string(), reply.tabs.tabs().to_vec()))
            .collect()
    })
}

fn waiting(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<Waiting> {
    (run.agents).read_with(cx, |agents, _| {
        let held = agents.held_replies(agent).into_iter();
        held.map(|(which, _)| which).collect()
    })
}

#[gpui::test]
fn a_reply_with_a_tab_waits_for_the_turn_under_way_to_end(cx: &mut TestAppContext) {
    let run = run("handed-held", cx);
    (run.browser.tabs.borrow_mut()).push((FARES.0, USERS, FARES.1, FARES.2));
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    reply(&run, &agent, "And this", &[TRAINS.0], cx);
    reply(&run, &agent, "And then?", &[], cx);
    reply(&run, &agent, "", &[SEATS.0], cx);
    reply(&run, &agent, "Fares too", &[FARES.0], cx);
    let waits = [
        ("And this".to_string(), vec![TRAINS.0]),
        ("And then?".to_string(), vec![]),
        (String::new(), vec![SEATS.0]),
        ("Fares too".to_string(), vec![FARES.0]),
    ];
    assert_eq!(held(&run, &agent, cx), waits);
    assert!(given(&run).is_empty());
    assert!(replies(&run, &agent, cx).is_empty());
    assert!(entries(&run, &agent, handed::HANDED, cx).is_empty());
    for tab in [TRAINS.0, SEATS.0, FARES.0] {
        assert_eq!(space_of(&run, tab), USERS);
    }
    run.browser.not_given.borrow_mut().insert(SEATS.0);
    (run.browser.tabs.borrow_mut()).retain(|tab| tab.0 != FARES.0);
    run.said(&agent, Out::Said("Two seats at 9:05, car 4.".into()), cx);
    run.said(&agent, Out::Ended(None), cx);
    cx.run_until_parked();
    assert_eq!(run.state(&agent, cx), State::Working);
    assert!(held(&run, &agent, cx).is_empty());
    assert_eq!(given(&run), [TRAINS.0]);
    assert_eq!(
        heard(&run, 1, 2),
        format!(
            "And this\n\nThe user added one of their tabs to your pages.\n{}",
            line_of(TRAINS)
        )
    );
    assert_eq!(heard(&run, 1, 3), "And then?");
    assert_eq!(heard(&run, 1, 4), "Fares too");
    assert_eq!(
        replies(&run, &agent, cx),
        ["And this", "And then?", "Fares too"]
    );
    let shown = [
        (1, vec![(TRAINS.0, TRAINS.1.to_string(), true)]),
        (3, vec![(FARES.0, FARES.1.to_string(), false)]),
    ];
    assert_eq!(chips(&run, &agent, cx), shown);
    assert!(
        run.agents
            .update(cx, |agents, _| agents.take_unsent(&agent).is_empty())
    );
    run.finish(&agent, cx);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
}

#[gpui::test]
fn a_reply_to_a_thread_that_waits_in_a_hand_off_hands_its_tabs(cx: &mut TestAppContext) {
    let run = run("handed-in-hand-off", cx);
    (run.browser.tabs.borrow_mut()).push((FARES.0, USERS, FARES.1, FARES.2));
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    let own = opens_its_own(&run, &agent, cx);
    let step = json!({ "tab": own, "reason": "Sign in." });
    let handed_off = call(&run.agents, &agent, "hand_off", step, cx);
    cx.run_until_parked();
    returned_at_once(handed_off, own);

    reply(&run, &agent, "It's this one", &[TRAINS.0], cx);
    assert!(held(&run, &agent, cx).is_empty());
    assert_eq!(given(&run), [TRAINS.0]);
    assert!(is_handed(&run, &agent, TRAINS.0, cx));
    assert_eq!(
        heard(&run, 1, 2),
        format!("The user handed tab {own} back. Take a snapshot to see where it is now.")
    );
    assert_eq!(
        heard(&run, 1, 3),
        format!(
            "It's this one\n\nThe user added one of their tabs to your pages.\n{}",
            line_of(TRAINS)
        )
    );
    assert_eq!(run.state(&agent, cx), State::Working);

    reply(&run, &agent, "And this", &[SEATS.0], cx);
    assert_eq!(
        held(&run, &agent, cx),
        [("And this".to_string(), vec![SEATS.0])]
    );
    let step = json!({ "tab": own, "reason": "The code." });
    let handed_off = call(&run.agents, &agent, "hand_off", step, cx);
    cx.run_until_parked();
    returned_at_once(handed_off, own);
    reply(&run, &agent, "Fares too", &[FARES.0], cx);
    assert_eq!(held(&run, &agent, cx).len(), 2);
    assert_eq!(given(&run), [TRAINS.0]);
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert_eq!(space_of(&run, FARES.0), USERS);
}

#[gpui::test]
fn a_reply_held_at_a_stop_is_never_given(cx: &mut TestAppContext) {
    use crate::agents::runner::Failure;
    type End = fn(&Run, &str, &mut TestAppContext);
    let ends: [(&str, End); 3] = [
        ("stop", |run, agent, cx| {
            run.agents.update(cx, |agents, cx| {
                agents.task_action(agent, TaskAction::Stop, cx);
            })
        }),
        ("failure", |run, agent, cx| {
            let failure = Failure::Other("It broke.".into());
            run.said(agent, Out::Ended(Some(failure)), cx)
        }),
        ("finish", |run, agent, cx| {
            let done = call(
                &run.agents,
                agent,
                "finish",
                json!({ "result": "Booked." }),
                cx,
            );
            cx.run_until_parked();
            assert!(!done.try_recv().expect("answered").error);
            run.said(agent, Out::Ended(None), cx);
        }),
    ];
    for (name, end) in ends {
        let run = run(&format!("handed-held-{name}"), cx);
        let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
        run.ran(1);
        reply(&run, &agent, "And this", &[TRAINS.0], cx);
        reply(&run, &agent, "And then?", &[], cx);
        end(&run, &agent, cx);
        cx.run_until_parked();
        assert_ne!(run.state(&agent, cx), State::Working, "{name}");
        assert!(given(&run).is_empty(), "{name}");
        assert_eq!(space_of(&run, TRAINS.0), USERS, "{name}");
        assert!(replies(&run, &agent, cx).is_empty(), "{name}");
        assert!(chips(&run, &agent, cx).is_empty(), "{name}");
        assert!(held(&run, &agent, cx).is_empty(), "{name}");
        for action in [handed::HANDED, handed::GIVEN_BACK, handed::TAKEN_BACK] {
            assert!(entries(&run, &agent, action, cx).is_empty(), "{name}");
        }
        let unsent = |cx: &mut TestAppContext| -> Vec<(String, Vec<u64>)> {
            run.agents.update(cx, |agents, _| {
                (agents.take_unsent(&agent).into_iter())
                    .map(|reply| (reply.text.to_string(), reply.tabs.tabs().to_vec()))
                    .collect()
            })
        };
        let back = [
            ("And this".to_string(), vec![TRAINS.0]),
            ("And then?".to_string(), vec![]),
        ];
        assert_eq!(unsent(cx), back, "{name}");
        assert!(unsent(cx).is_empty(), "{name}: handed back twice");
        run.said(&agent, Out::Ended(None), cx);
        cx.run_until_parked();
        assert!(given(&run).is_empty(), "{name}");
        assert!(replies(&run, &agent, cx).is_empty(), "{name}");
    }
}

fn came_back(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<u64> {
    run.agents
        .read_with(cx, |agents, cx| agents.came_back(agent, USERS, cx))
}

#[gpui::test]
fn the_tabs_that_came_back_are_picked_for_the_next_reply(cx: &mut TestAppContext) {
    let run = run("handed-came-back", cx);
    (run.browser.tabs.borrow_mut()).push((FARES.0, USERS, FARES.1, FARES.2));
    (run.browser.tabs.borrow_mut()).push((15, USERS, "Maps", "https://maps.example/lisbon"));
    let picked = [TRAINS.0, SEATS.0, FARES.0, 15];
    let agent = send(&run, ASKED, USERS, &picked, cx).expect("started");
    run.ran(1);
    assert!(came_back(&run, &agent, cx).is_empty());
    press_return(&run, &agent, 15, cx);
    run.finish(&agent, cx);
    assert_eq!(came_back(&run, &agent, cx), [TRAINS.0, SEATS.0, FARES.0]);
    let elsewhere = run
        .agents
        .read_with(cx, |agents, cx| agents.came_back(&agent, 2, cx));
    assert!(elsewhere.is_empty());
    for tab in run.browser.tabs.borrow_mut().iter_mut() {
        if tab.0 == SEATS.0 {
            tab.3 = "https://other.example/seats";
        }
    }
    (run.browser.tabs.borrow_mut()).retain(|tab| tab.0 != FARES.0);
    assert_eq!(came_back(&run, &agent, cx), [TRAINS.0]);
    for tab in run.browser.tabs.borrow_mut().iter_mut() {
        if tab.0 == SEATS.0 {
            tab.3 = "https://tickets.example/later";
        }
    }
    assert_eq!(came_back(&run, &agent, cx), [TRAINS.0, SEATS.0]);
    reply(&run, &agent, "And then?", &[TRAINS.0], cx);
    assert!(came_back(&run, &agent, cx).is_empty());
    run.finish(&agent, cx);
    assert_eq!(came_back(&run, &agent, cx), [TRAINS.0]);
    (run.agents).update(cx, |agents, cx| agents.dismiss_task(&agent, cx));
    assert_eq!(came_back(&run, &agent, cx), [TRAINS.0]);
    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
    assert!(came_back(&run, &agent, cx).is_empty());
}

#[gpui::test]
fn nothing_kept_has_a_handed_tabs_title_or_address(cx: &mut TestAppContext) {
    let run = run("handed-kept", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    run.ran(1);
    run.finish(&agent, cx);
    reply(&run, &agent, "And then?", &[TRAINS.0, SEATS.0], cx);
    press_return(&run, &agent, SEATS.0, cx);
    _ = answered(&run, &agent, "close_tab", TRAINS.0, cx);
    run.finish(&agent, cx);
    let ended = (run.agents).update(cx, |agents, cx| agents.take_ended(cx));
    let [(_, record)] = ended.as_slice() else {
        panic!("{} records of one thread", ended.len());
    };
    let noted = |action: &str| {
        let steps = record.steps.iter();
        let sites = steps.filter(|step| step.action == action);
        sites.map(|step| step.site.clone()).collect::<Vec<_>>()
    };
    assert_eq!(
        noted(handed::HANDED),
        ["example.com", "example.com", "tickets.example"]
    );
    assert_eq!(noted(handed::TAKEN_BACK), ["tickets.example"]);
    assert_eq!(noted(handed::GIVEN_BACK), ["example.com"]);
    assert_eq!(noted(handed::ARCHIVED), ["example.com"]);
    (run.agents).update(cx, |agents, cx| agents.end_tasks(true, cx));
    cx.run_until_parked();
    let files = run.files();
    assert!(
        (files.iter()).any(|(path, _)| path.ends_with("index.json")),
        "no kept list"
    );
    let kept = files.into_iter().map(|(path, text)| {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        (name, text)
    });
    for (name, text) in kept.chain([("its record".to_string(), format!("{record:?}"))]) {
        for of_the_tab in [TRAINS.1, SEATS.1, "/trains", "/seats"] {
            assert!(!text.contains(of_the_tab), "{name} keeps {of_the_tab}");
        }
    }
}

fn kept_log(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<Record> {
    cx.run_until_parked();
    let card = (run.agents).read_with(cx, |agents, _| {
        let kept = agents.tasks.kept.of(agent).expect("nothing kept");
        kept.card.clone()
    });
    cards::read_log(&run.profile.join(cards::FOLDER), &card).expect("a log")
}

const PAYS: &str = "Pay for both seats";

fn acts(run: &Run, agent: &str, tool: &str, tab: u64, cx: &mut TestAppContext) {
    let asked = run.browser.pages.borrow().len();
    let arguments = match tool {
        "snapshot" => json!({ "tab": tab }),
        _ => json!({ "tab": tab, "ref": "e1", "key": "Tab" }),
    };
    _ = call(&run.agents, agent, tool, arguments, cx);
    cx.run_until_parked();
    let Some(request) =
        (run.browser.pages.borrow().get(asked..)).and_then(|new| new.last().map(|page| page.1))
    else {
        return;
    };
    let tree = json!({ "nodes": [
        { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Fares" },
          "childIds": ["2"] },
        { "nodeId": "2", "role": { "value": "button" }, "name": { "value": PAYS },
          "backendDOMNodeId": 31 },
    ]});
    (run.agents).update(cx, |agents, cx| {
        agents.page_done(request, tree.to_string(), None, cx)
    });
    cx.run_until_parked();
}

fn pages(log: &[Record]) -> Vec<&str> {
    let pages = log.iter().filter_map(|record| match record {
        Record::Page(page) => Some(page.as_str()),
        _ => None,
    });
    pages.collect()
}

#[gpui::test]
fn a_handed_tab_gone_before_the_end_is_kept_by_its_site_alone(cx: &mut TestAppContext) {
    let run = run("handed-log-gone", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0, SEATS.0], cx).expect("started");
    run.ran(1);
    for tool in ["snapshot", "click"] {
        acts(&run, &agent, tool, TRAINS.0, cx);
        acts(&run, &agent, tool, SEATS.0, cx);
    }
    acts(&run, &agent, "press_key", SEATS.0, cx);
    press_return(&run, &agent, SEATS.0, cx);
    _ = answered(&run, &agent, "close_tab", TRAINS.0, cx);
    for tab in [TRAINS.0, SEATS.0] {
        let held = (run.agents).read_with(cx, |agents, _| agents.is_handed(&agent, tab));
        assert!(!held, "{tab} is still the thread's");
    }
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx);
    let pages = pages(&log);
    for site in ["example.com", "tickets.example"] {
        assert!(pages.contains(&site), "{site} of {pages:?}");
    }
    for page in pages {
        assert!(!page.contains(' ') && !page.contains('/'), "{page}");
    }
    let mut steps = 0;
    for record in &log {
        if let Record::Step { words, came, .. } = record {
            assert!(!words.contains("example"), "{words}");
            assert!(came.is_empty(), "{came}");
            steps += 1;
        }
    }
    assert!(
        steps >= 4,
        "{steps} steps of looks, clicks, a key and a close"
    );
    for (path, text) in run.files() {
        for of_the_tab in [TRAINS.1, SEATS.1, "/trains", "/seats", PAYS] {
            assert!(!text.contains(of_the_tab), "{}", path.display());
        }
    }
}

const ASKED_ON: (&str, &str) = ("Morning headlines", "https://news.example/today");

fn asks_on(run: &Run, tabs: &[u64], cx: &mut TestAppContext) -> String {
    let page = AskedOn {
        title: ASKED_ON.0.into(),
        url: ASKED_ON.1.into(),
    };
    let start = Start {
        tier: crate::agents::tier::Tier::Look,
        tabs: Picked::of_chips(USERS, tabs.to_vec()),
        ..Start::default()
    };
    let started = (run.agents).update(cx, |agents, cx| {
        agents.start_task(Cli::Claude, ASKED, Some(page), USERS, start, cx)
    });
    cx.run_until_parked();
    run.ran(1);
    started.expect("started")
}

fn stopped_doing(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
    (run.agents).read_with(cx, |agents, cx| {
        let talk = agents.conversation(agent, cx).expect("its conversation");
        let lines = talk.lines.iter().filter_map(|line| match line {
            Line::Ilo(line) => match &line.kind {
                IloKind::Stopped { doing, .. } => Some(doing.to_string()),
                _ => None,
            },
            _ => None,
        });
        lines.collect()
    })
}

fn chips_and_ilo(log: &[Record]) -> (Vec<&str>, Vec<&str>) {
    let chips = log.iter().filter_map(|record| match record {
        Record::Chip(chip) => Some(chip.as_str()),
        _ => None,
    });
    let ilo = log.iter().filter_map(|record| match record {
        Record::Ilo(words) => Some(words.as_str()),
        _ => None,
    });
    (chips.collect(), ilo.collect())
}

#[gpui::test]
fn the_page_asked_on_is_kept_by_its_site_in_a_thread_handed_a_tab(cx: &mut TestAppContext) {
    let run = run("handed-log-asked", cx);
    let agent = asks_on(&run, &[TRAINS.0], cx);
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx);
    let (chips, _) = chips_and_ilo(&log);
    assert_eq!(chips, ["news.example"]);
    for (path, text) in run.files() {
        for of_a_page in [ASKED_ON.0, "/today", TRAINS.1, "/trains"] {
            assert!(!text.contains(of_a_page), "{}", path.display());
        }
    }
}

#[gpui::test]
fn a_step_stopped_on_a_handed_tab_is_kept_without_the_pages_words(cx: &mut TestAppContext) {
    let run = run("handed-log-stopped", cx);
    let agent = asks_on(&run, &[TRAINS.0], cx);
    acts(&run, &agent, "snapshot", TRAINS.0, cx);
    acts(&run, &agent, "click", TRAINS.0, cx);
    let doing = stopped_doing(&run, &agent, cx);
    assert!(
        matches!(doing.as_slice(), [doing] if doing.contains(PAYS)),
        "{doing:?}"
    );
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx);
    let (_, ilo) = chips_and_ilo(&log);
    assert_eq!(ilo.len(), 1, "{ilo:?}");
    for (path, text) in run.files() {
        for of_the_page in [PAYS, TRAINS.1, "/trains"] {
            assert!(!text.contains(of_the_page), "{}", path.display());
        }
    }
}

#[gpui::test]
fn a_thread_never_handed_a_tab_keeps_its_chip_and_its_stopped_line(cx: &mut TestAppContext) {
    let run = run("handed-log-never", cx);
    let agent = asks_on(&run, &[], cx);
    let url = json!({ "url": "https://www.example.com/timetable" });
    _ = call(&run.agents, &agent, "open_tab", url, cx);
    cx.run_until_parked();
    let own = (run.agents).read_with(cx, |agents, _| {
        let space = agents.task(&agent).unwrap().space;
        let tabs = run.browser.tabs.borrow();
        let tab = tabs.iter().rev().find(|tab| tab.1 == space);
        tab.expect("its page").0
    });
    acts(&run, &agent, "snapshot", own, cx);
    acts(&run, &agent, "click", own, cx);
    let doing = stopped_doing(&run, &agent, cx);
    assert!(
        matches!(doing.as_slice(), [doing] if doing.contains(PAYS)),
        "{doing:?}"
    );
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx);
    let (chips, ilo) = chips_and_ilo(&log);
    assert_eq!(chips, [ASKED_ON.0]);
    assert!(
        matches!(ilo.as_slice(), [ilo] if ilo.contains(&doing[0])),
        "{ilo:?}"
    );
}

#[gpui::test]
fn a_threads_own_page_keeps_its_title_beside_a_handed_tab(cx: &mut TestAppContext) {
    let run = run("handed-log-own", cx);
    let agent = send(&run, ASKED, USERS, &[SEATS.0], cx).expect("started");
    run.ran(1);
    acts(&run, &agent, "snapshot", SEATS.0, cx);
    let url = json!({ "url": "https://www.example.com/timetable" });
    _ = call(&run.agents, &agent, "open_tab", url, cx);
    cx.run_until_parked();
    let (own, title) = (run.agents).read_with(cx, |agents, cx| {
        let space = agents.task(&agent).unwrap().space;
        let tabs = run.browser.tabs.borrow();
        let tab = tabs
            .iter()
            .rev()
            .find(|tab| tab.1 == space && tab.0 != SEATS.0);
        let tab = tab.expect("its page").0;
        (tab, agents.browser.tab(tab, cx).title)
    });
    assert!(!title.is_empty());
    acts(&run, &agent, "press_key", own, cx);
    run.finish(&agent, cx);
    let log = kept_log(&run, &agent, cx);
    let pages = pages(&log);
    assert!(pages.contains(&title.as_ref()), "{title} of {pages:?}");
    assert!(pages.contains(&"tickets.example"), "{pages:?}");
    assert!(!pages.contains(&SEATS.1), "{pages:?}");
}

#[gpui::test]
fn the_composer_offers_only_a_tab_that_fits(cx: &mut TestAppContext) {
    let run = run("handed-fits", cx);
    const ELSEWHERE: u64 = 3;
    const PRIVATE: u64 = 5;
    const OTHER_PROFILE: u64 = 7;
    run.browser.tabs.borrow_mut().extend([
        (13, ELSEWHERE, "Notes", "https://notes.example/"),
        (15, PRIVATE, "Bank", "https://bank.example/"),
        (16, USERS, "Settings", "chrome://settings/"),
        (17, OTHER_PROFILE, "Work mail", "https://mail.example/"),
        (18, USERS, "Upload", "https://files.example/"),
        (19, USERS, "Call", "https://call.example/"),
    ]);
    run.browser.private.borrow_mut().push(PRIVATE);
    (run.browser.profiles.borrow_mut()).push((OTHER_PROFILE, "Profile 2"));
    run.browser.not_given.borrow_mut().insert(18);
    run.browser.ungivable.borrow_mut().insert(19);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    let fits = |agent: Option<&str>, space: u64, tab: u64, cx: &mut TestAppContext| {
        run.agents
            .read_with(cx, |agents, cx| agents.still_fits(agent, tab, space, cx))
    };
    for (space, tab) in [
        (USERS, 13),
        (USERS, 20),
        (2, 20),
        (USERS, 99),
        (PRIVATE, 15),
        (USERS, 16),
        (USERS, 19),
    ] {
        assert!(!fits(None, space, tab, cx), "tab {tab} from {space}");
        assert!(
            !fits(Some(&agent), space, tab, cx),
            "tab {tab} from {space}"
        );
    }
    assert!(fits(None, OTHER_PROFILE, 17, cx));
    assert!(!fits(Some(&agent), OTHER_PROFILE, 17, cx));
    for tab in [TRAINS.0, 18] {
        assert!(fits(None, USERS, tab, cx));
        assert!(fits(Some(&agent), USERS, tab, cx));
    }
    assert!(given(&run).is_empty());
    assert!(run.browser.reads.borrow().is_empty());
    run.finish(&agent, cx);
    reply(&run, &agent, "", &[TRAINS.0], cx);
    assert!(!fits(None, USERS, TRAINS.0, cx));
    assert!(!fits(Some(&agent), USERS, TRAINS.0, cx));
    press_return(&run, &agent, TRAINS.0, cx);
    assert!(fits(Some(&agent), USERS, TRAINS.0, cx));
    (run.agents).update(cx, |agents, cx| agents.set_threads(false, cx));
    assert!(!fits(None, USERS, TRAINS.0, cx));
    assert!(!fits(Some(&agent), USERS, TRAINS.0, cx));
}

#[gpui::test]
fn an_off_limits_site_is_never_offered_or_handed(cx: &mut TestAppContext) {
    let run = run("handed-off-limits", cx);
    (run.agents).update(cx, |agents, cx| {
        agents.fence("Default", "tickets.example", cx)
    });
    let among = |agent: Option<&str>, cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| {
            agents.fits_among(agent, USERS, &[TRAINS.0, SEATS.0], cx)
        })
    };
    assert_eq!(among(None, cx), [TRAINS.0]);
    let agent = send(&run, ASKED, USERS, &[SEATS.0], cx).expect("started on its words");
    run.ran(1);
    assert!(given(&run).is_empty());
    assert_eq!(space_of(&run, SEATS.0), USERS);
    assert_eq!(among(Some(&agent), cx), [TRAINS.0]);
    (run.agents).update(cx, |agents, cx| {
        agents.unfence("Default", "tickets.example", cx)
    });
    assert_eq!(among(Some(&agent), cx), [TRAINS.0, SEATS.0]);
}

#[gpui::test]
fn a_picked_tab_the_core_wont_give_now_is_not_handed(cx: &mut TestAppContext) {
    let run = run("handed-ungivable", cx);
    const CALL: u64 = 19;
    (run.browser.tabs.borrow_mut()).push((CALL, USERS, "Call", "https://call.example/"));
    let offered = |cx: &mut TestAppContext| {
        (run.agents).read_with(cx, |agents, cx| {
            agents.fits_among(None, USERS, &[SEATS.0, CALL, TRAINS.0], cx)
        })
    };
    assert_eq!(offered(cx), [SEATS.0, CALL, TRAINS.0]);
    run.browser.ungivable.borrow_mut().insert(CALL);
    assert_eq!(offered(cx), [SEATS.0, TRAINS.0]);
    send(&run, ASKED, USERS, &[SEATS.0, CALL, TRAINS.0], cx).expect("started");
    assert_eq!(given(&run), [SEATS.0, TRAINS.0]);
}

#[gpui::test]
fn the_menu_of_tabs_is_answered_once_for_them_all(cx: &mut TestAppContext) {
    let run = run("handed-fits-among", cx);
    const PRIVATE: u64 = 5;
    const OTHER_PROFILE: u64 = 7;
    run.browser.tabs.borrow_mut().extend([
        (13, 3, "Notes", "https://notes.example/"),
        (15, PRIVATE, "Bank", "https://bank.example/"),
        (16, USERS, "Settings", "chrome://settings/"),
        (17, OTHER_PROFILE, "Work mail", "https://mail.example/"),
        (18, USERS, "Upload", "https://files.example/"),
    ]);
    run.browser.private.borrow_mut().push(PRIVATE);
    (run.browser.profiles.borrow_mut()).push((OTHER_PROFILE, "Profile 2"));
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    let all = [18, 13, 99, TRAINS.0, 16, 15, SEATS.0, 17, 20];
    let among = |agent: Option<&str>, space: u64, cx: &mut TestAppContext| {
        run.agents
            .read_with(cx, |agents, cx| agents.fits_among(agent, space, &all, cx))
    };
    let each = |agent: Option<&str>, space: u64, cx: &mut TestAppContext| {
        run.agents.read_with(cx, |agents, cx| {
            let fits = |tab: &u64| agents.still_fits(agent, *tab, space, cx);
            all.iter().copied().filter(fits).collect::<Vec<_>>()
        })
    };
    assert_eq!(among(None, USERS, cx), [18, TRAINS.0, SEATS.0]);
    assert_eq!(among(Some(&agent), USERS, cx), [18, TRAINS.0, SEATS.0]);
    assert_eq!(among(None, OTHER_PROFILE, cx), [17]);
    for space in [USERS, 3, PRIVATE, OTHER_PROFILE, 2] {
        for agent in [None, Some(agent.as_str()), Some("claude-code")] {
            assert_eq!(
                among(agent, space, cx),
                each(agent, space, cx),
                "{agent:?} from {space}"
            );
        }
    }
    let asked = |cx: &mut TestAppContext, read: &dyn Fn(&mut TestAppContext)| {
        run.browser.space_asks.set(0);
        read(cx);
        run.browser.space_asks.get()
    };
    let once = asked(cx, &|cx| _ = among(Some(&agent), USERS, cx));
    assert_eq!(once, asked(cx, &|cx| _ = among(Some(&agent), USERS, cx)));
    assert_eq!(asked(cx, &|cx| _ = each(Some(&agent), USERS, cx)), 9 * once);
    assert!(once > 0);
    assert!(given(&run).is_empty());
    assert!(run.browser.reads.borrow().is_empty());
    (run.agents).update(cx, |agents, cx| agents.set_threads(false, cx));
    assert!(among(None, USERS, cx).is_empty());
    assert!(among(Some(&agent), USERS, cx).is_empty());
}

fn unhold(run: &Run, agent: &str, which: Waiting, cx: &mut TestAppContext) {
    run.agents.update(cx, |agents, cx| {
        agents.task_action(agent, TaskAction::Unhold(which), cx);
    });
    cx.run_until_parked();
}

fn unsent(run: &Run, agent: &str, cx: &mut TestAppContext) -> Vec<(String, Vec<u64>)> {
    run.agents.update(cx, |agents, _| {
        (agents.take_unsent(agent).into_iter())
            .map(|reply| (reply.text.to_string(), reply.tabs.tabs().to_vec()))
            .collect()
    })
}

fn logged(run: &Run, agent: &str, cx: &mut TestAppContext) -> usize {
    (run.agents).read_with(cx, |agents, _| agents.activity(agent).count())
}

#[gpui::test]
fn a_reply_that_waits_is_taken_back_by_its_own_press(cx: &mut TestAppContext) {
    let run = run("handed-unhold", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    reply(&run, &agent, "And this", &[TRAINS.0], cx);
    reply(&run, &agent, "And then?", &[], cx);
    reply(&run, &agent, "Seats too", &[SEATS.0], cx);
    let logged = logged(&run, &agent, cx);
    let names = waiting(&run, &agent, cx);
    assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
    assert_eq!(
        format!("{:?}", TaskAction::Unhold(names[0])),
        format!("{:?}", TaskAction::Unhold(names[2])),
        "which one shows"
    );

    unhold(&run, &agent, names[0], cx);
    let waits = [
        ("And then?".to_string(), vec![]),
        ("Seats too".to_string(), vec![SEATS.0]),
    ];
    assert_eq!(held(&run, &agent, cx), waits);
    assert_eq!(
        unsent(&run, &agent, cx),
        [("And this".to_string(), vec![TRAINS.0])]
    );
    assert!(unsent(&run, &agent, cx).is_empty(), "handed back once");
    unhold(&run, &agent, names[0], cx);
    assert_eq!(held(&run, &agent, cx), waits);
    assert!(unsent(&run, &agent, cx).is_empty());
    assert_eq!(waiting(&run, &agent, cx), names[1..]);
    assert_eq!(run.state(&agent, cx), State::Working);
    assert!(given(&run).is_empty());
    assert!(replies(&run, &agent, cx).is_empty());
    assert_eq!(
        self::logged(&run, &agent, cx),
        logged,
        "the press entered the log"
    );

    run.said(&agent, Out::Said("Two seats at 9:05, car 4.".into()), cx);
    run.said(&agent, Out::Ended(None), cx);
    cx.run_until_parked();
    assert_eq!(given(&run), [SEATS.0]);
    assert_eq!(heard(&run, 1, 2), "And then?");
    assert_eq!(replies(&run, &agent, cx), ["And then?", "Seats too"]);
    assert_eq!(space_of(&run, TRAINS.0), USERS);
    assert!(!is_handed(&run, &agent, TRAINS.0, cx));
    reply(&run, &agent, "Car 5 then", &[TRAINS.0], cx);
    let later = waiting(&run, &agent, cx);
    assert_eq!(later.len(), 1);
    assert!(!names.contains(&later[0]));
    for name in names {
        unhold(&run, &agent, name, cx);
    }
    assert_eq!(waiting(&run, &agent, cx), later);
    assert!(unsent(&run, &agent, cx).is_empty());
    unhold(&run, &agent, later[0], cx);
    assert_eq!(unsent(&run, &agent, cx).len(), 1);
    assert_eq!(replies(&run, &agent, cx), ["And then?", "Seats too"]);
    run.finish(&agent, cx);
}

#[gpui::test]
fn after_a_stop_no_reply_is_taken_back_twice(cx: &mut TestAppContext) {
    let run = run("handed-unhold-stopped", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    reply(&run, &agent, "And this", &[TRAINS.0], cx);
    reply(&run, &agent, "And then?", &[], cx);
    let names = waiting(&run, &agent, cx);
    assert_eq!(names.len(), 2);
    run.agents.update(cx, |agents, cx| {
        agents.task_action(&agent, TaskAction::Stop, cx);
    });
    cx.run_until_parked();
    for name in names {
        unhold(&run, &agent, name, cx);
    }
    assert!(held(&run, &agent, cx).is_empty());
    assert_eq!(
        unsent(&run, &agent, cx),
        [
            ("And this".to_string(), vec![TRAINS.0]),
            ("And then?".to_string(), vec![]),
        ]
    );
    assert!(given(&run).is_empty());
    assert!(replies(&run, &agent, cx).is_empty());
}

#[gpui::test]
fn no_tool_or_typed_text_takes_a_waiting_reply_back(cx: &mut TestAppContext) {
    let run = run("handed-unhold-walk", cx);
    let agent = send(&run, ASKED, USERS, &[], cx).expect("started");
    run.ran(1);
    reply(&run, &agent, "And this", &[TRAINS.0], cx);
    reply(&run, &agent, "Unhold(0)", &[], cx);
    let waits = [
        ("And this".to_string(), vec![TRAINS.0]),
        ("Unhold(0)".to_string(), vec![]),
    ];
    assert_eq!(held(&run, &agent, cx), waits);
    let arguments = json!({
        "tab": TRAINS.0,
        "tabs": [TRAINS.0],
        "at": 0,
        "index": 0,
        "id": 0,
        "which": 0,
        "waiting": 0,
        "reply": 0,
        "unhold": 0,
        "url": "https://own.example/page",
        "ref": "e1",
        "text": "Unhold(0)",
        "key": "Enter",
        "option": "x",
        "title": "Named",
        "reason": "To carry on.",
        "question": "Which?",
        "method": "GET",
        "steps": [{ "tool": "click", "tab": TRAINS.0, "ref": "e1" }],
    });
    for who in [agent.as_str(), "claude-code"] {
        let names = tools::names(who).into_iter();
        for tool in names.filter(|name| !matches!(name.as_str(), "finish" | "done")) {
            _ = call(&run.agents, who, &tool, arguments.clone(), cx);
            cx.run_until_parked();
            assert_eq!(held(&run, &agent, cx), waits, "{who}'s {tool}");
        }
    }
    assert!(unsent(&run, &agent, cx).is_empty());
    assert!(given(&run).is_empty());
}

#[gpui::test]
fn no_tool_gives_returns_or_tells_of_a_tab_of_the_users(cx: &mut TestAppContext) {
    let run = run("handed-walk", cx);
    let agent = send(&run, ASKED, USERS, &[TRAINS.0], cx).expect("started");
    run.ran(1);
    let arguments = json!({
        "tab": SEATS.0,
        "tabs": [SEATS.0, TRAINS.0],
        "split": SEATS.0,
        "url": "https://own.example/page",
        "ref": "e1",
        "text": "x",
        "key": "Enter",
        "option": "x",
        "title": "Named",
        "reason": "To carry on.",
        "question": "Which?",
        "result": "Booked.",
        "method": "GET",
        "steps": [{ "tool": "click", "tab": SEATS.0, "ref": "e1" }],
    });
    for who in [agent.as_str(), "claude-code"] {
        let mut names = tools::names(who);
        assert!(names.len() > 10, "{who} has its tools");
        names.sort_by_key(|name| matches!(name.as_str(), "finish" | "done"));
        for tool in names {
            let answer = call(&run.agents, who, &tool, arguments.clone(), cx);
            cx.run_until_parked();
            let tells = tools::YOUR_TABS.contains(&tool.as_str());
            if let Some(answer) = answer.try_recv().ok().filter(|_| !tells) {
                for of_the_tab in [SEATS.1, "tickets.example", "/seats"] {
                    assert!(
                        !answer.text.contains(of_the_tab),
                        "{who}'s {tool} says {of_the_tab}"
                    );
                }
            }
            assert_eq!(given(&run), [TRAINS.0], "{who}'s {tool} gave a tab");
            assert_eq!(space_of(&run, SEATS.0), USERS, "{who}'s {tool}");
            assert!(!is_handed(&run, &agent, SEATS.0, cx), "{who}'s {tool}");
            for whose in [agent.as_str(), "claude-code"] {
                assert!(
                    entries(&run, whose, handed::TAKEN_BACK, cx).is_empty(),
                    "{who}'s {tool} returned a tab as the user"
                );
                assert_eq!(
                    entries(&run, whose, handed::HANDED, cx).len(),
                    usize::from(whose == agent),
                    "{who}'s {tool} entered a give"
                );
            }
        }
    }
}

#[gpui::test]
fn a_handed_tab_is_under_its_threads_level(cx: &mut TestAppContext) {
    use crate::agents::tier::Tier;
    let run = run("handed-look", cx);
    let start = Start {
        tier: Tier::Look,
        tabs: Picked::of_chips(USERS, vec![TRAINS.0]),
        ..Start::default()
    };
    let agent = send_with(&run, ASKED, start, cx).expect("started");
    run.ran(1);
    let click = answered(&run, &agent, "click", TRAINS.0, cx);
    assert!(click.error, "{}", click.text);
    let read = call(
        &run.agents,
        &agent,
        "read_page",
        json!({ "tab": TRAINS.0 }),
        cx,
    );
    cx.run_until_parked();
    assert!(read.try_recv().is_err(), "the read didn't reach the page");
    assert!(
        (run.browser.reads.borrow().iter()).any(|read| read.0 == TRAINS.0),
        "the read didn't reach the page"
    );
    let level = run.agents.read_with(cx, |agents, _| {
        let mut entries = agents.activity(&agent);
        let handed = entries.find(|entry| entry.action.as_ref() == handed::HANDED);
        handed.expect("its entry").tier.to_string()
    });
    assert_eq!(level, Tier::Look.label());
}
