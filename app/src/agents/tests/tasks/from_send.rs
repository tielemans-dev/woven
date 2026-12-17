use std::time::Instant;

use super::*;
use crate::agents::model::{Caps, Delta, Part, Stop};
use crate::agents::task::{Line, Trace, TraceItem};
use crate::agents::turns::{Step, Turns};

#[derive(Clone, Copy, Debug)]
enum Road {
    Claude,
    Agy,
    Loop,
}

const ROADS: [Road; 3] = [Road::Claude, Road::Agy, Road::Loop];

fn launch(cli: Cli) -> runner::Launch {
    runner::Launch {
        cli,
        program: PathBuf::from("/usr/local/bin/claude"),
        path: None,
        dir: PathBuf::from("/tmp/Tasks/task-1"),
        config: PathBuf::from("/tmp/Tasks/task-1.json"),
        server: crate::agents::runner::Server {
            command: "/app/mcp-bridge".into(),
            args: vec!["/profile/agents.sock".into()],
            token: "secret".into(),
        },
        model: None,
        effort: None,
        instructions: "Work in the browser.".into(),
        tools: vec!["list_tabs".into(), "finish".into()],
        wall: None,
        pictures: Vec::new(),
    }
}

fn claude(lines: &[Value]) -> Vec<Out> {
    let mut turn = runner::Turn::of(&launch(Cli::Claude));
    (lines.iter())
        .flat_map(|line| runner::claude_read(line, &mut turn))
        .collect()
}

fn agy(lines: &[Value]) -> Vec<Out> {
    let mut turn = runner::Turn::of(&launch(Cli::Agy));
    (lines.iter())
        .flat_map(|line| runner::agy_read(line, &mut turn).0)
        .collect()
}

fn agy_step(step: Value) -> Value {
    json!({ "event": "step_update", "step_update": step })
}

fn looped(deltas: Vec<Delta>) -> Vec<Out> {
    let mut turns = Turns::new(Caps::plain(100_000), "Work.".into(), Vec::new(), None, 100);
    let steps = turns.say(vec![Part::Text("Which tabs are open?".into())], false);
    let turn = (steps.iter())
        .find_map(|step| match step {
            Step::Model { turn, .. } => Some(*turn),
            _ => None,
        })
        .expect("a model call");
    let now = Instant::now();
    (deltas.into_iter())
        .flat_map(|delta| turns.delta(turn, delta, now))
        .filter_map(|step| match step {
            Step::Out(out) => Some(out),
            Step::Ended(_) => Some(Out::Ended(None)),
            _ => None,
        })
        .collect()
}

impl Road {
    fn starts(self) -> Vec<Out> {
        match self {
            Road::Claude => claude(&[json!({ "type": "stream_event",
                "event": { "type": "message_start", "message": {} } })]),
            Road::Agy => agy(&[json!({ "event": "init", "init": { "tools": [
                format!("mcp__{}__list_tabs", runner::SERVER),
            ] } })]),
            Road::Loop => looped(Vec::new()),
        }
    }

    fn between(self) -> Vec<Out> {
        let words = "Looking at the tabs.";
        match self {
            Road::Claude => claude(&[json!({ "type": "assistant", "message": { "content": [
                { "type": "text", "text": words },
                { "type": "tool_use", "name": format!("mcp__{}__list_tabs", runner::SERVER),
                  "input": {} },
            ] } })]),
            Road::Agy => agy(&[
                agy_step(json!({ "step_type": "agent_response", "state": "DONE",
                    "text_delta": words })),
                agy_step(json!({ "step_type": "tool", "state": "RUNNING",
                    "tool_name": format!("mcp__{}__list_tabs", runner::SERVER) })),
            ]),
            Road::Loop => looped(vec![
                Delta::Text(words.into()),
                Delta::Call {
                    id: "u1".into(),
                    name: "list_tabs".into(),
                    args: json!({}),
                },
                Delta::Ended(Stop::Calls),
            ]),
        }
    }

    fn ends(self) -> Vec<Out> {
        let words = "There are two tabs.";
        match self {
            Road::Claude => claude(&[
                json!({ "type": "assistant", "message": { "content": [
                    { "type": "text", "text": words }] } }),
                json!({ "type": "result", "subtype": "success", "is_error": false,
                    "result": words }),
            ]),
            Road::Agy => agy(&[
                agy_step(json!({ "step_type": "agent_response", "state": "DONE",
                    "text_delta": words })),
                json!({ "event": "result", "result": { "status": "SUCCESS" } }),
            ]),
            Road::Loop => looped(vec![Delta::Text(words.into()), Delta::Ended(Stop::Done)]),
        }
    }
}

fn says(agents: &Entity<Agents>, agent: &str, outs: Vec<Out>, cx: &mut TestAppContext) {
    for out in outs {
        said(agents, agent, out, cx);
    }
}

fn begin(agents: &Entity<Agents>, agent: &str, id: u64, cx: &mut TestAppContext) {
    let (reply, _) = mpsc::channel();
    let call = Call {
        id,
        agent: agent.into(),
        connection: 1,
        tool: "list_tabs".into(),
        arguments: json!({}),
        reply,
        at: Instant::now(),
    };
    agents.update(cx, |agents, cx| agents.handle(Event::Call(call), cx));
    cx.run_until_parked();
}

fn answer(agents: &Entity<Agents>, agent: &str, id: u64, cx: &mut TestAppContext) {
    let answered = Event::Answered {
        agent: agent.into(),
        id,
        at: Instant::now(),
        error: None,
        kind: None,
        image: None,
        notes: None,
    };
    agents.update(cx, |agents, cx| agents.handle(answered, cx));
}

fn step(agents: &Entity<Agents>, agent: &str, id: u64, cx: &mut TestAppContext) {
    begin(agents, agent, id, cx);
    answer(agents, agent, id, cx);
}

fn lines(agents: &Entity<Agents>, agent: &str, cx: &mut TestAppContext) -> Vec<Line> {
    agents.read_with(cx, |agents, cx| {
        agents.conversation(agent, cx).unwrap().lines
    })
}

fn stretch(agents: &Entity<Agents>, agent: &str, cx: &mut TestAppContext) -> Trace {
    let lines = lines(agents, agent, cx);
    (lines.iter().rev())
        .find_map(|line| match line {
            Line::Trace(trace) => Some(trace.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no stretch: {lines:?}"))
}

fn thinks(trace: &Trace) -> bool {
    trace
        .items
        .iter()
        .any(|item| matches!(item, TraceItem::Thinking))
}

#[gpui::test]
fn the_stretch_heads_from_the_send_and_thinks_between_steps(cx: &mut TestAppContext) {
    for road in ROADS {
        let (agents, _) = ready(Some(fake_cli("from-send")), cx);
        let before = Instant::now();
        let agent = start(&agents, "Which tabs are open?", cx);
        let sent = Instant::now();
        let head = stretch(&agents, &agent, cx);
        assert!(head.running && head.took.is_none(), "{road:?}: {head:?}");
        let started = head.started.expect("its time");
        assert!(
            before <= started && started <= sent,
            "{road:?}: the head counts from {started:?}, not the send"
        );
        assert_eq!(head.items, [TraceItem::Thinking], "{road:?}");
        says(&agents, &agent, road.starts(), cx);
        assert!(
            thinks(&stretch(&agents, &agent, cx)),
            "{road:?}: a call's start"
        );

        begin(&agents, &agent, 1, cx);
        let first = stretch(&agents, &agent, cx);
        assert!(!thinks(&first), "{road:?}: under way: {first:?}");
        answer(&agents, &agent, 1, cx);
        let first = stretch(&agents, &agent, cx);
        assert_eq!(
            first.started,
            Some(started),
            "{road:?}: the first step moved it"
        );
        assert_eq!(first.steps(), 1, "{road:?}: {first:?}");
        assert_eq!(
            first.items.last(),
            Some(&TraceItem::Thinking),
            "{road:?}: nothing shows the model works"
        );

        says(&agents, &agent, road.between(), cx);
        step(&agents, &agent, 2, cx);
        let second = stretch(&agents, &agent, cx);
        let thinking: Vec<usize> = (second.items.iter().enumerate())
            .filter(|(_, item)| matches!(item, TraceItem::Thinking))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(
            thinking,
            [second.items.len() - 1],
            "{road:?}: {:?}",
            second.items
        );
        assert_eq!(second.started, Some(started), "{road:?}");

        says(&agents, &agent, road.ends(), cx);
        let done = stretch(&agents, &agent, cx);
        assert!(!done.running && done.took.is_some(), "{road:?}: {done:?}");
        assert!(!thinks(&done), "{road:?}: thinks once done");
    }
}

#[gpui::test]
fn thinking_goes_while_the_model_writes(cx: &mut TestAppContext) {
    let (agents, _) = ready(Some(fake_cli("from-send-writes")), cx);
    let agent = start(&agents, "Which tabs are open?", cx);
    step(&agents, &agent, 1, cx);
    assert!(thinks(&stretch(&agents, &agent, cx)));
    let piece = |event: Value| json!({ "type": "stream_event", "event": event });
    says(
        &agents,
        &agent,
        claude(&[
            piece(json!({ "type": "message_start", "message": {} })),
            piece(json!({ "type": "content_block_start",
                "content_block": { "type": "text", "text": "" } })),
            piece(json!({ "type": "content_block_delta",
                "delta": { "type": "text_delta", "text": "Two" } })),
        ]),
        cx,
    );
    assert!(!thinks(&stretch(&agents, &agent, cx)), "it writes");
}

#[gpui::test]
fn a_replys_stretch_counts_from_the_reply(cx: &mut TestAppContext) {
    let (agents, _) = ready(Some(fake_cli("from-send-reply")), cx);
    let agent = start(&agents, "Which tabs are open?", cx);
    step(&agents, &agent, 1, cx);
    says(&agents, &agent, Road::Claude.ends(), cx);
    let before = Instant::now();
    agents.update(cx, |agents, cx| agents.reply(&agent, "And the third?", cx));
    let sent = Instant::now();
    let head = stretch(&agents, &agent, cx);
    assert!(head.running, "{head:?}");
    assert_eq!(head.items, [TraceItem::Thinking]);
    step(&agents, &agent, 2, cx);
    let started = stretch(&agents, &agent, cx).started.unwrap();
    assert!(before <= started && started <= sent, "{started:?}");
}

#[gpui::test]
fn the_title_before_the_name_is_the_requests_first_line(cx: &mut TestAppContext) {
    let (agents, _) = ready(Some(fake_cli("from-send-title")), cx);
    let agent = start(
        &agents,
        "\n  Find two tickets  \nin the stalls, for Saturday",
        cx,
    );
    let title = agents.read_with(cx, |agents, _| agents.task(&agent).unwrap().title.clone());
    assert_eq!(title.as_ref(), "Find two tickets");
}
