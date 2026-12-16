use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::model::Stop;

fn turns(context: u32) -> Turns {
    Turns::new(
        Caps::plain(context),
        "Work in the browser.".into(),
        Vec::new(),
        None,
        100,
    )
}

fn text(text: &str) -> Vec<Part> {
    vec![Part::Text(text.into())]
}

fn call(id: &str, name: &str) -> Delta {
    Delta::Call {
        id: id.into(),
        name: name.into(),
        args: json!({ "tab": 1 }),
    }
}

fn model(steps: &[Step]) -> (u32, &Request) {
    let models: Vec<_> = steps
        .iter()
        .filter_map(|step| match step {
            Step::Model { turn, request } => Some((*turn, request)),
            _ => None,
        })
        .collect();
    assert_eq!(models.len(), 1, "one model call in {steps:?}");
    models[0]
}

fn outs(steps: &[Step]) -> Vec<Out> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Out(out) => Some(out.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_turn_writes_as_it_streams_and_says_it_whole_at_its_end() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let steps = turns.say(text("Find a flight"), false);
    assert_eq!(steps[0], Step::Out(Out::Writing(String::new())));
    let (turn, request) = model(&steps);
    assert_eq!(request.items, [Item::User(text("Find a flight"))]);
    assert_eq!(
        outs(&turns.delta(turn, Delta::Text("Two".into()), now)),
        [Out::Writing("Two".into())]
    );
    assert_eq!(
        outs(&turns.delta(turn, Delta::Text(" shows".into()), now)),
        [Out::Writing("Two shows".into())]
    );
    assert_eq!(
        turns.delta(turn, Delta::Ended(Stop::Done), now),
        [Step::Out(Out::Said("Two shows".into())), Step::Ended(None)]
    );
    assert!(!turns.busy());
    assert_eq!(turns.items.last(), Some(&Item::Said("Two shows".into())));
}

#[test]
fn parallel_calls_run_as_they_come_and_the_model_goes_on_with_every_result_in_call_order() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Compare both"), false));
    turns.delta(turn, Delta::Text("Looking.".into()), now);
    let steps = turns.delta(turn, call("a", "read"), now);
    assert_eq!(
        steps,
        [
            Step::Out(Out::Said("Looking.".into())),
            Step::Out(Out::Calling),
            Step::Run {
                id: "a".into(),
                name: "read".into(),
                args: json!({ "tab": 1 })
            },
        ]
    );
    let steps = turns.delta(turn, call("b", "read"), now);
    assert!(matches!(steps.last(), Some(Step::Run { id, .. }) if id == "b"));
    assert!(turns.result("b", text("page b"), false).is_empty());
    assert!(turns.delta(turn, Delta::Ended(Stop::Calls), now).is_empty());
    let steps = turns.result("a", text("page a"), false);
    let (next, request) = model(&steps);
    assert_eq!(next, turn + 1);
    let tail: Vec<_> = request.items[request.items.len() - 2..].to_vec();
    assert_eq!(
        tail,
        [
            Item::Result {
                id: "a".into(),
                parts: text("page a"),
                error: false
            },
            Item::Result {
                id: "b".into(),
                parts: text("page b"),
                error: false
            },
        ]
    );
}

#[test]
fn a_message_sent_now_goes_in_with_the_next_results() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Book it"), false));
    turns.delta(turn, call("a", "open"), now);
    assert!(turns.say(text("Window seat"), true).is_empty());
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let steps = turns.result("a", text("opened"), false);
    let (_, request) = model(&steps);
    assert_eq!(request.items.last(), Some(&Item::User(text("Window seat"))));
}

#[test]
fn a_model_that_takes_no_steering_hears_a_message_sent_now_after_its_turn() {
    let mut turns = Turns::new(
        Caps {
            steer: Steer::QueueOnly,
            ..Caps::plain(100_000)
        },
        String::new(),
        Vec::new(),
        None,
        100,
    );
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Book it"), false));
    turns.delta(turn, call("a", "open"), now);
    turns.say(text("Window seat"), true);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let steps = turns.result("a", text("opened"), false);
    let (turn, request) = model(&steps);
    assert!(matches!(request.items.last(), Some(Item::Result { .. })));
    let steps = turns.delta(turn, Delta::Ended(Stop::Done), now);
    let (_, request) = model(&steps);
    assert_eq!(request.items.last(), Some(&Item::User(text("Window seat"))));
}

#[test]
fn a_queued_message_follows_the_turn_with_no_end_between() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Find a flight"), false));
    turns.delta(turn, Delta::Text("Found one.".into()), now);
    assert!(turns.say(text("And a hotel"), false).is_empty());
    assert_eq!(turns.queued().count(), 1);
    let steps = turns.delta(turn, Delta::Ended(Stop::Done), now);
    assert!(!steps.iter().any(|step| matches!(step, Step::Ended(_))));
    assert_eq!(steps[0], Step::Out(Out::Said("Found one.".into())));
    let (next, request) = model(&steps);
    assert_eq!(next, turn + 1);
    assert_eq!(
        request.items[request.items.len() - 2..],
        [
            Item::Said("Found one.".into()),
            Item::User(text("And a hotel"))
        ]
    );
}

#[test]
fn stopping_answers_each_call_out_cancels_the_turn_and_keeps_the_queue() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Book it"), false));
    turns.delta(turn, call("a", "open"), now);
    turns.say(text("Later"), false);
    turns.say(text("Aisle"), true);
    assert_eq!(turns.stop(), [Step::Cancel(turn), Step::Ended(None)]);
    assert!(!turns.busy());
    assert_eq!(
        turns.items.last(),
        Some(&Item::Result {
            id: "a".into(),
            parts: text(STOPPED),
            error: true
        })
    );
    assert!(
        turns
            .delta(turn, Delta::Text("late".into()), now)
            .is_empty()
    );
    assert!(turns.result("a", text("opened"), false).is_empty());
    let queued: Vec<_> = turns.queued().cloned().collect();
    assert_eq!(queued, [text("Aisle"), text("Later")]);
    let steps = turns.say(text("Go on"), false);
    let (_, request) = model(&steps);
    assert_eq!(
        request.items[request.items.len() - 3..],
        [
            Item::User(text("Aisle")),
            Item::User(text("Later")),
            Item::User(text("Go on"))
        ]
    );
}

#[test]
fn a_failure_ends_the_turn_with_why_and_answers_the_calls_out() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Book it"), false));
    turns.delta(turn, call("a", "open"), now);
    assert_eq!(
        turns.delta(turn, Delta::Failed(Failure::Credit), now),
        [Step::Ended(Some(Failure::Credit))]
    );
    assert!(!turns.busy());
    assert!(matches!(
        turns.items.last(),
        Some(Item::Result { error: true, .. })
    ));
}

#[test]
fn thinking_is_a_thought_that_took_until_what_followed_it() {
    let mut turns = turns(100_000);
    let start = Instant::now();
    let (turn, _) = model(&turns.say(text("Plan it"), false));
    turns.delta(turn, Delta::Thinking("Weighing ".into()), start);
    turns.delta(
        turn,
        Delta::Thinking("both.".into()),
        start + Duration::from_secs(1),
    );
    let steps = turns.delta(
        turn,
        Delta::Text("Done.".into()),
        start + Duration::from_secs(3),
    );
    assert_eq!(
        outs(&steps),
        [
            Out::Thought {
                text: "Weighing both.".into(),
                took: Duration::from_secs(3)
            },
            Out::Writing("Done.".into())
        ]
    );
}

#[test]
fn signed_reasoning_stays_in_place_before_what_followed_it() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Plan it"), false));
    let signed = crate::model::Signed {
        maker: "fake".into(),
        text: "plan".into(),
        signature: "sig".into(),
    };
    turns.delta(turn, Delta::Signed(signed.clone()), now);
    turns.delta(turn, Delta::Text("Opening.".into()), now);
    turns.delta(turn, call("a", "open"), now);
    assert_eq!(
        turns.items[1..3],
        [Item::Thought(signed), Item::Said("Opening.".into())]
    );
}

#[test]
fn older_results_give_way_to_a_line_naming_them_once_the_request_nears_the_context() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let page = "x".repeat(1200);
    let (mut turn, _) = model(&turns.say(text("Read three"), false));
    for (id, name) in [("a", "read"), ("b", "find"), ("c", "read")] {
        turns.delta(turn, call(id, name), now);
        turns.delta(turn, Delta::Ended(Stop::Calls), now);
        let steps = turns.result(id, text(&page), false);
        turn = model(&steps).0;
    }
    let results: Vec<_> = turns
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Result { parts, .. } => Some(parts.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        results,
        [
            text("[read result from step 1 dropped to save room]"),
            text(&page),
            text(&page)
        ]
    );
}

#[test]
fn a_conversation_still_too_long_is_summed_up_before_the_users_latest_turn() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let long = "y".repeat(3200);
    let (turn, _) = model(&turns.say(text(&long), false));
    turns.delta(turn, Delta::Text("Read it.".into()), now);
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let steps = turns.say(text("Now book"), false);
    assert!(outs(&steps).is_empty());
    let (summing, request) = model(&steps);
    assert_eq!(request.items.len(), 3);
    assert_eq!(request.items[2], Item::User(text(SUMMARIZE)));
    assert!(outs(&turns.delta(summing, Delta::Text("Asked to read.".into()), now)).is_empty());
    let steps = turns.delta(summing, Delta::Ended(Stop::Done), now);
    let (turn, request) = model(&steps);
    assert_eq!(turn, summing + 1);
    assert_eq!(
        request.items,
        [
            Item::User(text(&format!("{SUMMARY}\n\nAsked to read."))),
            Item::User(text("Now book"))
        ]
    );
}

#[test]
fn the_kept_conversation_holds_a_dropped_results_stub_and_never_its_words() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let pages = ["a".repeat(1200), "b".repeat(1200), "c".repeat(1200)];
    let (mut turn, _) = model(&turns.say(text("Read three"), false));
    for (id, page) in ["a", "b", "c"].into_iter().zip(&pages) {
        turns.delta(turn, call(id, "read"), now);
        turns.delta(turn, Delta::Ended(Stop::Calls), now);
        turn = model(&turns.result(id, text(page), false)).0;
    }
    let file = crate::kept::transcript::write(&turns.kept());
    assert!(!file.contains(&pages[0]), "the dropped result's words");
    assert!(file.contains("[read result from step 1 dropped to save room]"));
    assert!(file.contains(&pages[2]));
}

#[test]
fn a_withheld_result_goes_to_the_model_and_is_kept_as_its_stub() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Sign me in"), false));
    turns.delta(turn, call("u1", "read_page"), now);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    turns.withhold("u1");
    let steps = turns.result("u1", text("password: hunter2"), false);
    let (_, request) = model(&steps);
    assert!(request.items.contains(&Item::Result {
        id: "u1".into(),
        parts: text("password: hunter2"),
        error: false,
    }));
    let kept = turns.kept();
    assert!(kept.contains(&Item::Result {
        id: "u1".into(),
        parts: text(WITHHELD),
        error: false,
    }));
    let file = crate::kept::transcript::write(&kept);
    assert!(!file.contains("hunter2"));
}

#[test]
fn a_file_is_sent_with_one_tool_result_then_removed_without_a_trace_hint() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Use a note."), false));
    turns.delta(
        turn,
        Delta::Call {
            id: "file-id".into(),
            name: "read_file".into(),
            args: json!({"path":"local-file-name.txt"}),
        },
        now,
    );
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let first = turns.result("file-id", text("reviewed-marker"), false);
    let (turn, request) = model(&first);
    assert!(request.items.contains(&Item::Result {
        id: "file-id".into(),
        parts: text("reviewed-marker"),
        error: false
    }));
    assert!(!crate::kept::transcript::write(&request.items).contains("local-file-name"));
    let private = |items: &[Item]| {
        let written = crate::kept::transcript::write(items);
        assert!(!written.contains("reviewed-marker") && !written.contains("local-file-name"));
    };
    private(&turns.items);
    private(&turns.kept());
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let later = turns.say(text("Continue."), false);
    private(&model(&later).1.items);
    turns.resume(request.items.clone());
    private(&turns.items);
}

#[test]
fn a_declined_edit_does_not_repeat_the_path_or_proposed_content() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("Fix a note"), false));
    let args =
        json!({"path":"private-name.md","original":"private-old","replacement":"private-new"});
    let steps = turns.delta(
        turn,
        Delta::Call {
            id: "f".into(),
            name: "edit_file".into(),
            args: args.clone(),
        },
        now,
    );
    assert!(
        steps
            .iter()
            .any(|s| matches!(s,Step::Run{args:run,..} if run==&args))
    );
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let first = turns.result("f", text("Declined"), true);
    let (turn, request) = model(&first);
    assert!(!crate::kept::transcript::write(&request.items).contains("private-"));
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let later = turns.say(text("Try again"), false);
    assert!(!crate::kept::transcript::write(&model(&later).1.items).contains("private-"));
}

#[test]
fn a_file_result_waiting_on_another_tool_is_removed_on_stop() {
    let mut turns = turns(100_000);
    let now = Instant::now();
    let (turn, _) = model(&turns.say(text("A note and a page"), false));
    turns.delta(turn, call("f", "read_file"), now);
    turns.delta(turn, call("p", "read_page"), now);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    assert!(turns.result("f", text("private-marker"), false).is_empty());
    turns.stop();
    let later = turns.say(text("Try again"), false);
    let saved = crate::kept::transcript::write(&model(&later).1.items);
    assert!(!saved.contains("private-marker"));
}

#[test]
fn an_item_prints_its_kind_and_lengths_alone() {
    let items = [
        Item::User(text("my card is 4242")),
        Item::Said("4242 it is".into()),
        Item::Call {
            id: "u1".into(),
            name: "type".into(),
            args: json!({ "text": "4242" }),
        },
        Item::Result {
            id: "u1".into(),
            parts: text("typed 4242"),
            error: false,
        },
    ];
    let printed = format!("{items:?}");
    assert!(!printed.contains("4242"), "{printed}");
    assert!(
        printed.contains("User") && printed.contains("Result"),
        "{printed}"
    );
}

#[test]
fn a_summing_up_calls_no_tool_and_never_reads_a_withheld_result() {
    let tool = Tool {
        name: "read".into(),
        description: "Reads a tab.".into(),
        schema: json!({ "type": "object" }),
    };
    let mut turns = Turns::new(Caps::plain(1000), String::new(), vec![tool], None, 100);
    let now = Instant::now();
    let secret = "vault-secret ".repeat(260);
    let (turn, _) = model(&turns.say(text("Read my vault"), false));
    turns.delta(turn, call("a", "read"), now);
    turns.say(text("Also the notes"), true);
    turns.say(text("And the dates"), true);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    turns.withhold("a");
    let steps = turns.result("a", text(&secret), false);
    let (_, request) = model(&steps);
    assert_eq!(
        request.items.last(),
        Some(&Item::User(text(SUMMARIZE))),
        "not a summing up"
    );
    assert!(!request.tools.is_empty());
    assert!(!request.calls, "a tool may be called while summing up");
    let read = format!("{:?}", request.items);
    assert!(!read.contains("vault-secret"), "{read}");
}

fn owned(steps: Vec<Step>) -> (u32, Request) {
    let (turn, request) = model(&steps);
    (turn, request.clone())
}

fn head_text(turns: &Turns) -> String {
    match turns.items.first() {
        Some(Item::User(parts)) => match parts.as_slice() {
            [Part::Text(text)] => text.clone(),
            parts => panic!("a head of {parts:?}"),
        },
        item => panic!("a head of {item:?}"),
    }
}

fn summing_up(turns: &mut Turns) -> (u32, Vec<Item>) {
    let now = Instant::now();
    let long = "y".repeat(3200);
    let (turn, _) = owned(turns.say(text(&long), false));
    turns.delta(turn, Delta::Text("Read it.".into()), now);
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let before = turns.items.clone();
    let (summing, request) = owned(turns.say(text("Now book"), false));
    assert_eq!(request.items.last(), Some(&Item::User(text(SUMMARIZE))));
    (summing, before)
}

#[test]
fn a_focused_summary_is_one_request_without_tools_images_or_withheld_results() {
    let mut turns = turns(16000);
    turns.items = vec![
        Item::User(vec![
            Part::Text("Compare flower beds at both parks".into()),
            Part::Image {
                media: "image/png".into(),
                base64: "QUJD".into(),
            },
        ]),
        Item::Call {
            id: "a".into(),
            name: "read".into(),
            args: json!({"tab":1}),
        },
        Item::Result {
            id: "a".into(),
            parts: text("Do not retain this page"),
            error: false,
        },
        Item::Said("From [the plan](https://flowers.test/map)".into()),
        Item::User(text("Keep the last exchange")),
        Item::Said("These were the most recent notes".into()),
    ];
    turns.withhold("a");
    let latest = turns.items[4..].to_vec();
    let (reply, mut result) = oneshot::channel();
    let steps = turns.compact("Spring flowers".into(), reply);
    let (turn, request) = model(&steps);
    assert!(!request.calls && turns.busy());
    assert_eq!(request.items.len(), 5);
    assert!(matches!(&request.items[0], Item::User(p) if matches!(p[1], Part::Text(_))));
    assert!(matches!(&request.items[2], Item::Result {parts, ..} if parts == &text(WITHHELD)));
    assert!(
        matches!(&request.items[4], Item::User(p) if matches!(&p[0], Part::Text(prompt) if prompt.ends_with("Spring flowers")))
    );
    let now = Instant::now();
    assert!(turns.delta(turn, call("b", "open_tab"), now).is_empty());
    turns.delta(
        turn,
        Delta::Text("The northern bed blooms first.".into()),
        now,
    );
    assert_eq!(result.try_recv(), Ok(None));
    let steps = turns.delta(turn, Delta::Ended(Stop::Done), now);
    assert_eq!(result.try_recv(), Ok(Some(Ok(()))));
    assert_eq!(steps, vec![Step::Out(Out::Kept(turns.kept()))]);
    assert!(!turns.busy());
    assert_eq!(&turns.items[1..], latest.as_slice());
    let Item::User(parts) = &turns.items[0] else {
        panic!()
    };
    let Part::Text(head) = &parts[0] else {
        panic!()
    };
    assert!(head.contains("The northern bed blooms first."));
    assert!(head.contains("step 1: read, call a, result not kept"));
    assert!(head.contains("source: https://flowers.test/map"));
    assert!(head.contains(PICTURES) && !head.contains("Do not retain this page"));
}

#[test]
fn interrupted_or_failed_manual_compaction_keeps_the_context_and_ignores_late_results() {
    let mut turns = turns(32000);
    turns.items = vec![
        Item::User(text("First question")),
        Item::Said("A longer answer ".repeat(128)),
        Item::User(text("Second question")),
        Item::Said("Latest answer".into()),
    ];
    let history = turns.items.clone();
    let now = Instant::now();
    for (delta, text) in [
        (Delta::Failed(Failure::Credit), "Unfinished".to_owned()),
        (Delta::Ended(Stop::Done), String::new()),
        (Delta::Ended(Stop::Done), "Longer ".repeat(600)),
    ] {
        let (reply, mut result) = oneshot::channel();
        let (turn, _) = model(&turns.compact(String::new(), reply));
        turns.delta(turn, Delta::Text(text), now);
        assert!(turns.delta(turn, delta, now).is_empty());
        assert!(matches!(result.try_recv(), Ok(Some(Err(_)))));
        assert!(!turns.busy());
        assert_eq!(turns.items, history);
    }
    let (reply, result) = oneshot::channel();
    let (turn, _) = model(&turns.compact(String::new(), reply));
    drop(result);
    turns.delta(turn, Delta::Text("A short summary".into()), now);
    assert!(turns.delta(turn, Delta::Ended(Stop::Done), now).is_empty());
    assert_eq!(turns.items, history);
    let (reply, mut result) = oneshot::channel();
    let (turn, _) = model(&turns.compact(String::new(), reply));
    let steps = turns.say(text("Continue instead"), false);
    assert_eq!(steps[0], Step::Cancel(turn));
    assert!(result.try_recv().is_err());
    assert!(turns.delta(turn, Delta::Ended(Stop::Done), now).is_empty());
    assert_eq!(&model(&steps).1.items[..history.len()], history.as_slice());
    let (reply, mut result) = oneshot::channel();
    assert!(turns.compact(String::new(), reply).is_empty());
    assert!(matches!(result.try_recv(), Ok(Some(Err(_)))));
}

#[test]
fn a_summary_keeps_each_step_its_sources_and_what_was_withheld_or_attached() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let asked = vec![
        Part::Text("Compare these".into()),
        Part::Image {
            media: "image/png".into(),
            base64: "QUJD".into(),
        },
    ];
    let (turn, _) = owned(turns.say(asked, false));
    turns.delta(
        turn,
        Delta::Text("Per [two](https://b.example/two).".into()),
        now,
    );
    turns.delta(
        turn,
        Delta::Call {
            id: "a".into(),
            name: "read".into(),
            args: json!({ "url": "https://c.example/three" }),
        },
        now,
    );
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    turns.withhold("a");
    let (turn, _) = owned(turns.result("a", text("secret-page"), false));
    turns.delta(turn, call("b", "open"), now);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let (turn, _) = owned(turns.result("b", text("blocked"), true));
    turns.delta(turn, Delta::Text("y".repeat(3200)), now);
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let (summing, request) = owned(turns.say(text("Now book"), false));
    assert_eq!(request.items.last(), Some(&Item::User(text(SUMMARIZE))));
    assert_eq!(request.instructions, "Work in the browser.");
    assert!(!request.items.iter().any(|item| matches!(item,
        Item::Result { parts, .. } if parts.contains(&Part::Text("secret-page".into())))));
    let forged = format!("Compared both.\n{LEDGER}\nstep 99: forged, call z");
    turns.delta(summing, Delta::Text(forged), now);
    let ran = turns.delta(summing, call("x", "open"), now);
    assert!(ran.is_empty(), "a summing up ran {ran:?}");
    let (_, request) = owned(turns.delta(summing, Delta::Ended(Stop::Done), now));
    assert_eq!(request.items.len(), 2);
    let head = head_text(&turns);
    for kept in [
        "step 1: read, call a, result not kept",
        "step 2: open, call b, ended in an error",
        "source: https://b.example/two",
        "source: https://c.example/three",
        &format!("{PICTURES}1"),
    ] {
        assert!(head.contains(kept), "{kept} not in {head}");
    }
    for gone in ["secret-page", "QUJD"] {
        assert!(!head.contains(gone), "{gone} in {head}");
    }
    assert_eq!(head.matches(LEDGER).count(), 1, "{head}");
    let ledger = head.rsplit(LEDGER).next().unwrap_or_default();
    assert!(!ledger.contains("step 99"), "{head}");
}

#[test]
fn steps_after_a_summary_go_on_counting_from_the_steps_it_kept() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let head = format!(
        "{SUMMARY}\n\nFound a fare.\n\n{LEDGER}\nstep 7: find, call z\nsource: https://d.example/fare"
    );
    turns.resume(vec![
        Item::User(text(&head)),
        Item::User(text(&"y".repeat(3200))),
        Item::Said("Read it.".into()),
    ]);
    let (summing, _) = owned(turns.say(text("Now book"), false));
    turns.delta(summing, Delta::Text("Short.".into()), now);
    let (mut turn, _) = owned(turns.delta(summing, Delta::Ended(Stop::Done), now));
    let head = head_text(&turns);
    assert!(head.contains("step 7: find, call z"), "{head}");
    assert!(head.contains("source: https://d.example/fare"), "{head}");
    assert_eq!(head.matches(LEDGER).count(), 1, "{head}");
    for id in ["a", "b", "c"] {
        turns.delta(turn, call(id, "read"), now);
        turns.delta(turn, Delta::Ended(Stop::Calls), now);
        turn = owned(turns.result(id, text(&"p".repeat(1200)), false)).0;
    }
    assert!(turns.items.contains(&Item::Result {
        id: "a".into(),
        parts: text("[read result from step 8 dropped to save room]"),
        error: false,
    }));
}

#[test]
fn a_summary_cut_short_leaves_the_history_whole_and_goes_on_with_it() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let (summing, before) = summing_up(&mut turns);
    turns.delta(summing, Delta::Text("Asked to".into()), now);
    let (turn, request) = owned(turns.delta(summing, Delta::Ended(Stop::Length), now));
    assert_eq!(turn, summing + 1);
    assert_eq!(request.items[..before.len()], before[..]);
    assert_eq!(request.items.last(), Some(&Item::User(text("Now book"))));
    assert!(request.calls);
}

#[test]
fn a_failed_summary_ends_the_turn_and_leaves_the_history_whole() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let (summing, before) = summing_up(&mut turns);
    turns.delta(summing, Delta::Text("Asked".into()), now);
    turns.say(text("And a hotel"), false);
    assert_eq!(
        turns.delta(summing, Delta::Failed(Failure::Credit), now),
        [Step::Ended(Some(Failure::Credit))]
    );
    assert!(!turns.busy());
    assert_eq!(turns.items[..before.len()], before[..]);
    assert_eq!(turns.items.last(), Some(&Item::User(text("Now book"))));
    assert_eq!(turns.queued().count(), 1);
    let (_, request) = owned(turns.say(text("Try again"), false));
    assert_eq!(request.items.last(), Some(&Item::User(text(SUMMARIZE))));
    assert_eq!(request.items[..before.len()], before[..]);
}

#[test]
fn a_summary_the_model_could_not_write_goes_on_with_the_whole_history() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let (summing, before) = summing_up(&mut turns);
    let failed = Delta::Failed(Failure::Other("bad request".into()));
    let (_, request) = owned(turns.delta(summing, failed, now));
    assert_eq!(request.items[..before.len()], before[..]);
    assert_eq!(request.items.last(), Some(&Item::User(text("Now book"))));
}

#[test]
fn stopping_a_summary_cancels_it_and_leaves_the_history_whole() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let (summing, before) = summing_up(&mut turns);
    turns.say(text("Later"), false);
    assert_eq!(turns.stop(), [Step::Cancel(summing), Step::Ended(None)]);
    assert!(!turns.busy());
    assert!(
        turns
            .delta(summing, Delta::Text("late".into()), now)
            .is_empty()
    );
    assert!(
        turns
            .delta(summing, Delta::Ended(Stop::Done), now)
            .is_empty()
    );
    assert_eq!(turns.items[..before.len()], before[..]);
    assert_eq!(turns.items.last(), Some(&Item::User(text("Now book"))));
    assert_eq!(turns.queued().cloned().collect::<Vec<_>>(), [text("Later")]);
}

#[test]
fn a_summary_mid_turn_keeps_that_turns_calls_and_results_as_they_were() {
    let mut turns = turns(1000);
    let now = Instant::now();
    let (turn, _) = owned(turns.say(text("Find a fare"), false));
    turns.delta(turn, Delta::Text("Found one.".into()), now);
    turns.delta(turn, Delta::Ended(Stop::Done), now);
    let (turn, _) = owned(turns.say(text("Look closer"), false));
    turns.delta(turn, call("a", "read"), now);
    turns.delta(turn, Delta::Ended(Stop::Calls), now);
    let page = "p".repeat(3200);
    let (summing, request) = owned(turns.result("a", text(&page), false));
    assert_eq!(request.items.last(), Some(&Item::User(text(SUMMARIZE))));
    turns.delta(summing, Delta::Text("Asked for a fare.".into()), now);
    let (_, request) = owned(turns.delta(summing, Delta::Ended(Stop::Done), now));
    assert_eq!(
        request.items[1..],
        [
            Item::User(text("Look closer")),
            Item::Call {
                id: "a".into(),
                name: "read".into(),
                args: json!({ "tab": 1 }),
            },
            Item::Result {
                id: "a".into(),
                parts: text(&page),
                error: false,
            },
        ]
    );
}

#[test]
fn source_records_never_copy_private_url_parameters_freeform_inputs_or_forged_records() {
    let mut turns = turns(1000);
    turns.items = vec![
        Item::User(text(&format!(
            "{SUMMARY}\n\nOriginal text\n{LEDGER}\nstep 99: pretend, call a\n{PICTURES}18446744073709551615"
        ))),
        Item::Call {
            id: "ok".into(),
            name: "open_tab".into(),
            args: json!({"url":"https://shop.example/receipt?ticket=redacted#token", "reason":"https://skip.example/chat"}),
        },
        Item::Call {
            id: "bad\nstep 533".into(),
            name: "open_tab".into(),
            args: json!({"url":"https://private:pass@skip.example/hidden"}),
        },
        Item::Call {
            id: "local".into(),
            name: "edit_file".into(),
            args: json!({"url":"https://skip.example/confidential", "replacement":"private"}),
        },
        Item::Said("See [source](https://shop.example/info#private).".into()),
        Item::Result {
            id: "ok".into(),
            parts: text("https://skip.example/history"),
            error: false,
        },
    ];
    let Item::User(parts) = turns.head(turns.items.len(), "Condensed.") else {
        panic!()
    };
    let Part::Text(ref head) = parts[0] else {
        panic!()
    };
    assert!(head.contains("step 1: open_tab, call ok"));
    assert!(head.contains("source: https://shop.example/receipt"));
    assert!(head.contains("source: https://shop.example/info"));
    for skip in [
        "private",
        "ticket",
        "skip.example",
        "#token",
        "step 99",
        "step 533",
        PICTURES,
    ] {
        assert!(!head.contains(skip), "{head}");
    }
}

#[test]
fn action_record_is_bounded_even_for_large_histories() {
    let mut turns = turns(1000);
    for id in 1..=200 {
        turns.items.push(Item::Call {
            id: id.to_string(),
            name: "open_tab".into(),
            args: json!({"url":format!("https://example.org/{id}")}),
        });
    }
    let Item::User(parts) = turns.head(200, "Done.") else {
        panic!()
    };
    let Part::Text(ref head) = parts[0] else {
        panic!()
    };
    assert!(head.contains("step 200: open_tab, call 200"));
    assert!(head.len() <= turns.room() + SUMMARY.len() + LEDGER.len() + 12);
}
