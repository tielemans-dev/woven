use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

const SECRET: &str = "synthetic-session-token";

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}
impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: String,
}
impl Reply {
    fn json(body: Value) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".into())],
            body: body.to_string(),
        }
    }
    fn empty(status: u16) -> Self {
        Self {
            status,
            headers: vec![],
            body: String::new(),
        }
    }
}
type Log = Arc<Mutex<Vec<Seen>>>;

fn serve(handler: impl Fn(&Seen) -> Reply + Send + 'static) -> (u16, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let log: Log = Arc::default();
    let seen = log.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let mut parts = line.split_whitespace();
            let (method, path) = (
                parts.next().unwrap_or_default().to_owned(),
                parts.next().unwrap_or_default().to_owned(),
            );
            let mut headers = Vec::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let l = line.trim_end();
                if l.is_empty() {
                    break;
                }
                if let Some((k, v)) = l.split_once(':') {
                    headers.push((k.trim().to_owned(), v.trim().to_owned()));
                }
            }
            let len = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.parse().ok())
                .unwrap_or(0);
            let mut body = vec![0; len];
            std::io::Read::read_exact(&mut reader, &mut body).unwrap();
            let request = Seen {
                method,
                path,
                headers,
                body: String::from_utf8(body).unwrap(),
            };
            let reply = handler(&request);
            seen.lock().unwrap().push(request);
            let mut out = format!(
                "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                reply.status,
                reply.body.len()
            );
            for (k, v) in reply.headers {
                out.push_str(&format!("{k}: {v}\r\n"));
            }
            out.push_str("\r\n");
            out.push_str(&reply.body);
            let _ = stream.write_all(out.as_bytes());
            let _ = stream.flush();
        }
    });
    (port, log)
}

fn gbrain(tool: impl Fn(&str, &Value) -> (bool, Value) + Send + 'static) -> (String, Log) {
    let (port, log) = serve(move |req| {
        if req.method == "DELETE" {
            return Reply::empty(200);
        }
        let body = req.json();
        match body["method"].as_str() {
            Some("initialize") => {
                let mut r = Reply::json(
                    json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"gbrain","version":"synthetic"}}}),
                );
                r.headers
                    .push(("Mcp-Session-Id", "synthetic-session".into()));
                r
            }
            Some("notifications/initialized") => Reply::empty(202),
            Some("tools/call") => {
                let name = body["params"]["name"].as_str().unwrap_or_default();
                let (error, result) = tool(name, &body["params"]["arguments"]);
                let packet = json!({"jsonrpc":"2.0","id":body["id"],"result":{"content":[{"type":"text","text":result.to_string()},{"type":"text","text":"[notice] synthetic"}],"isError":error}});
                if name == "get_page" {
                    Reply {
                        status: 200,
                        headers: vec![("Content-Type", "text/event-stream".into())],
                        body: format!("event: message\ndata: {packet}\n\n"),
                    }
                } else {
                    Reply::json(packet)
                }
            }
            _ => Reply::empty(400),
        }
    });
    (format!("http://127.0.0.1:{port}/mcp"), log)
}
fn page(slug: &str, revision: &str, content: &str) -> Value {
    json!({"slug":slug,"source_id":"notes","type":"concept","title":format!("Title {slug}"),"revision":revision,"content":content,"compiled_truth":content,"timeline":"","frontmatter":{},"tags":[],"chars":content.len()*2})
}
fn calls(log: &Log, tool: &str) -> Vec<Value> {
    log.lock()
        .unwrap()
        .iter()
        .map(Seen::json)
        .filter(|b| b["method"] == "tools/call" && b["params"]["name"] == tool)
        .map(|b| b["params"]["arguments"].clone())
        .collect()
}
fn idle() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn accepts_only_explicit_loopback_endpoints() {
    use Adapter::*;
    assert_eq!(
        address(GBrain, "http://localhost:3131/mcp").as_deref(),
        Ok("http://127.0.0.1:3131/mcp")
    );
    assert_eq!(
        address(GBrain, "http://[::1]:3131/mcp").as_deref(),
        Ok("http://[::1]:3131/mcp")
    );
    assert_eq!(
        address(Supermemory, "http://127.0.0.1:6767").as_deref(),
        Ok("http://127.0.0.1:6767")
    );
    assert_eq!(
        address(Supermemory, "http://LOCALHOST:6767/").as_deref(),
        Ok("http://127.0.0.1:6767")
    );
    for bad in [
        "https://127.0.0.1:3131/mcp",
        "http://127.0.0.1/mcp",
        "http://127.0.0.1:0/mcp",
        "http://127.0.0.2:3131/mcp",
        "http://example.com:3131/mcp",
        "http://user:pw@127.0.0.1:3131/mcp",
        "http://127.0.0.1:3131/mcp?x=1",
        "http://127.0.0.1:3131/mcp?",
        "http://127.0.0.1:3131/mcp#a",
        "http://127.0.0.1:3131/mcp/",
        "http://127.0.0.1:3131/",
        "http://127.0.0.1:3131/%6dcp",
        "http://localhost.:3131/mcp",
        "http://[::ffff:127.0.0.1]:3131/mcp",
        "file:///mcp",
        "",
    ] {
        assert_eq!(address(GBrain, bad), Err(ADDRESS), "{bad}");
    }
    for bad in [
        "http://127.0.0.1:6767/ns",
        "http://127.0.0.1:6767/mcp",
        "http://127.0.0.1",
        "http://127.0.0.1:6767?",
        "https://localhost:6767",
    ] {
        assert_eq!(address(Supermemory, bad), Err(ADDRESS), "{bad}");
    }
}

#[test]
fn accepts_only_simple_scopes() {
    for good in ["default", "user_123", "dept-x", "A1"] {
        assert!(valid_scope(good), "{good}");
    }
    for bad in [
        "",
        "__all__",
        "_hidden",
        "-x",
        "a/b",
        "..",
        "a.b",
        "*",
        "a*",
        "a b",
        "x".repeat(65).as_str(),
        "é",
    ] {
        assert!(!valid_scope(bad), "{bad}");
    }
}

#[test]
fn refuses_before_connecting_when_stopped_or_inputs_are_wrong() {
    let (addr, log) = gbrain(|_, _| (false, json!([])));
    assert_eq!(
        load(
            Adapter::GBrain,
            &addr,
            "notes",
            SECRET,
            &AtomicBool::new(true)
        ),
        Err(STOPPED)
    );
    assert_eq!(
        load(Adapter::GBrain, &addr, "__all__", SECRET, &idle()),
        Err(SCOPE)
    );
    assert_eq!(
        load(Adapter::GBrain, &addr, "notes", "", &idle()),
        Err(super::TOKEN)
    );
    assert_eq!(
        load(Adapter::GBrain, &addr, "notes", "has space", &idle()),
        Err(super::TOKEN)
    );
    assert_eq!(
        load(Adapter::Supermemory, &addr, "notes", SECRET, &idle()),
        Err(ADDRESS)
    );
    assert_eq!(
        load(
            Adapter::GBrain,
            &addr.replace("127.0.0.1", "localhost"),
            "notes",
            SECRET,
            &idle()
        ),
        Err(ADDRESS)
    );
    let doc = Document {
        id: "a".into(),
        title: "a".into(),
        text: "old".into(),
        revision: Some("r1".into()),
    };
    assert_eq!(
        replace(&addr, "notes", SECRET, &doc, "new", &AtomicBool::new(true)),
        Err(STOPPED)
    );
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn reads_gbrain_pages_and_skips_unsafe_ones() {
    let (addr, log) = gbrain(|tool, args| match tool {
        "list_pages" => {
            let mut rows:Vec<Value>=(0..33).map(|i|json!({"slug":format!("notes/p{i}"),"source_id":"notes","type":"concept","title":"t","updated_at":"x","updated_at_iso":"x"})).collect();
            rows[0]["slug"] = "_system/config".into();
            rows[1]["deleted_at"] = "2026-12-01".into();
            rows[2]["source_id"] = "other".into();
            (false, Value::Array(rows))
        }
        "get_page" => {
            let slug = args["slug"].as_str().unwrap();
            let mut p = page(
                slug,
                &format!("rev-{slug}"),
                &format!("---\ntitle: {slug}\n---\nBody of {slug}\n"),
            );
            match slug {
                "notes/p3" => p["quarantined"] = json!({"reason":"junk","body_omitted":false}),
                "notes/p4" => {
                    return (
                        true,
                        json!({"error":"page_not_found","code":"page_not_found","message":"gone"}),
                    );
                }
                "notes/p5" => p["frontmatter"]["visibility"] = "private".into(),
                "notes/p6" => p["resolved_slug"] = "notes/elsewhere".into(),
                "notes/p7" => p["file_held"] = json!({"fix":"repair"}),
                "notes/p8" => p["content"] = "bell\u{7}".into(),
                "notes/p9" => p["slug"] = "notes/other".into(),
                "notes/p10" => p["title"] = Value::Null,
                _ => {}
            }
            (false, p)
        }
        _ => (true, json!({"error":"unknown"})),
    });
    let snap = load(Adapter::GBrain, &addr, "notes", SECRET, &idle()).unwrap();
    assert!(snap.truncated);
    assert_eq!(snap.skipped, 10);
    assert_eq!(snap.documents.len(), 22);
    assert_eq!(
        snap.documents[0],
        Document {
            id: "notes/p10".into(),
            title: "notes/p10".into(),
            text: "---\ntitle: notes/p10\n---\nBody of notes/p10\n".into(),
            revision: Some("rev-notes/p10".into())
        }
    );
    assert_eq!(snap.documents[1].title, "Title notes/p11");
    assert_eq!(
        calls(&log, "list_pages"),
        vec![json!({"source_id":"notes","limit":33,"sort":"updated_desc"})]
    );
    let gets = calls(&log, "get_page");
    assert_eq!(gets.len(), 29);
    assert!(gets.iter().all(|a| a["source_id"] == "notes"
        && a["include_content"] == true
        && a.as_object().unwrap().len() == 3));
    assert!(gets.iter().all(|a| a["slug"] != "notes/p32"));
    let log = log.lock().unwrap();
    assert!(
        log.iter()
            .all(|r| r.header("Authorization") == Some("Bearer synthetic-session-token"))
    );
    assert!(log.iter().all(|r| r.path == "/mcp"));
    assert!(
        log.iter()
            .skip(1)
            .all(|r| r.header("Mcp-Session-Id") == Some("synthetic-session")
                && r.header("MCP-Protocol-Version") == Some("2025-06-18"))
    );
    assert_eq!(log.last().unwrap().method, "DELETE");
    assert_eq!(calls_named(&log[..], "put_page"), 0);
}
fn calls_named(log: &[Seen], tool: &str) -> usize {
    log.iter()
        .filter(|r| r.json()["params"]["name"] == tool)
        .count()
}

#[test]
fn discards_a_reply_that_echoes_the_token() {
    let (addr, _) = gbrain(|tool, args| match tool {
        "list_pages" => (false, json!([{"slug":"notes/a","source_id":"notes"}])),
        _ => (
            false,
            page(
                args["slug"].as_str().unwrap(),
                "r1",
                &format!("key {SECRET}"),
            ),
        ),
    });
    assert_eq!(
        load(Adapter::GBrain, &addr, "notes", SECRET, &idle()),
        Err(LEAK)
    );
}

#[test]
fn stops_between_gbrain_requests() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (addr, log) = gbrain(move |tool, args| match tool {
        "list_pages" => (
            false,
            json!([{"slug":"notes/a","source_id":"notes"},{"slug":"notes/b","source_id":"notes"}]),
        ),
        _ => {
            flag.store(true, Ordering::Release);
            (false, page(args["slug"].as_str().unwrap(), "r1", "text"))
        }
    });
    assert_eq!(
        load(Adapter::GBrain, &addr, "notes", SECRET, &cancel),
        Err(STOPPED)
    );
    assert_eq!(calls(&log, "get_page").len(), 1);
}

#[test]
fn refuses_gbrain_redirects_without_following() {
    let (port, log) = serve(|_| Reply {
        status: 307,
        headers: vec![("Location", "http://127.0.0.1:9/mcp".into())],
        body: String::new(),
    });
    let addr = format!("http://127.0.0.1:{port}/mcp");
    assert_eq!(
        load(Adapter::GBrain, &addr, "notes", SECRET, &idle()),
        Err("Redirects are blocked. Verify the final connector address.")
    );
    assert_eq!(log.lock().unwrap().len(), 1);
}

fn reviewed() -> Document {
    Document {
        id: "notes/plan".into(),
        title: "Plan".into(),
        text: "---\ntitle: Plan\n---\nold\n".into(),
        revision: Some("r1".into()),
    }
}
fn writer(current: &'static str, text: &'static str, put: fn() -> (bool, Value)) -> (String, Log) {
    gbrain(move |tool, args| match tool {
        "get_page" => (false, page(args["slug"].as_str().unwrap(), current, text)),
        "put_page" => put(),
        _ => (true, json!({})),
    })
}

#[test]
fn replaces_one_gbrain_page_at_the_reviewed_revision() {
    let (addr, log) = writer("r1", "---\ntitle: Plan\n---\nold\n", || {
        (
            false,
            json!({"request_id":"u","state":"committed","retry_after_ms":null,"revision":"r2","write_request":{"state":"committed"}}),
        )
    });
    assert_eq!(
        replace(
            &addr,
            "notes",
            SECRET,
            &reviewed(),
            "---\ntitle: Plan\n---\nnew\n",
            &idle()
        ),
        Ok(())
    );
    assert_eq!(
        calls(&log, "get_page"),
        vec![json!({"slug":"notes/plan","source_id":"notes","include_content":true})]
    );
    assert_eq!(
        calls(&log, "put_page"),
        vec![
            json!({"slug":"notes/plan","source_id":"notes","content":"---\ntitle: Plan\n---\nnew\n","expected_revision":"r1","wait_ms":10000})
        ]
    );
}

#[test]
fn refuses_to_replace_a_page_that_moved_on() {
    for (rev, text) in [
        ("r2", "---\ntitle: Plan\n---\nold\n"),
        ("r1", "---\ntitle: Plan\n---\nedited elsewhere\n"),
    ] {
        let (addr, log) = writer(rev, text, || (false, json!({"state":"committed"})));
        assert_eq!(
            replace(&addr, "notes", SECRET, &reviewed(), "new", &idle()),
            Err(CHANGED)
        );
        assert!(calls(&log, "put_page").is_empty());
    }
    let (addr, log) = gbrain(|tool, _| match tool {
        "get_page" => (true, json!({"code":"page_not_found"})),
        _ => (false, json!({"state":"committed"})),
    });
    assert_eq!(
        replace(&addr, "notes", SECRET, &reviewed(), "new", &idle()),
        Err(CHANGED)
    );
    assert!(calls(&log, "put_page").is_empty());
    let (addr, log) = writer("r1", "---\ntitle: Plan\n---\nold\n", || (false, json!({})));
    let mut unchecked = reviewed();
    unchecked.revision = None;
    assert_eq!(
        replace(&addr, "notes", SECRET, &unchecked, "new", &idle()),
        Err("Check this page again before editing it.")
    );
    assert_eq!(
        replace(
            &addr,
            "notes",
            SECRET,
            &reviewed(),
            &reviewed().text,
            &idle()
        ),
        Err("No changes to save.")
    );
    assert_eq!(
        replace(&addr, "notes", SECRET, &reviewed(), "bad\u{0}", &idle()),
        Err("Remove hidden or unsupported control characters before reviewing this page.")
    );
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn reports_each_put_page_outcome_once_without_retry() {
    let cases: [(fn() -> (bool, Value), Error); 5] = [
        (
            || {
                (
                    true,
                    json!({"error":"revision_conflict","code":"revision_conflict","message":"stale"}),
                )
            },
            CHANGED,
        ),
        (
            || {
                (
                    true,
                    json!({"error":"write_pending","code":"write_pending"}),
                )
            },
            PENDING,
        ),
        (
            || {
                (
                    false,
                    json!({"status":"pending","receipt":{"state":"queued"}}),
                )
            },
            PENDING,
        ),
        (
            || {
                (
                    true,
                    json!({"error":"permission_denied","code":"permission_denied"}),
                )
            },
            REFUSED,
        ),
        (|| (false, json!({"state":"failed"})), INVALID),
    ];
    for (put, want) in cases {
        let (addr, log) = writer("r1", "---\ntitle: Plan\n---\nold\n", put);
        assert_eq!(
            replace(&addr, "notes", SECRET, &reviewed(), "new", &idle()),
            Err(want)
        );
        assert_eq!(calls(&log, "put_page").len(), 1);
        assert!(calls(&log, "put_page")[0].get("force").is_none());
    }
}

fn supermemory(reply: impl Fn() -> Reply + Send + 'static) -> (String, Log) {
    let (port, log) = serve(move |_| reply());
    (format!("http://127.0.0.1:{port}"), log)
}

#[test]
fn reads_supermemory_documents_and_skips_unfinished_ones() {
    let (addr, log) = supermemory(|| {
        Reply::json(json!({
            "documents":[
                {"id":"doc_1","title":"Meeting notes","type":"text","content":"Q3 roadmap","system":{"status":"done","dreamingStatus":"done"}},
                {"id":"doc_2","title":null,"type":"text","content":"No title","system":{"status":"done"}},
                {"id":"doc_3","title":"Queued","content":"partial","system":{"status":"extracting"}},
                {"id":"doc_4","title":"Failed","content":"x","system":{"status":"failed"}},
                {"id":"doc_5","title":"Not extracted","content":null,"system":{"status":"done"}},
                {"id":"bad id","title":"Spaces","content":"x","system":{"status":"done"}},
                {"id":"wrong","namespace":"other","content":"Elsewhere","system":{"status":"done"}},
                {"id":"also_wrong","content":"Elsewhere","system":{"status":"done","namespace":"other"}},
                {"id":"hide","content":"Bad\u{202e}markup","system":{"status":"done"}}
            ],
            "chunks":[],"memories":[],
            "pagination":{"currentPage":1,"limit":100,"totalItems":250,"totalPages":3,"hasMore":true,"nextCursor":"eyJ2"}
        }))
    });
    let snap = load(Adapter::Supermemory, &addr, "team_notes", SECRET, &idle()).unwrap();
    assert_eq!(
        snap,
        Snapshot {
            documents: vec![
                Document {
                    id: "doc_1".into(),
                    title: "Meeting notes".into(),
                    text: "Q3 roadmap".into(),
                    revision: None
                },
                Document {
                    id: "doc_2".into(),
                    title: "doc_2".into(),
                    text: "No title".into(),
                    revision: None
                },
            ],
            truncated: true,
            skipped: 7
        }
    );
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].method.as_str(), log[0].path.as_str()),
        ("POST", "/ns/team_notes/list/documents?limit=100")
    );
    assert_eq!(
        log[0].header("Authorization"),
        Some("Bearer synthetic-session-token")
    );
    assert_eq!(log[0].json(), json!({"include":{"content":true}}));
}

#[test]
fn refuses_whole_replies_from_another_namespace() {
    let (addr, _) = supermemory(|| Reply::json(json!({"namespace":"other","documents":[]})));
    assert_eq!(
        load(Adapter::Supermemory, &addr, "team_notes", SECRET, &idle()),
        Err(INVALID)
    );
}

#[test]
fn reports_complete_supermemory_lists_as_not_truncated() {
    let (addr, _) = supermemory(|| {
        Reply::json(
            json!({"documents":[{"id":"d","title":"t","content":"c","system":{"status":"done"}}],"pagination":{"totalItems":1,"hasMore":false}}),
        )
    });
    assert_eq!(
        load(Adapter::Supermemory, &addr, "notes", SECRET, &idle()).map(|s| s.truncated),
        Ok(false)
    );
}

#[test]
fn refuses_unexpected_supermemory_replies() {
    let cases: [(fn() -> Reply, Error); 6] = [
        (|| Reply::empty(401), REJECTED_KEY),
        (
            || Reply {
                status: 308,
                headers: vec![("Location", "http://127.0.0.1:9/".into())],
                body: String::new(),
            },
            "Redirects are blocked. Use the server’s own local address.",
        ),
        (
            || Reply::empty(404),
            "This Supermemory server doesn’t offer document lists. Upgrade to supermemory-server 0.0.9 or later.",
        ),
        (
            || Reply {
                status: 200,
                headers: vec![("Content-Type", "text/html".into())],
                body: "<html>".into(),
            },
            INVALID,
        ),
        (
            || Reply::json(Value::String("x".repeat(4 * 1024 * 1024 + 1))),
            LARGE,
        ),
        (
            || {
                Reply::json(
                    json!({"documents":[{"id":"d","title":"t","content":SECRET,"system":{"status":"done"}}],"pagination":{}}),
                )
            },
            LEAK,
        ),
    ];
    for (reply, want) in cases {
        let (addr, log) = supermemory(reply);
        assert_eq!(
            load(Adapter::Supermemory, &addr, "notes", SECRET, &idle()),
            Err(want)
        );
        assert_eq!(log.lock().unwrap().len(), 1);
    }
}
