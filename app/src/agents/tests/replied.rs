use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use super::*;
use crate::agents::model::tests::{events, stand};
use crate::agents::ready::{Found, Ready};
use crate::agents::runner::{self, Launch, Out, SERVER, Server, Turn, claude_read};
use crate::agents::task::{Line, State};
use crate::agents::tier::Tier;

const ASKED: &str = "What goes into the BBC Good Food pancakes?";
const ANSWER: &str = "Ingredients:\n- 100 g plain flour\n- 2 large eggs\n- 300 ml milk";
const RESULT: &str = "Its ingredients are listed in the reply.";
const SUMMARY: &str = "Pancakes: 3 ingredients";
const IN_TWO: &str = "Ingredients:\n- 100 g plain flour\n\n- 2 large eggs\n- 300 ml milk";

fn finish() -> Value {
    json!({ "result": RESULT, "summary": SUMMARY })
}

fn ready(cli: Cli, cx: &mut TestAppContext) -> Entity<Agents> {
    let (browser, configs) = (Made::with_agent_space(), Arc::new(Configs::default()));
    let agents = agents(&browser, &configs, None, cx);
    agents.update(cx, |agents, cx| {
        agents.set_threads(true, cx);
        let found = Found {
            ready: Ready::SignedIn,
            ..Default::default()
        };
        agents.tasks.found.insert(cli, found);
        agents.tasks.default = Some(cli);
    });
    agents
}

fn start(agents: &Entity<Agents>, cli: Cli, cx: &mut TestAppContext) -> String {
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(cli, ASKED, None, 1, Tier::default(), cx)
        })
        .expect("started");
    agents.update(cx, |agents, _| {
        agents.task_mut(&agent).unwrap().state = State::Working
    });
    agent
}

fn hear(agents: &Entity<Agents>, agent: &str, outs: Vec<Out>, cx: &mut TestAppContext) {
    for out in outs {
        let event = runner::Event {
            agent: agent.into(),
            run: agents.read_with(cx, |agents, _| agents.run_of(agent)),
            out,
        };
        agents.update(cx, |agents, cx| agents.task_said(event, cx));
    }
}

fn shows_the_answer(agents: &Entity<Agents>, agent: &str, answer: &str, cx: &mut TestAppContext) {
    let lines = agents.read_with(cx, |agents, cx| {
        agents.conversation(agent, cx).unwrap().lines
    });
    let reply = format!("{answer}\n\n{RESULT}");
    assert!(
        lines.contains(&Line::Said(reply.clone().into())),
        "no reply {reply:?} in {lines:?}"
    );
    let shown = format!("{lines:?}");
    assert_eq!(shown.matches("100 g plain flour").count(), 1, "{shown}");
    assert_eq!(shown.matches(RESULT).count(), 1, "{shown}");
    let state = agents.read_with(cx, |agents, _| agents.task(agent).unwrap().state.clone());
    let State::Done {
        result, summary, ..
    } = state
    else {
        panic!("not done: {state:?}")
    };
    assert_eq!(result.as_ref(), reply);
    assert_eq!(summary.as_deref(), Some(SUMMARY));
    let card = agents.read_with(cx, |agents, cx| agents.cards(1, cx).remove(0));
    assert_eq!(card.status.as_ref(), SUMMARY);
}

fn claude_launch() -> Launch {
    Launch {
        cli: Cli::Claude,
        program: PathBuf::from("/usr/local/bin/claude"),
        path: None,
        dir: PathBuf::from("/tmp/Tasks/task-1"),
        config: PathBuf::from("/tmp/Tasks/task-1.json"),
        server: Server {
            command: "/app/mcp-bridge".into(),
            args: Vec::new(),
            token: "secret".into(),
        },
        model: None,
        effort: None,
        instructions: String::new(),
        pictures: Vec::new(),
        tools: vec!["list_tabs".into(), "finish".into()],
        wall: None,
    }
}

fn tool_use(id: &str, tool: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": format!("mcp__{SERVER}__{tool}"), "input": input })
}

fn delta(text: &str) -> Value {
    json!({ "type": "stream_event", "event": { "type": "content_block_delta", "index": 0,
        "delta": { "type": "text_delta", "text": text } } })
}

#[gpui::test]
fn claudes_reply_is_its_answer_not_finishs_summary(cx: &mut TestAppContext) {
    let agents = ready(Cli::Claude, cx);
    let agent = start(&agents, Cli::Claude, cx);
    let mut turn = Turn::of(&claude_launch());
    let mut read = |lines: Vec<Value>| -> Vec<Out> {
        (lines.iter())
            .flat_map(|line| claude_read(line, &mut turn))
            .collect()
    };
    let outs = read(vec![json!({ "type": "assistant", "message": { "content": [
        { "type": "text", "text": "Opening the recipe." },
        tool_use("toolu_1", "list_tabs", json!({})),
    ] } })]);
    hear(&agents, &agent, outs, cx);
    assert!(
        !call(&agents, &agent, "list_tabs", json!({}), cx)
            .recv()
            .unwrap()
            .error
    );
    let (first, second) = ANSWER.split_at(ANSWER.find("\n- 2").unwrap());
    let outs = read(vec![
        json!({ "type": "stream_event", "event": { "type": "message_start" } }),
        json!({ "type": "stream_event", "event": { "type": "content_block_start", "index": 0,
            "content_block": { "type": "text", "text": "" } } }),
        delta("Ingredients:\n"),
        delta("- 100 g plain flour"),
        json!({ "type": "assistant", "message": { "content": [
            { "type": "text", "text": first },
            { "type": "thinking", "thinking": "The rest of the list." },
            { "type": "text", "text": second.trim_start() },
            tool_use("toolu_2", "finish", finish()),
        ] } }),
    ]);
    hear(&agents, &agent, outs, cx);
    assert!(
        !call(&agents, &agent, "finish", finish(), cx)
            .recv()
            .unwrap()
            .error
    );
    let outs = read(vec![
        json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": "Done." }] } }),
        json!({ "type": "result", "subtype": "success", "is_error": false, "result": "Done." }),
    ]);
    hear(&agents, &agent, outs, cx);
    shows_the_answer(&agents, &agent, IN_TWO, cx);
}

#[gpui::test]
fn the_loops_reply_is_its_answer_not_finishs_summary(cx: &mut TestAppContext) {
    use super::switched::{account, browser_with, done, listing};
    cx.executor().allow_parking();
    let stand = stand(vec![
        listing("p", "P"),
        events(&[
            json!({ "say": "Opening the recipe." }),
            json!({ "use": { "id": "u1", "tool": "list_tabs", "with": {} } }),
            json!({ "done": "calls" }),
        ]),
        events(&[
            json!({ "say": "Ingredients:\n" }),
            json!({ "say": "- 100 g plain flour\n" }),
            json!({ "say": "- 2 large eggs\n- 300 ml milk" }),
            json!({ "use": { "id": "u2", "tool": "finish", "with": finish() } }),
            json!({ "done": "calls" }),
        ]),
        events(&[json!({ "done": "stop" })]),
    ]);
    let (_browser, agents) = browser_with(None, vec![account(&stand, "p-key", "Maker P")], cx);
    let road = agents.read_with(cx, |agents, _| agents.loop_road("p-key", None));
    let agent = agents
        .update(cx, |agents, cx| {
            agents.start_task(road?, ASKED, None, 1, Tier::default(), cx)
        })
        .expect("started");
    done(&agents, &agent, cx);
    shows_the_answer(&agents, &agent, ANSWER, cx);
}
