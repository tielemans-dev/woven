use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use futures::channel::mpsc;
use serde_json::{Value, json};

use super::compat::Compat;
use super::http::{self, Endpoint, Key, Remote};
use super::sse::Sse;
use super::*;
use crate::runner::Out;
use crate::turns::{Step, Turns};

const KEY: &str = "sk-test-secret-1234";
pub const RECORDED: &str = include_str!("recorded/chatgpt-models.json");

pub enum Answer {
    Send(String),
    Hang,
    Hold(String),
}

pub struct Seen {
    pub head: String,
    pub body: String,
}

pub struct Stand {
    pub base: String,
    pub seen: Arc<Mutex<Vec<Seen>>>,
}

pub fn stand(answers: Vec<Answer>) -> Stand {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line.to_ascii_lowercase());
            }
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|length| length.trim().parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            log.lock().unwrap().push(Seen {
                head,
                body: String::from_utf8_lossy(&body).into(),
            });
            match answer {
                Answer::Send(raw) => {
                    let _ = stream.write_all(raw.as_bytes());
                }
                Answer::Hang => std::thread::sleep(Duration::from_secs(2)),
                Answer::Hold(raw) => {
                    let _ = stream.write_all(raw.as_bytes());
                    std::thread::sleep(Duration::from_secs(20));
                }
            }
        }
    });
    Stand { base, seen }
}

pub fn events(events: &[Value]) -> Answer {
    let body: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    Answer::Send(format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{body}"
    ))
}

fn status(code: u16, headers: &str, body: &str) -> Answer {
    Answer::Send(format!(
        "HTTP/1.1 {code} Status\r\ncontent-length: {}\r\n{headers}connection: close\r\n\r\n{body}",
        body.len()
    ))
}

pub fn endpoint(stand: &Stand) -> Endpoint {
    Endpoint {
        base: stand.base.clone(),
        key: Some(Key::new(KEY.into())),
        patience: Duration::from_millis(200),
    }
}

fn ask(text: &str) -> Request {
    Request {
        instructions: "Work in the browser.".into(),
        items: vec![Item::User(vec![Part::Text(text.into())])],
        tools: Vec::new(),
        effort: None,
        schema: None,
        thinking: false,
        max_out: 1000,
        calls: true,
    }
}

fn turn(wire: &dyn Wire, stand: &Stand) -> Vec<Delta> {
    let mut deltas = Vec::new();
    let endpoint = endpoint(stand);
    let cancel = http::Cancel::new(endpoint.patience);
    http::stream(wire, &endpoint, "m", &ask("Hi"), &cancel, &mut |delta| {
        deltas.push(delta)
    });
    deltas
}

pub struct Fake;
pub static FAKE: Fake = Fake;

impl Wire for Fake {
    fn maker(&self) -> &'static str {
        "fake"
    }

    fn listing(&self) -> &'static str {
        "/catalog"
    }

    fn auth(&self, key: &str) -> Vec<(&'static str, String)> {
        vec![("x-fake-key", key.into())]
    }

    fn models(&self, listing: &Value) -> Vec<Listed> {
        let models = listing["models"].as_array().cloned().unwrap_or_default();
        models
            .iter()
            .map(|model| Listed {
                id: model["key"].as_str().unwrap_or_default().into(),
                name: model["title"].as_str().unwrap_or_default().into(),
                caps: Caps {
                    efforts: serde_json::from_value(model["levels"].clone()).unwrap_or_default(),
                    ..Caps::plain(model["window"].as_u64().unwrap_or(0) as u32)
                },
            })
            .collect()
    }

    fn call(&self, model: &str, request: &Request) -> (String, Value) {
        let log: Vec<Value> = request
            .items
            .iter()
            .filter_map(|item| match item {
                Item::User(parts) => Some(json!({ "user": text_of(parts) })),
                Item::Said(text) => Some(json!({ "model": text })),
                Item::Call { id, name, args } => {
                    Some(json!({ "call": { "id": id, "name": name, "args": args } }))
                }
                Item::Result { id, parts, .. } => {
                    Some(json!({ "result": { "id": id, "text": text_of(parts) } }))
                }
                Item::Thought(_) => None,
            })
            .collect();
        let body = json!({ "log": log, "effort": request.effort, "tools": request.tools.len() });
        (format!("/talk/{model}"), body)
    }

    fn reader(&self) -> Box<dyn Reader> {
        struct Talk;
        impl Reader for Talk {
            fn event(&mut self, _: Option<&str>, data: &str) -> Vec<Delta> {
                let event: Value = serde_json::from_str(data).unwrap_or_default();
                if let Some(text) = event["say"].as_str() {
                    return vec![Delta::Text(text.into())];
                }
                if let Some(call) = event.get("use") {
                    return vec![Delta::Call {
                        id: call["id"].as_str().unwrap_or_default().into(),
                        name: call["tool"].as_str().unwrap_or_default().into(),
                        args: call["with"].clone(),
                    }];
                }
                match event["done"].as_str() {
                    Some("calls") => vec![Delta::Ended(Stop::Calls)],
                    Some(_) => vec![Delta::Ended(Stop::Done)],
                    None => Vec::new(),
                }
            }
        }
        Box::new(Talk)
    }
}

#[test]
fn a_maker_ilo_has_no_adapter_for_is_one_wire_and_runs_a_whole_conversation() {
    let stand = stand(vec![
        Answer::Send({
            let listing = json!({ "models": [
                { "key": "fake-1", "title": "Fake One", "window": 64000, "levels": ["quick", "deep"] },
            ] })
            .to_string();
            format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{listing}",
                listing.len()
            )
        }),
        events(&[
            json!({ "say": "Reading the page." }),
            json!({ "use": { "id": "u1", "tool": "read_page", "with": { "tab": 3 } } }),
            json!({ "done": "calls" }),
        ]),
        events(&[
            json!({ "say": "It says hello." }),
            json!({ "done": "stop" }),
        ]),
    ]);
    let endpoint = Arc::new(endpoint(&stand));
    let listed = http::list(&FAKE, &endpoint).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].id.as_str(), listed[0].name.as_str()),
        ("fake-1", "Fake One")
    );
    assert_eq!(listed[0].caps.efforts, ["quick", "deep"]);
    assert_eq!(listed[0].caps.context, 64000);

    let remote = Remote::new(&FAKE, endpoint, listed[0].clone());
    let tool = Tool {
        name: "read_page".into(),
        description: "Reads a tab.".into(),
        schema: json!({ "type": "object" }),
    };
    let mut turns = Turns::new(
        remote.caps().clone(),
        "Work in the browser.".into(),
        vec![tool],
        Some("deep".into()),
        1000,
    );
    let (sender, mut deltas) = mpsc::unbounded();
    let (mut outs, mut ran) = (Vec::new(), Vec::new());
    let mut steps: VecDeque<Step> = turns
        .say(vec![Part::Text("What does tab 3 say?".into())], false)
        .into();
    let ended = loop {
        let Some(step) = steps.pop_front() else {
            let (turn, delta) = futures::executor::block_on(deltas.next()).unwrap();
            steps.extend(turns.delta(turn, delta, Instant::now()));
            continue;
        };
        match step {
            Step::Model { turn, request } => remote.turn(turn, request, sender.clone()),
            Step::Run { id, name, args } => {
                ran.push((name, args));
                steps.extend(turns.result(&id, vec![Part::Text("hello".into())], false));
            }
            Step::Out(out) => outs.push(out),
            Step::Cancel(turn) => panic!("cancelled turn {turn}"),
            Step::Ended(why) => break why,
        }
    };
    assert_eq!(ended, None);
    assert_eq!(ran, [("read_page".to_string(), json!({ "tab": 3 }))]);
    assert_eq!(
        outs,
        [
            Out::Writing(String::new()),
            Out::Writing("Reading the page.".into()),
            Out::Said("Reading the page.".into()),
            Out::Calling,
            Out::Writing(String::new()),
            Out::Writing("It says hello.".into()),
            Out::Said("It says hello.".into()),
        ]
    );
    let seen = stand.seen.lock().unwrap();
    assert!(
        seen[0].head.starts_with("get /catalog "),
        "{}",
        seen[0].head
    );
    assert!(
        seen[1].head.starts_with("post /talk/fake-1 "),
        "{}",
        seen[1].head
    );
    assert!(seen[1].head.contains(&format!("x-fake-key: {KEY}")));
    let second: Value = serde_json::from_str(&seen[2].body).unwrap();
    assert_eq!(second["effort"], "deep");
    assert_eq!(
        second["log"].as_array().unwrap()[1..],
        [
            json!({ "model": "Reading the page." }),
            json!({ "call": { "id": "u1", "name": "read_page", "args": { "tab": 3 } } }),
            json!({ "result": { "id": "u1", "text": "hello" } }),
        ]
    );
}

#[test]
fn each_status_says_why_a_turn_failed() {
    let message = json!({ "error": { "message": "Unknown tool" } }).to_string();
    for (answer, failure) in [
        (status(401, "", ""), Failure::Refused),
        (status(403, "", ""), Failure::Refused),
        (status(402, "", ""), Failure::Credit),
        (status(404, "", ""), Failure::Withdrawn),
        (
            status(400, "", &message),
            Failure::Other("Unknown tool".into()),
        ),
    ] {
        let stand = stand(vec![answer]);
        assert_eq!(turn(&FAKE, &stand), [Delta::Failed(failure)]);
        assert_eq!(
            stand.seen.lock().unwrap().len(),
            1,
            "a refusal isn't tried again"
        );
    }
}

#[test]
fn a_limit_says_until_when_its_maker_says() {
    let stand = stand(vec![status(429, "retry-after: 30\r\n", "")]);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let [Delta::Failed(Failure::Limit(Some(until)))] = turn(&FAKE, &stand)[..] else {
        panic!("not a limit with its time");
    };
    assert!((now + 29..=now + 31).contains(&until));
}

#[test]
fn a_busy_maker_is_tried_twice_more_quietly_before_its_turn_fails() {
    let stand = stand(vec![
        status(529, "", ""),
        status(503, "", ""),
        status(500, "", ""),
    ]);
    assert_eq!(turn(&FAKE, &stand), [Delta::Failed(Failure::Busy)]);
    assert_eq!(stand.seen.lock().unwrap().len(), 3);
}

#[test]
fn a_maker_busy_once_streams_on_its_retry_as_if_it_never_was() {
    let stand = stand(vec![
        status(529, "", ""),
        events(&[json!({ "say": "Hi" }), json!({ "done": "stop" })]),
    ]);
    assert_eq!(
        turn(&FAKE, &stand),
        [Delta::Text("Hi".into()), Delta::Ended(Stop::Done)]
    );
}

#[test]
fn a_local_server_with_no_answer_in_time_is_never_sent_the_turn_twice() {
    let stand = stand(vec![Answer::Hang, Answer::Hang, Answer::Hang]);
    let start = Instant::now();
    assert_eq!(
        turn(&FAKE, &stand),
        [Delta::Failed(Failure::Other(http::offline(&stand.base)))]
    );
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(
        stand.seen.lock().unwrap().len(),
        1,
        "a local turn is never re-sent"
    );
}

#[test]
fn an_offline_local_server_says_so_and_nothing_goes_to_the_cloud() {
    let cloud = stand(vec![events(&[json!({ "done": "stop" })])]);
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let offline = Stand {
        base: format!("http://127.0.0.1:{port}/v1"),
        seen: Arc::new(Mutex::new(Vec::new())),
    };
    let [Delta::Failed(Failure::Other(why))] = &turn(&FAKE, &offline)[..] else {
        panic!("not an offline message");
    };
    assert!(
        why.contains(&format!("127.0.0.1:{port}")) && why.contains("didn’t respond"),
        "{why}"
    );
    assert!(
        cloud.seen.lock().unwrap().is_empty(),
        "no fallback to another provider"
    );
    assert!(http::local("http://localhost:11434/v1") && http::local("http://[::1]:1234"));
    assert!(!http::local("https://api.openai.com") && !http::local("http://127.0.0.1.example.org"));
}

#[test]
fn a_limit_is_never_retried_and_reads_its_wait_from_every_place_makers_put_it() {
    let gemini = json!({ "error": { "code": 429, "details": [
        { "@type": "type.googleapis.com/google.rpc.QuotaFailure" },
        { "@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "37.2s" },
    ] } })
    .to_string();
    for (answer, wait) in [
        (status(429, "retry-after: 30\r\n", ""), Some(30)),
        (status(429, "retry-after-ms: 1500\r\n", ""), Some(2)),
        (status(429, "", &gemini), Some(38)),
        (status(429, "retry-after: soon\r\n", ""), None),
        (
            status(429, "retry-after: Wed, 21 Oct 2015 07:28:00 GMT\r\n", ""),
            Some(0),
        ),
        (
            status(
                429,
                "x-ratelimit-remaining-requests: 0\r\nx-ratelimit-reset-requests: 1m3s12ms\r\n",
                "",
            ),
            Some(64),
        ),
        (
            status(
                429,
                "x-ratelimit-remaining-tokens: 1\r\nx-ratelimit-reset-tokens: 5m\r\n",
                "",
            ),
            None,
        ),
        (
            status(
                429,
                "x-ratelimit-remaining-tokens: 0\r\nx-ratelimit-reset-tokens: 1hour\r\n",
                "",
            ),
            None,
        ),
    ] {
        let stand = stand(vec![answer, events(&[json!({ "done": "stop" })])]);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let [Delta::Failed(Failure::Limit(until))] = turn(&FAKE, &stand)[..] else {
            panic!("not a limit");
        };
        match (until, wait) {
            (Some(until), Some(wait)) => assert!((now + wait..=now + wait + 1).contains(&until)),
            (until, wait) => assert_eq!(until, wait),
        }
        assert_eq!(
            stand.seen.lock().unwrap().len(),
            1,
            "a limit isn't sent again"
        );
    }
}

#[test]
fn a_retired_model_is_withdrawn_whatever_status_its_server_uses() {
    let retired = json!({ "error": { "message": "The model `old` does not exist", "code": "model_not_found" } })
        .to_string();
    for code in [400, 404] {
        let stand = stand(vec![
            status(code, "", &retired),
            events(&[json!({ "done": "stop" })]),
        ]);
        assert_eq!(turn(&FAKE, &stand), [Delta::Failed(Failure::Withdrawn)]);
        assert_eq!(stand.seen.lock().unwrap().len(), 1);
    }
}

#[test]
fn a_stream_that_breaks_off_fails_after_what_it_said_and_isnt_tried_again() {
    let stand = stand(vec![events(&[json!({ "say": "Half" })])]);
    assert_eq!(
        turn(&FAKE, &stand),
        [
            Delta::Text("Half".into()),
            Delta::Failed(Failure::Unreachable)
        ]
    );
    assert_eq!(stand.seen.lock().unwrap().len(), 1);
}

#[test]
fn a_redirect_is_never_followed_with_the_key() {
    let elsewhere = stand(vec![events(&[json!({ "done": "stop" })])]);
    let location = format!("location: {}/talk/m\r\n", elsewhere.base);
    let stand = stand(vec![status(307, &location, "")]);
    assert_eq!(
        turn(&FAKE, &stand),
        [Delta::Failed(Failure::Other(String::new()))]
    );
    assert!(elsewhere.seen.lock().unwrap().is_empty());
}

#[test]
fn a_key_is_never_printed_even_where_its_maker_repeats_it() {
    let message = json!({ "error": { "message": format!("Bad key {KEY}") } }).to_string();
    let stand = stand(vec![status(400, "", &message)]);
    assert_eq!(
        turn(&FAKE, &stand),
        [Delta::Failed(Failure::Other("Bad key …".into()))]
    );
    let key = Key::new(KEY.into());
    assert!(!format!("{key:?} {:?}", endpoint(&stand)).contains("secret"));
    assert_eq!(key.last4(), "1234");
}

#[test]
fn each_directory_uses_only_its_own_header_and_keeps_keys_out_of_the_catalogue() {
    let listings: [(&dyn Wire, &str, Value, &str); 4] = [
        (
            &openai::OpenAi,
            "authorization: bearer ",
            json!({"data":[
                {"id":"gpt-4o"}, {"id":format!("gpt-{KEY}")}
            ]}),
            "gpt-4o",
        ),
        (
            &anthropic::Anthropic,
            "x-api-key: ",
            json!({"data":[
                {"id":"claude-sonnet-4-5"}, {"id":"claude-other","display_name":KEY}
            ]}),
            "claude-sonnet-4-5",
        ),
        (
            &gemini::Gemini,
            "x-goog-api-key: ",
            json!({"models":[
                {"name":"models/gemini-2.5-pro","supportedGenerationMethods":["generateContent"]},
                {"name":format!("models/gemini-{KEY}"),"supportedGenerationMethods":["generateContent"]}
            ]}),
            "gemini-2.5-pro",
        ),
        (
            &Compat,
            "authorization: bearer ",
            json!({"data":[
                {"id":"local-model"}, {"id":"other","name":format!("Echo {KEY}")}
            ]}),
            "local-model",
        ),
    ];
    for (wire, header, response, expected) in listings {
        let server = stand(vec![status(200, "", &response.to_string())]);
        let models = http::list(wire, &endpoint(&server)).unwrap();
        assert_eq!(models.len(), 1, "{}", wire.maker());
        assert_eq!(models[0].id, expected);
        let seen = server.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0]
                .head
                .starts_with(&format!("get {} ", wire.listing().to_lowercase()))
        );
        assert_eq!(seen[0].head.matches(KEY).count(), 1);
        assert!(
            seen[0]
                .head
                .lines()
                .any(|line| line == format!("{header}{KEY}"))
        );
        assert!(seen[0].body.is_empty());
    }
}

#[test]
fn server_sent_events_end_at_a_blank_line_or_the_close() {
    let mut sse = Sse::default();
    let mut read = |line: &str| sse.line(line);
    assert_eq!(read(": a comment\r\n"), None);
    assert_eq!(read("event: delta\r\n"), None);
    assert_eq!(read("data: {\"a\":\n"), None);
    assert_eq!(read("data:1}\n"), None);
    assert_eq!(
        read("\r\n"),
        Some((Some("delta".into()), "{\"a\":\n1}".into()))
    );
    assert_eq!(read("\n"), None);
    assert_eq!(read("data: last"), None);
    assert_eq!(sse.finish(), Some((None, "last".into())));
}

#[test]
fn compat_lists_what_a_gateway_says_of_each_model_and_assumes_the_rest() {
    let listing = json!({ "data": [
        { "id": "vendor/big", "name": "Big", "context_length": 200000,
          "supported_parameters": ["tools", "reasoning", "structured_outputs"],
          "architecture": { "input_modalities": ["text", "image"] } },
        { "id": "vendor/chat", "supported_parameters": ["temperature"] },
        { "id": "llama3.2:3b", "object": "model" },
    ] });
    let listed = Compat.models(&listing);
    assert_eq!(listed[0].name, "Big");
    assert_eq!(
        listed[0].caps,
        Caps {
            images_in: true,
            structured: true,
            thinking: Thinking::Summaries,
            ..Caps::plain(200000)
        }
    );
    assert!(
        !listed[1].caps.tools,
        "a model whose listing names no tools is chat only"
    );
    assert_eq!(listed[2].name, "llama3.2:3b");
    assert_eq!(listed[2].caps, Caps::plain(8192));
}

#[test]
fn compat_sends_calls_with_what_was_said_before_them_and_pictures_after_the_results() {
    let mut request = ask("Compare");
    request.effort = Some("low".into());
    request.tools = vec![Tool {
        name: "read".into(),
        description: "Reads a tab.".into(),
        schema: json!({ "type": "object" }),
    }];
    request.items.extend([
        Item::Thought(Signed {
            maker: "anthropic".into(),
            text: "t".into(),
            signature: "s".into(),
        }),
        Item::Said("Reading both.".into()),
        Item::Call {
            id: "a".into(),
            name: "read".into(),
            args: json!({ "tab": 1 }),
        },
        Item::Call {
            id: "b".into(),
            name: "read".into(),
            args: json!({ "tab": 2 }),
        },
        Item::Result {
            id: "a".into(),
            parts: vec![Part::Text("one".into())],
            error: false,
        },
        Item::Result {
            id: "b".into(),
            parts: vec![
                Part::Text("two".into()),
                Part::Image {
                    media: "image/png".into(),
                    base64: "AAAA".into(),
                },
            ],
            error: false,
        },
    ]);
    let (path, body) = Compat.call("local", &request);
    assert_eq!(path, "/chat/completions");
    assert_eq!(body["reasoning_effort"], "low");
    assert_eq!(body["tools"][0]["function"]["name"], "read");
    assert_eq!(
        body["messages"],
        json!([
            { "role": "system", "content": "Work in the browser." },
            { "role": "user", "content": "Compare" },
            { "role": "assistant", "content": "Reading both.", "tool_calls": [
                { "id": "a", "type": "function", "function": { "name": "read", "arguments": "{\"tab\":1}" } },
                { "id": "b", "type": "function", "function": { "name": "read", "arguments": "{\"tab\":2}" } },
            ] },
            { "role": "tool", "tool_call_id": "a", "content": "one" },
            { "role": "tool", "tool_call_id": "b", "content": "two" },
            { "role": "user", "content": [
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } },
            ] },
        ])
    );
}

#[test]
fn compat_streams_text_thinking_and_calls_whole_at_the_end() {
    let stand = stand(vec![Answer::Send(format!(
        "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{}",
        [
            json!({ "choices": [{ "delta": { "reasoning_content": "Hm." } }] }),
            json!({ "choices": [{ "delta": { "content": "Open" } }] }),
            json!({ "choices": [{ "delta": { "tool_calls": [
                { "index": 0, "id": "c0", "function": { "name": "open", "arguments": "{\"url\":" } },
            ] } }] }),
            json!({ "choices": [{ "delta": { "tool_calls": [
                { "index": 0, "function": { "arguments": "\"a.com\"}" } },
                { "index": 1, "function": { "name": "read", "arguments": "" } },
            ] } }] }),
            json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
            json!({ "choices": [], "usage": { "prompt_tokens": 12, "completion_tokens": 3 } }),
        ]
        .iter()
        .map(|chunk| format!("data: {chunk}\n\n"))
        .collect::<String>()
            + "data: [DONE]\n\n"
    ))]);
    let deltas = turn(&Compat, &stand);
    let unnamed = match &deltas[4] {
        Delta::Call { id, .. } => id.clone(),
        other => panic!("not a call: {other:?}"),
    };
    assert_eq!(
        deltas,
        [
            Delta::Thinking("Hm.".into()),
            Delta::Text("Open".into()),
            Delta::Usage {
                input: 12,
                output: 3
            },
            Delta::Call {
                id: "c0".into(),
                name: "open".into(),
                args: json!({ "url": "a.com" })
            },
            Delta::Call {
                id: unnamed.clone(),
                name: "read".into(),
                args: json!({})
            },
            Delta::Ended(Stop::Calls),
        ]
    );
    assert!(unnamed.starts_with("call-"), "{unnamed}");
}

#[test]
fn compat_ends_at_the_close_where_a_server_sends_no_done() {
    let stand = stand(vec![events(&[
        json!({ "choices": [{ "delta": { "content": "Hi" } }] }),
        json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] }),
    ])]);
    assert_eq!(
        turn(&Compat, &stand),
        [Delta::Text("Hi".into()), Delta::Ended(Stop::Done)]
    );
}

fn read(wire: &dyn Wire, events: &[Value]) -> Vec<Delta> {
    let mut reader = wire.reader();
    let mut deltas: Vec<Delta> = events
        .iter()
        .flat_map(|event| reader.event(None, &event.to_string()))
        .collect();
    deltas.extend(reader.end());
    deltas
}

fn every_item(maker: &str, signature: &str) -> Request {
    let mut request = ask("Open a.com");
    request.thinking = true;
    request.effort = Some("high".into());
    request.tools = vec![Tool {
        name: "open".into(),
        description: "Opens a page.".into(),
        schema: json!({ "type": "object" }),
    }];
    request.items.extend([
        Item::Thought(Signed {
            maker: "elsewhere".into(),
            text: "not theirs".into(),
            signature: "x".into(),
        }),
        Item::Thought(Signed {
            maker: maker.into(),
            text: "Open it.".into(),
            signature: signature.into(),
        }),
        Item::Said("Opening.".into()),
        Item::Call {
            id: "c1".into(),
            name: "open".into(),
            args: json!({ "url": "a.com" }),
        },
        Item::Result {
            id: "c1".into(),
            parts: vec![Part::Text("opened".into())],
            error: false,
        },
        Item::User(vec![Part::Text("Then b.com".into())]),
    ]);
    request
}

#[test]
fn anthropic_lists_what_each_model_says_it_can_do() {
    let listing = json!({ "data": [
        { "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "max_input_tokens": 1000000,
          "capabilities": {
            "image_input": { "supported": true },
            "structured_outputs": { "supported": true },
            "thinking": { "supported": true, "types": { "adaptive": { "supported": true } } },
            "effort": { "supported": true, "low": { "supported": true }, "medium": { "supported": true },
                        "high": { "supported": true }, "xhigh": { "supported": true }, "max": { "supported": true } },
          } },
        { "id": "claude-haiku-4-5", "display_name": "Claude Haiku 4.5", "max_input_tokens": 200000,
          "capabilities": {
            "image_input": { "supported": true },
            "thinking": { "supported": true, "types": { "adaptive": { "supported": false } } },
            "effort": { "supported": false },
          } },
        { "id": "claude-opus-4-6", "display_name": "Claude Opus 4.6" },
    ] });
    let listed = anthropic::Anthropic.models(&listing);
    assert_eq!(listed[0].name, "Claude Opus 5.5");
    assert_eq!(
        listed[0].caps,
        Caps {
            images_in: true,
            structured: true,
            thinking: Thinking::Summaries,
            efforts: ["low", "medium", "high", "xhigh", "max"]
                .map(String::from)
                .to_vec(),
            ..Caps::plain(1_000_000)
        }
    );
    assert_eq!(listed[1].caps.thinking, Thinking::None);
    assert!(listed[1].caps.efforts.is_empty());
    assert_eq!(listed[2].caps.efforts, ["low", "medium", "high", "max"]);
    assert_eq!(listed[2].caps.context, 200_000);
}

#[test]
fn anthropic_sends_its_own_reasoning_back_and_one_message_per_side_marked_for_its_cache() {
    let (path, body) =
        anthropic::Anthropic.call("claude-opus-5-5", &every_item("anthropic", "sig"));
    assert_eq!(path, "/v1/messages");
    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(body["tools"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(
        body["thinking"],
        json!({ "type": "adaptive", "display": "summarized" })
    );
    assert_eq!(body["output_config"], json!({ "effort": "high" }));
    assert_eq!(
        body["messages"],
        json!([
            { "role": "user", "content": [{ "type": "text", "text": "Open a.com" }] },
            { "role": "assistant", "content": [
                { "type": "thinking", "thinking": "Open it.", "signature": "sig" },
                { "type": "text", "text": "Opening." },
                { "type": "tool_use", "id": "c1", "name": "open", "input": { "url": "a.com" } },
            ] },
            { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "c1", "is_error": false,
                  "content": [{ "type": "text", "text": "opened" }] },
                { "type": "text", "text": "Then b.com", "cache_control": { "type": "ephemeral" } },
            ] },
        ])
    );
}

#[test]
fn anthropic_streams_signed_reasoning_text_and_calls() {
    let deltas = read(
        &anthropic::Anthropic,
        &[
            json!({ "type": "message_start", "message": { "usage": { "input_tokens": 10, "cache_read_input_tokens": 90 } } }),
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "thinking" } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "Open it." } }),
            json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "signature_delta", "signature": "sig" } }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "content_block_start", "index": 1, "content_block": { "type": "text" } }),
            json!({ "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "Opening." } }),
            json!({ "type": "content_block_stop", "index": 1 }),
            json!({ "type": "content_block_start", "index": 2, "content_block": { "type": "tool_use", "id": "toolu_1", "name": "open" } }),
            json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "{\"url\":" } }),
            json!({ "type": "content_block_delta", "index": 2, "delta": { "type": "input_json_delta", "partial_json": "\"a.com\"}" } }),
            json!({ "type": "content_block_stop", "index": 2 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 30 } }),
            json!({ "type": "message_stop" }),
        ],
    );
    assert_eq!(
        deltas,
        [
            Delta::Thinking("Open it.".into()),
            Delta::Signed(Signed {
                maker: "anthropic".into(),
                text: "Open it.".into(),
                signature: "sig".into()
            }),
            Delta::Text("Opening.".into()),
            Delta::Call {
                id: "toolu_1".into(),
                name: "open".into(),
                args: json!({ "url": "a.com" })
            },
            Delta::Usage {
                input: 100,
                output: 30
            },
            Delta::Ended(Stop::Calls),
        ]
    );
    let busy = json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } });
    assert_eq!(
        read(&anthropic::Anthropic, &[busy]),
        [Delta::Failed(Failure::Busy)]
    );
}

#[test]
fn openai_lists_its_chat_models_alone() {
    let listing = json!({ "data": [
        { "id": "gpt-5" }, { "id": "gpt-4.1-mini" }, { "id": "o3" },
        { "id": "gpt-4o-realtime-preview" }, { "id": "text-embedding-3-large" }, { "id": "dall-e-3" },
    ] });
    let listed = openai::OpenAi.models(&listing);
    let ids: Vec<_> = listed.iter().map(|listed| listed.id.as_str()).collect();
    assert_eq!(ids, ["gpt-5", "gpt-4.1-mini", "o3"]);
    assert_eq!(listed[0].caps.efforts, ["minimal", "low", "medium", "high"]);
    assert_eq!(listed[0].caps.context, 400_000);
    assert_eq!(listed[1].caps.thinking, Thinking::None);
    assert_eq!(listed[1].caps.context, 1_047_576);
}

#[test]
fn openai_keeps_nothing_on_its_side_and_takes_its_reasoning_back_encrypted() {
    let signature = json!({ "id": "rs_1", "encrypted_content": "enc" }).to_string();
    let (path, body) = openai::OpenAi.call("gpt-5", &every_item("openai", &signature));
    assert_eq!(path, "/v1/responses");
    assert_eq!(body["store"], false);
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    assert_eq!(
        body["reasoning"],
        json!({ "summary": "auto", "effort": "high" })
    );
    assert_eq!(body["tools"][0]["name"], "open");
    assert_eq!(
        body["input"],
        json!([
            { "role": "user", "content": [{ "type": "input_text", "text": "Open a.com" }] },
            { "type": "reasoning", "id": "rs_1", "encrypted_content": "enc",
              "summary": [{ "type": "summary_text", "text": "Open it." }] },
            { "role": "assistant", "content": "Opening." },
            { "type": "function_call", "call_id": "c1", "name": "open", "arguments": "{\"url\":\"a.com\"}" },
            { "type": "function_call_output", "call_id": "c1", "output": "opened" },
            { "role": "user", "content": [{ "type": "input_text", "text": "Then b.com" }] },
        ])
    );
}

#[test]
fn openai_streams_summaries_text_and_calls() {
    let deltas = read(
        &openai::OpenAi,
        &[
            json!({ "type": "response.reasoning_summary_text.delta", "delta": "Open it." }),
            json!({ "type": "response.output_item.done", "item": {
                "type": "reasoning", "id": "rs_1", "encrypted_content": "enc",
                "summary": [{ "type": "summary_text", "text": "Open it." }] } }),
            json!({ "type": "response.output_text.delta", "delta": "Opening." }),
            json!({ "type": "response.output_item.done", "item": {
                "type": "function_call", "call_id": "call_1", "name": "open", "arguments": "{\"url\":\"a.com\"}" } }),
            json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 50, "output_tokens": 8 } } }),
        ],
    );
    let Delta::Signed(signed) = &deltas[1] else {
        panic!("no signed reasoning in {deltas:?}");
    };
    let kept: Value = serde_json::from_str(&signed.signature).unwrap();
    assert_eq!(kept, json!({ "id": "rs_1", "encrypted_content": "enc" }));
    assert_eq!(
        [&deltas[..1], &deltas[2..]].concat(),
        [
            Delta::Thinking("Open it.".into()),
            Delta::Text("Opening.".into()),
            Delta::Call {
                id: "call_1".into(),
                name: "open".into(),
                args: json!({ "url": "a.com" })
            },
            Delta::Usage {
                input: 50,
                output: 8
            },
            Delta::Ended(Stop::Calls),
        ]
    );
    let limit = json!({ "type": "response.failed", "response": { "error": { "code": "rate_limit_exceeded", "message": "Slow down" } } });
    assert_eq!(
        read(&openai::OpenAi, &[limit]),
        [Delta::Failed(Failure::Limit(None))]
    );
}

#[test]
fn gemini_lists_the_models_that_generate_and_what_they_think_with() {
    let listing = json!({ "models": [
        { "name": "models/gemini-3-pro", "displayName": "Gemini 3 Pro", "inputTokenLimit": 1048576,
          "supportedGenerationMethods": ["generateContent", "countTokens"], "thinking": true },
        { "name": "models/gemini-2.5-flash", "displayName": "Gemini 2.5 Flash", "inputTokenLimit": 1048576,
          "supportedGenerationMethods": ["generateContent"], "thinking": true },
        { "name": "models/gemini-embedding-001", "supportedGenerationMethods": ["embedContent"] },
    ] });
    let listed = gemini::Gemini.models(&listing);
    assert_eq!(listed.len(), 2);
    assert_eq!(
        (listed[0].id.as_str(), listed[0].name.as_str()),
        ("gemini-3-pro", "Gemini 3 Pro")
    );
    assert_eq!(listed[0].caps.efforts, ["low", "high"]);
    assert_eq!(listed[0].caps.context, 1_048_576);
    assert_eq!(listed[1].caps.thinking, Thinking::Summaries);
    assert!(listed[1].caps.efforts.is_empty());
}

#[test]
fn gemini_puts_its_signature_back_on_the_call_and_names_each_result() {
    let (path, body) = gemini::Gemini.call("gemini-3-pro", &every_item("gemini", "sig"));
    assert_eq!(
        path,
        "/v1beta/models/gemini-3-pro:streamGenerateContent?alt=sse"
    );
    assert_eq!(
        body["generationConfig"],
        json!({ "maxOutputTokens": 1000, "thinkingConfig": { "includeThoughts": true, "thinkingLevel": "high" } })
    );
    assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "open");
    assert_eq!(
        body["contents"],
        json!([
            { "role": "user", "parts": [{ "text": "Open a.com" }] },
            { "role": "model", "parts": [
                { "text": "Opening." },
                { "functionCall": { "name": "open", "args": { "url": "a.com" } }, "thoughtSignature": "sig" },
            ] },
            { "role": "user", "parts": [
                { "functionResponse": { "name": "open", "response": { "content": "opened" } } },
                { "text": "Then b.com" },
            ] },
        ])
    );
}

#[test]
fn gemini_gives_each_call_an_id_and_ends_at_the_close() {
    let deltas = read(
        &gemini::Gemini,
        &[
            json!({ "candidates": [{ "content": { "role": "model", "parts": [
                { "text": "Open it.", "thought": true },
            ] } }] }),
            json!({ "candidates": [{ "content": { "role": "model", "parts": [
                { "text": "Opening." },
                { "functionCall": { "name": "open", "args": { "url": "a.com" } }, "thoughtSignature": "sig" },
                { "functionCall": { "name": "open", "args": { "url": "b.com" } } },
            ] }, "finishReason": "STOP" }],
              "usageMetadata": { "promptTokenCount": 40, "candidatesTokenCount": 9, "thoughtsTokenCount": 3 } }),
        ],
    );
    assert_eq!(
        deltas[..3],
        [
            Delta::Thinking("Open it.".into()),
            Delta::Text("Opening.".into()),
            Delta::Signed(Signed {
                maker: "gemini".into(),
                text: "Open it.".into(),
                signature: "sig".into()
            }),
        ]
    );
    let ids: Vec<&str> = deltas
        .iter()
        .filter_map(|delta| match delta {
            Delta::Call { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(
        ids.iter().all(|id| id.starts_with("call-")) && ids[0] != ids[1],
        "{ids:?}"
    );
    assert_eq!(
        deltas[deltas.len() - 2..],
        [
            Delta::Usage {
                input: 40,
                output: 12
            },
            Delta::Ended(Stop::Calls)
        ]
    );
}

#[test]
fn every_maker_is_called_at_its_own_address_over_tls() {
    let homes: Vec<_> = MAKERS
        .iter()
        .map(|wire| (wire.maker(), wire.home()))
        .collect();
    assert_eq!(
        homes,
        [
            ("anthropic", Some("https://api.anthropic.com")),
            ("openai", Some("https://api.openai.com")),
            ("gemini", Some("https://generativelanguage.googleapis.com")),
        ]
    );
    assert_eq!(
        Compat.home(),
        None,
        "a server on this computer is where the user says"
    );
}

#[test]
fn openai_reasoning_with_no_encrypted_content_is_not_kept() {
    let deltas = read(
        &openai::OpenAi,
        &[json!({ "type": "response.output_item.done", "item": {
            "type": "reasoning", "id": "rs_1", "encrypted_content": null,
            "summary": [{ "type": "summary_text", "text": "Open it." }] } })],
    );
    assert!(
        !deltas.iter().any(|delta| matches!(delta, Delta::Signed(_))),
        "{deltas:?}"
    );
    let signature = json!({ "id": "rs_1", "encrypted_content": null }).to_string();
    let (_, body) = openai::OpenAi.call("gpt-5", &every_item("openai", &signature));
    let reasoning =
        (body["input"].as_array().unwrap().iter()).any(|item| item["type"] == "reasoning");
    assert!(!reasoning, "{}", body["input"]);
}

#[test]
fn anthropic_sends_an_empty_result_with_no_empty_text() {
    let mut request = every_item("anthropic", "sig");
    for item in &mut request.items {
        if let Item::Result { parts, .. } = item {
            *parts = vec![Part::Text(String::new())];
        }
    }
    let (_, body) = anthropic::Anthropic.call("claude-opus-5-5", &request);
    let result = (body["messages"].as_array().unwrap().iter())
        .flat_map(|message| message["content"].as_array().unwrap())
        .find(|block| block["type"] == "tool_result")
        .unwrap()
        .clone();
    let empty = |block: &Value| block["type"] == "text" && block["text"] == "";
    assert!(
        !(result["content"].as_array().into_iter().flatten()).any(empty),
        "{result}"
    );
}

#[test]
fn anthropic_keeps_its_redacted_thinking_across_a_call() {
    let deltas = read(
        &anthropic::Anthropic,
        &[
            json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "redacted_thinking", "data": "opaque-1" } }),
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_stop" }),
        ],
    );
    let [Delta::Signed(signed), Delta::Ended(_)] = &deltas[..] else {
        panic!("{deltas:?}")
    };
    assert_eq!(signed.maker, "anthropic");
    let mut request = ask("Open a.com");
    request.items.push(Item::Thought(signed.clone()));
    request.items.push(Item::Call {
        id: "c1".into(),
        name: "open".into(),
        args: json!({}),
    });
    let (_, body) = anthropic::Anthropic.call("claude-opus-5-5", &request);
    assert_eq!(
        body["messages"][1]["content"][0],
        json!({ "type": "redacted_thinking", "data": "opaque-1" })
    );
}

#[test]
fn a_cancel_ends_a_quiet_stream_at_once() {
    let stand = stand(vec![Answer::Hold(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {\"say\": \"Hm\"}\n\n"
            .into(),
    )]);
    let listed = Listed {
        id: "m".into(),
        name: "M".into(),
        caps: Caps::plain(64000),
    };
    let remote = Remote::new(&FAKE, Arc::new(endpoint(&stand)), listed);
    let (sender, mut deltas) = mpsc::unbounded();
    remote.turn(1, ask("Hi"), sender);
    let (first, _) = futures::executor::block_on(deltas.next()).unwrap();
    assert_eq!(first, 1);
    let cancelled = Instant::now();
    remote.cancel(1);
    let (ended, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while futures::executor::block_on(deltas.next()).is_some() {}
        _ = ended.send(());
    });
    assert!(
        read.recv_timeout(Duration::from_secs(5)).is_ok(),
        "the stream went on after its cancel"
    );
    assert!(cancelled.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_step_with_no_calls_lists_its_tools_and_lets_none_be_called() {
    let mut request = every_item("anthropic", "sig");
    request.calls = false;
    let (_, body) = anthropic::Anthropic.call("claude-opus-5-5", &request);
    assert_eq!(body["tool_choice"], json!({ "type": "none" }));
    assert!(body["tools"].is_array());
    let (_, body) = openai::OpenAi.call("gpt-5", &request);
    assert_eq!(body["tool_choice"], "none");
    assert!(body["tools"].is_array());
    let (_, body) = Compat.call("m", &request);
    assert_eq!(body["tool_choice"], "none");
    assert!(body["tools"].is_array());
    let (_, body) = gemini::Gemini.call("gemini-3", &request);
    assert_eq!(
        body["toolConfig"],
        json!({ "functionCallingConfig": { "mode": "NONE" } })
    );
    request.calls = true;
    let (_, body) = anthropic::Anthropic.call("claude-opus-5-5", &request);
    assert!(body.get("tool_choice").is_none());
}

#[test]
fn transport_checks_the_daily_stop_before_retrying_a_busy_provider() {
    let server = stand(vec![status(503, "", ""), status(402, "", "")]);
    let endpoint = endpoint(&server);
    let cancel = http::Cancel::new(endpoint.patience);
    let records = Arc::new(Mutex::new(Vec::new()));
    let record = records.clone();
    let meter: meter::Meter = Arc::new(move || {
        if !record.lock().unwrap().is_empty() {
            return Err("daily stop");
        }
        let record = record.clone();
        Ok(Some(Box::new(move |report| {
            record.lock().unwrap().push(report)
        })))
    });
    let outcome = http::stream_metered(
        &FAKE,
        &endpoint,
        "m",
        &ask("Hi"),
        &cancel,
        Some(&meter),
        &mut |_| panic!("blocked"),
    );
    assert_eq!(outcome, Err("daily stop"));
    assert_eq!(server.seen.lock().unwrap().len(), 1);
    assert_eq!(*records.lock().unwrap(), [meter::Report::default()]);
}

#[test]
fn provider_limits_are_reported_exactly_once_before_delivering_the_error() {
    let server = stand(vec![
        status(402, "", ""),
        status(429, "retry-after: 60\r\n", ""),
    ]);
    let endpoint = endpoint(&server);
    let records = Arc::new(Mutex::new(Vec::new()));
    let record = records.clone();
    let meter: meter::Meter = Arc::new(move || {
        let record = record.clone();
        Ok(Some(Box::new(move |report| {
            record.lock().unwrap().push(report)
        })))
    });
    for notice in [meter::Notice::Credit, meter::Notice::Rate] {
        let cancel = http::Cancel::new(endpoint.patience);
        http::stream_metered(
            &FAKE,
            &endpoint,
            "m",
            &ask("Hi"),
            &cancel,
            Some(&meter),
            &mut |delta| {
                assert!(matches!(delta, Delta::Failed(_)));
                assert_eq!(records.lock().unwrap().last().unwrap().notice, Some(notice));
            },
        )
        .unwrap();
    }
    assert_eq!(records.lock().unwrap().len(), 2);
}

#[test]
fn incomplete_or_overflowed_counts_are_never_reported_as_free() {
    for counts in [
        json!({"prompt_tokens":60}),
        json!({"prompt_tokens":4294967300u64,"completion_tokens":12}),
    ] {
        let deltas = read(&Compat, &[json!({"usage":counts,"choices":[]})]);
        assert!(!deltas.iter().any(|d| matches!(d, Delta::Usage { .. })));
    }
    assert_eq!(
        read(
            &openai::OpenAi,
            &[json!({"type":"response.completed","response":{"usage":{"input_tokens":34}}})]
        ),
        [Delta::Ended(Stop::Done)]
    );
    let deltas = read(
        &anthropic::Anthropic,
        &[
            json!({"type":"message_start","message":{"usage":{"input_tokens":4294967295u32,"cache_read_input_tokens":2}}}),
            json!({"type":"message_delta","usage":{"output_tokens":4}}),
            json!({"type":"message_stop"}),
        ],
    );
    assert_eq!(deltas, [Delta::Ended(Stop::Done)]);
    let deltas = read(
        &gemini::Gemini,
        &[
            json!({"usageMetadata":{"promptTokenCount":50,"candidatesTokenCount":4294967295u32,"thoughtsTokenCount":9}}),
        ],
    );
    assert!(!deltas.iter().any(|d| matches!(d, Delta::Usage { .. })));
}
