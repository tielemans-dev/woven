use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::model::tests::{Answer, Stand, events, stand};

fn local(stand: &Stand) -> LocalModel {
    LocalModel::new(&format!("{}/v1", stand.base), "qwen-local").unwrap()
}

fn said(text: &str) -> Value {
    json!({ "choices": [{ "delta": { "content": text } }] })
}

fn stop(reason: &str) -> Value {
    json!({ "choices": [{ "delta": {}, "finish_reason": reason }] })
}

fn status(code: u16, body: &str) -> Answer {
    Answer::Send(format!(
        "HTTP/1.1 {code} Status\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ))
}

fn ask(model: &LocalModel) -> Result<String, &'static str> {
    model.run(
        "Be brief.",
        "Say hi.",
        u32::MAX,
        PROBE,
        &model.cancel(PROBE),
    )
}

#[test]
fn only_plain_loopback_v1_addresses_are_allowed() {
    let fine = [
        ("http://127.0.0.1:8080/v1", "http://127.0.0.1:8080/v1"),
        ("http://127.0.0.1:8080/v1/", "http://127.0.0.1:8080/v1"),
        ("http://localhost:11434/v1", "http://127.0.0.1:11434/v1"),
        ("http://[::1]:1234/v1", "http://[::1]:1234/v1"),
    ];
    for (base, canonical) in fine {
        assert_eq!(
            LocalModel::new(base, "m").unwrap().base,
            canonical,
            "{base}"
        );
    }
    let refused = [
        "",
        "http://127.0.0.1/v1",
        "http://127.0.0.1:0/v1",
        "http://127.0.0.1:080/v1",
        "http://127.0.0.1:+80/v1",
        "http://127.0.0.1:70000/v1",
        "http://127.0.0.1:8080",
        "http://127.0.0.1:8080/",
        "http://127.0.0.1:8080/v2",
        "http://127.0.0.1:8080/v1/chat",
        "http://127.0.0.1:8080/v1?x=1",
        "http://127.0.0.1:8080/v1#x",
        "http://127.0.0.1:8080/%761",
        "https://127.0.0.1:8080/v1",
        "HTTP://127.0.0.1:8080/v1",
        "http://user@127.0.0.1:8080/v1",
        "http://user:pw@127.0.0.1:8080/v1",
        "http://127.0.0.1:8080@evil.test:80/v1",
        "http://evil.test@127.0.0.1:8080/v1",
        "http://127.1:8080/v1",
        "http://0x7f000001:8080/v1",
        "http://2130706433:8080/v1",
        "http://127.0.0.2:8080/v1",
        "http://0.0.0.0:8080/v1",
        "http://localhost.:8080/v1",
        "http://LOCALHOST:8080/v1",
        "http://localhost.evil.test:8080/v1",
        "http://[::ffff:127.0.0.1]:8080/v1",
        "http://[0:0:0:0:0:0:0:1]:8080/v1",
        "http://::1:8080/v1",
        "http://192.168.1.2:8080/v1",
        " http://127.0.0.1:8080/v1",
        "http://127.0.0.1:8080/v1 ",
        "http://127.0.0.1:8080\\v1",
        "file:///etc/passwd",
        "http://${HOST}:8080/v1",
        "http://~/v1",
    ];
    for base in refused {
        assert_eq!(LocalModel::new(base, "m").err(), Some(ADDRESS), "{base}");
    }
}

#[test]
fn model_names_are_short_visible_and_safe() {
    for name in [
        "llama3.1:8b",
        "Qwen/Qwen2.5-7B-Instruct",
        "model.gguf",
        "a@b+c_d",
        &"m".repeat(128),
    ] {
        assert_eq!(
            LocalModel::new("http://127.0.0.1:1/v1", name)
                .unwrap()
                .name(),
            name
        );
    }
    for name in [
        "",
        &"m".repeat(129),
        "has space",
        "quote\"",
        "new\nline",
        "zero\u{200B}width",
        "émoji",
        "back\\slash",
        "$HOME",
        "a<b>",
    ] {
        assert_eq!(
            LocalModel::new("http://127.0.0.1:1/v1", name).err(),
            Some(NAME),
            "{name:?}"
        );
    }
}

#[test]
fn one_post_to_the_exact_model_returns_its_text() {
    let stand = stand(vec![events(&[
        said("Hello"),
        said(" there."),
        stop("stop"),
    ])]);
    assert_eq!(ask(&local(&stand)).as_deref(), Ok("Hello there."));
    let seen = stand.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].head.starts_with("post /v1/chat/completions "),
        "{}",
        seen[0].head
    );
    assert!(!seen[0].head.contains("authorization"));
    let body: Value = serde_json::from_str(&seen[0].body).unwrap();
    assert_eq!(body["model"], "qwen-local");
    assert_eq!(body["max_tokens"], MAX_OUT);
    assert_eq!(body["stream"], true);
    assert_eq!(
        body["messages"],
        json!([
            { "role": "system", "content": "Be brief." },
            { "role": "user", "content": "Say hi." },
        ])
    );
    for absent in [
        "tools",
        "tool_choice",
        "response_format",
        "reasoning_effort",
    ] {
        assert!(body.get(absent).is_none(), "{absent}");
    }
}

#[test]
fn busy_and_broken_servers_get_no_retry_and_no_echo() {
    for code in [500, 503, 529, 429, 401, 400, 302] {
        let secret = "server-secret-detail";
        let body = json!({ "error": { "message": secret } }).to_string();
        let stand = stand(vec![
            status(code, &body),
            events(&[said("late"), stop("stop")]),
        ]);
        let result = ask(&local(&stand));
        assert_eq!(result, Err(SILENT), "{code}");
        assert_eq!(stand.seen.lock().unwrap().len(), 1, "{code}");
    }
}

#[test]
fn an_error_chunk_is_not_echoed() {
    let stand = stand(vec![events(&[
        json!({ "error": { "message": "server-secret-detail" } }),
    ])]);
    assert_eq!(ask(&local(&stand)), Err(SILENT));
}

#[test]
fn a_wrong_or_missing_model_is_reported_without_detail() {
    let body = json!({ "error": { "code": "model_not_found", "message": "no such model qwen" } })
        .to_string();
    let stand = stand(vec![status(404, &body)]);
    assert_eq!(ask(&local(&stand)), Err(MISSING));
    let stand_two = crate::model::tests::stand(vec![status(400, &body)]);
    assert_eq!(ask(&local(&stand_two)), Err(MISSING));
}

#[test]
fn tool_calls_are_refused_even_with_text() {
    let call = json!({ "choices": [{ "delta": { "tool_calls": [{
        "index": 0, "id": "c1", "function": { "name": "read", "arguments": "{}" },
    }] } }] });
    for finish in ["tool_calls", "stop"] {
        let stand = stand(vec![events(&[said("Sure."), call.clone(), stop(finish)])]);
        assert_eq!(ask(&local(&stand)), Err(TOOLS), "{finish}");
    }
}

#[test]
fn partial_replies_fail_closed() {
    let cut = stand(vec![events(&[said("Half an answ")])]);
    assert_eq!(ask(&local(&cut)), Err(SILENT));
    let no_stop = stand(vec![events(&[said("No reason")])]);
    assert_eq!(ask(&local(&no_stop)), Err(SILENT));
    let length = stand(vec![events(&[said("Trunc"), stop("length")])]);
    assert_eq!(ask(&local(&length)), Err(LONG));
    let empty = stand(vec![events(&[said("  "), stop("stop")])]);
    assert_eq!(ask(&local(&empty)), Err(UNSAFE));
}

#[test]
fn unsafe_or_oversized_output_is_refused() {
    let hidden = stand(vec![events(&[said("ok\u{200B}"), stop("stop")])]);
    assert_eq!(ask(&local(&hidden)), Err(UNSAFE));
    let tag = stand(vec![events(&[said("ok\u{E0041}"), stop("stop")])]);
    assert_eq!(ask(&local(&tag)), Err(UNSAFE));
    let bell = stand(vec![events(&[said("ok\u{7}"), stop("stop")])]);
    assert_eq!(ask(&local(&bell)), Err(UNSAFE));
    let fine = stand(vec![events(&[said("a\tb\r\nc ✓ 日本"), stop("stop")])]);
    assert_eq!(ask(&local(&fine)).as_deref(), Ok("a\tb\r\nc ✓ 日本"));
    let big = "x".repeat(OUTPUT / 2 + 1);
    let long = stand(vec![events(&[said(&big), said(&big), stop("stop")])]);
    assert_eq!(ask(&local(&long)), Err(LONG));
}

#[test]
fn an_unterminated_oversized_stream_line_cannot_be_followed_by_a_valid_answer() {
    let valid = format!("data: {}\n\ndata: {}\n\n", said("late"), stop("stop"));
    let body = format!(":{}\n\n{valid}", "x".repeat(4 * 1024 * 1024));
    let server = stand(vec![status(200, &body)]);
    assert!(ask(&local(&server)).is_err());
}

#[test]
fn bad_input_is_refused_before_any_request() {
    let stand = stand(vec![events(&[said("no"), stop("stop")])]);
    let model = local(&stand);
    let cancel = model.cancel(PROBE);
    let big = "x".repeat(INPUT + 1);
    for (instructions, prompt) in [
        ("ok", ""),
        (big.as_str(), "ok"),
        ("ok", big.as_str()),
        ("ok\u{0}", "ok"),
        ("ok", "\u{202E}ok"),
        ("ok", "a\u{FEFF}"),
    ] {
        assert_eq!(
            model.run(instructions, prompt, u32::MAX, PROBE, &cancel),
            Err(TEXT)
        );
    }
    assert!(
        model
            .run(
                &"x".repeat(INPUT),
                &"y".repeat(INPUT),
                u32::MAX,
                PROBE,
                &model.cancel(PROBE)
            )
            .is_ok()
    );
    assert_eq!(stand.seen.lock().unwrap().len(), 1);
}

#[test]
fn cancelling_stops_a_held_reply() {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
    let stand = stand(vec![Answer::Hold(format!(
        "{head}data: {}\n\n",
        said("partial")
    ))]);
    let model = local(&stand);
    let cancel = Arc::new(model.cancel(PROBE));
    let stopper = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stopper.cancel();
    });
    let started = Instant::now();
    assert_eq!(
        model.run("Be brief.", "Say hi.", u32::MAX, PROBE, &cancel),
        Err(STOPPED)
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_cancelled_handle_sends_nothing() {
    let stand = stand(vec![events(&[said("no"), stop("stop")])]);
    let model = local(&stand);
    let cancel = model.cancel(PROBE);
    cancel.cancel();
    assert_eq!(
        model.run("Be brief.", "Say hi.", u32::MAX, PROBE, &cancel),
        Err(STOPPED)
    );
    assert!(stand.seen.lock().unwrap().is_empty());
}

#[test]
fn an_unreachable_server_fails_once() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let model = LocalModel::new(&format!("http://127.0.0.1:{port}/v1"), "m").unwrap();
    assert_eq!(ask(&model), Err(SILENT));
    assert_eq!(model.available(), None);
}

#[test]
fn availability_needs_the_exact_model() {
    let listing = json!({ "data": [
        { "id": "qwen-local-large", "context_length": 1 },
        { "id": "qwen-local", "context_length": 32768 },
    ] })
    .to_string();
    let stand = stand(vec![status(200, &listing)]);
    assert_eq!(local(&stand).available(), Some(32768));
    let seen = stand.seen.lock().unwrap();
    assert!(
        seen[0].head.starts_with("get /v1/models "),
        "{}",
        seen[0].head
    );
    assert!(!seen[0].head.contains("authorization"));
    drop(seen);
    let other = json!({ "data": [{ "id": "Qwen-Local" }, { "id": "qwen-local " }] }).to_string();
    let wrong = crate::model::tests::stand(vec![status(200, &other)]);
    assert_eq!(local(&wrong).available(), None);
    let failing = crate::model::tests::stand(vec![status(500, &listing)]);
    assert_eq!(local(&failing).available(), None);
    let moved = crate::model::tests::stand(vec![Answer::Send(
        "HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/v1/models\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into(),
    )]);
    assert_eq!(local(&moved).available(), None);
}

#[test]
fn availability_gives_up_quickly() {
    let stand = stand(vec![Answer::Hang]);
    let started = Instant::now();
    assert_eq!(local(&stand).available(), None);
    assert!(started.elapsed() < PROBE + Duration::from_secs(1));
}

#[test]
fn small_context_reserves_space_for_the_prompt_and_the_chat_template() {
    assert_eq!(output_budget(512, "Hello", "Hi"), None);
    assert_eq!(output_budget(1024, "Hello", &"x".repeat(789)), Some(166));
    assert_eq!(output_budget(1024, "Hello", &"x".repeat(900)), None);
    let stand = stand(vec![events(&[said("Small."), stop("stop")])]);
    let model = local(&stand);
    let cancel = model.cancel(Duration::from_secs(600));
    assert_eq!(
        model
            .run(
                "Reply briefly",
                "Hi",
                1024,
                Duration::from_secs(600),
                &cancel
            )
            .as_deref(),
        Ok("Small.")
    );
    let seen = stand.seen.lock().unwrap();
    let body: Value = serde_json::from_str(&seen[0].body).unwrap();
    assert_eq!(body["max_tokens"], 256);
}
