use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

const ID: &str = "0123456789abcdef0123456789abcdef";
const TOKEN_VALUE: &str = "tok_ABCDEFGHIJKLMNOP1234";

#[derive(Debug)]
struct Seen {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}
impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

struct Fixture {
    port: u16,
    done: Arc<AtomicBool>,
    thread: Option<JoinHandle<Vec<Seen>>>,
}
impl Fixture {
    fn new(replies: Vec<Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let thread = std::thread::spawn(move || {
            let mut replies = replies.into_iter();
            let mut seen = Vec::new();
            loop {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(5)))
                            .unwrap();
                        let mut stream = stream;
                        if let Some(request) = read_request(&mut stream) {
                            seen.push(request);
                        }
                        if let Some(reply) = replies.next() {
                            let _ = stream.write_all(&reply);
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop.load(Ordering::SeqCst) {
                            return seen;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => return seen,
                }
            }
        });
        Self {
            port,
            done,
            thread: Some(thread),
        }
    }
    fn base(&self, folder: &str) -> String {
        format!("http://127.0.0.1:{}/{folder}/", self.port)
    }
    fn finish(mut self) -> Vec<Seen> {
        self.done.store(true, Ordering::SeqCst);
        self.thread.take().unwrap().join().unwrap()
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut data = Vec::new();
    let mut byte = [0u8; 1];
    while !data.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        data.push(byte[0]);
    }
    let head = String::from_utf8(data).ok()?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter(|l| !l.is_empty())
        .filter_map(|l| {
            l.split_once(':')
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        })
        .collect();
    let length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    stream.read_exact(&mut body).ok()?;
    Some(Seen {
        method,
        path,
        headers,
        body,
    })
}

fn reply(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
    {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

fn text(body: &[u8]) -> Vec<u8> {
    reply(
        "200 OK",
        &[("Content-Type", "text/plain; charset=utf-8")],
        body,
    )
}
fn created() -> Vec<u8> {
    reply("201 Created", &[("Set-Cookie", "session=abc; Path=/")], b"")
}

const BODY: &[u8] = "Task snapshot\n- step one ✓\n".as_bytes();

fn publish_with(replies: Vec<Vec<u8>>, bytes: &[u8]) -> (Result<(), Error>, Vec<Seen>) {
    let fixture = Fixture::new(replies);
    let result = publish(
        &fixture.base("w"),
        &fixture.base("p"),
        ID,
        TOKEN_VALUE,
        bytes,
    );
    (result, fixture.finish())
}

fn revoke_with(replies: Vec<Vec<u8>>) -> (Result<(), Error>, Vec<Seen>) {
    let fixture = Fixture::new(replies);
    let result = revoke(&fixture.base("w"), &fixture.base("p"), ID, TOKEN_VALUE);
    (result, fixture.finish())
}

#[test]
fn base_canonicalizes_safe_folders() {
    assert_eq!(
        base("https://paste.example.org/u/snaps"),
        Ok("https://paste.example.org/u/snaps/".into())
    );
    assert_eq!(
        base("HTTPS://Paste.Example.ORG:443/A_b-c.d~e/"),
        Ok("https://paste.example.org/A_b-c.d~e/".into())
    );
    assert_eq!(
        base("https://paste.example.org"),
        Ok("https://paste.example.org/".into())
    );
    assert_eq!(
        base("https://paste.example.org:8443/x/"),
        Ok("https://paste.example.org:8443/x/".into())
    );
    assert_eq!(
        base("https://203.0.113.9/x"),
        Ok("https://203.0.113.9/x/".into())
    );
    assert_eq!(
        base("https://[2001:db8::1]/x/"),
        Ok("https://[2001:db8::1]/x/".into())
    );
    assert_eq!(
        base("http://127.0.0.1:8080/s"),
        Ok("http://127.0.0.1:8080/s/".into())
    );
    assert_eq!(
        base("http://127.0.0.1:80/s/"),
        Ok("http://127.0.0.1/s/".into())
    );
    assert_eq!(base("http://[::1]:9000/"), Ok("http://[::1]:9000/".into()));
}

#[test]
fn base_rejects_unsafe_addresses() {
    let long = format!("https://example.org/{}/", "a".repeat(600));
    for raw in [
        "",
        "notaurl",
        "example.org/x",
        "ftp://example.org/",
        "https://",
        "https:///x",
        "https://:443/",
        "http://example.org/",
        "http://localhost/",
        "http://127.0.0.2/",
        "http://0.0.0.0/",
        "http://[::2]/",
        "http://127.1/",
        "https://0x7f.0.0.1/",
        "https://1.2.3/",
        "https://2130706433/",
        "https://[::ffff:127.0.0.1]/",
        "https://user@example.org/",
        "https://user:pw@example.org/",
        "https://example.org/x?y=1",
        "https://example.org/x#f",
        "https://example.org/./x/",
        "https://example.org/a/../b/",
        "https://example.org/..",
        "https://example.org//x/",
        "https://example.org/a//b/",
        "https://example.org/a%2Fb/",
        "https://example.org/%2e%2e/",
        "https://example.org\\x/",
        "https://example.org/a\\b/",
        "https://example.org/a b/",
        "https://example.org/a\tb/",
        "https://example.org/a\n/",
        "https://exämple.org/",
        "https://example.org./",
        "https://-a.example.org/",
        "https://a_b.example.org/",
        "https://example.org:0/",
        "https://example.org:65536/",
        "https://example.org:080/",
        "https://example.org:/",
        "https://example.org:443:443/",
        "https://example.org/a;b/",
        "https://example.org/a:b/",
        "https://[::1/",
        "https://[::1]x/",
        "https://[0:0:0:0:0:0:0:1]/",
        "javascript://example.org/",
        "https:example.org/",
        long.as_str(),
    ] {
        assert!(base(raw).is_err(), "accepted {raw:?}");
    }
}

#[test]
fn link_requires_canonical_base_and_hex_id() {
    assert_eq!(
        link("https://paste.example.org/s/", ID),
        Ok(format!("https://paste.example.org/s/{ID}.txt"))
    );
    assert_eq!(link("https://paste.example.org/s", ID), Err(CANONICAL));
    assert_eq!(link("HTTPS://paste.example.org/s/", ID), Err(CANONICAL));
    assert_eq!(link("https://paste.example.org/s/?x", ID), Err(EXTRAS));
    for id in [
        "",
        "0123456789ABCDEF0123456789ABCDEF",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789abcdef0123456789abcdeg",
        "../23456789abcdef0123456789abcdef",
    ] {
        assert_eq!(
            link("https://paste.example.org/s/", id),
            Err(BAD_ID),
            "accepted {id:?}"
        );
    }
}

#[test]
fn publish_puts_exact_text_then_verifies_anonymously() {
    let (result, seen) = publish_with(vec![created(), text(BODY)], BODY);
    assert_eq!(result, Ok(()));
    assert_eq!(seen.len(), 2);
    let put = &seen[0];
    assert_eq!(put.method, "PUT");
    assert_eq!(put.path, format!("/w/{ID}.txt"));
    assert_eq!(
        put.header("authorization"),
        Some(format!("Bearer {TOKEN_VALUE}").as_str())
    );
    assert_eq!(put.header("if-none-match"), Some("*"));
    assert_eq!(put.header("cache-control"), Some("no-store"));
    assert_eq!(
        put.header("content-type"),
        Some("text/plain; charset=utf-8")
    );
    assert_eq!(
        put.header("content-length"),
        Some(BODY.len().to_string().as_str())
    );
    assert_eq!(put.header("cookie"), None);
    assert_eq!(put.body, BODY);
    let get = &seen[1];
    assert_eq!(get.method, "GET");
    assert_eq!(get.path, format!("/p/{ID}.txt"));
    assert_eq!(get.header("authorization"), None);
    assert_eq!(get.header("cache-control"), Some("no-cache"));
    assert_eq!(get.header("cookie"), None);
    assert!(get.body.is_empty());
}

#[test]
fn publish_accepts_plain_ascii_without_charset() {
    let ascii = b"plain ascii only\n";
    let (result, seen) = publish_with(
        vec![
            reply("204 No Content", &[], b""),
            reply("200 OK", &[("Content-Type", "Text/Plain")], ascii),
        ],
        ascii,
    );
    assert_eq!(result, Ok(()));
    assert_eq!(seen.len(), 2);
}

#[test]
fn publish_rejects_bad_input_before_any_request() {
    let big = vec![b'a'; MAX_TEXT + 1];
    let cases: Vec<(&[u8], Error)> = vec![
        (b"".as_slice(), EMPTY),
        (b"  \n\t".as_slice(), EMPTY),
        (big.as_slice(), LARGE),
        (b"\xff\xfe".as_slice(), UTF8),
        (format!("note {TOKEN_VALUE} here").leak().as_bytes(), SECRET),
        (
            b"-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n".as_slice(),
            SECRET,
        ),
        (
            b"key sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAA".as_slice(),
            SECRET,
        ),
        (
            b"curl -H 'Authorization: Bearer abcdefghijklmnopqrstuvwxyz'".as_slice(),
            SECRET,
        ),
        (b"aws AKIAABCDEFGHIJKLMNOP".as_slice(), SECRET),
    ];
    for (bytes, want) in cases {
        let (result, seen) = publish_with(vec![created(), text(bytes)], bytes);
        assert_eq!(result, Err(want));
        assert!(seen.is_empty());
    }
    let fixture = Fixture::new(vec![created(), text(BODY)]);
    let w = fixture.base("w");
    let p = fixture.base("p");
    assert_eq!(publish(&w, &p, "ABC", TOKEN_VALUE, BODY), Err(BAD_ID));
    assert_eq!(publish(&w, &p, ID, "short", BODY), Err(TOKEN));
    assert_eq!(
        publish(&w, &p, ID, "has space in the token value", BODY),
        Err(TOKEN)
    );
    assert_eq!(
        publish(&w, &p, ID, "tok\r\nX-Evil: 1aaaaaaaaaaaa", BODY),
        Err(TOKEN)
    );
    assert_eq!(
        publish(&w, &p, ID, &"a".repeat(MAX_TOKEN + 1), BODY),
        Err(TOKEN)
    );
    assert_eq!(
        publish(w.trim_end_matches('/'), &p, ID, TOKEN_VALUE, BODY),
        Err(CANONICAL)
    );
    assert_eq!(
        publish(&w, "https://paste.example.org/p/", ID, TOKEN_VALUE, BODY),
        Err(MIXED)
    );
    assert_eq!(
        publish("https://paste.example.org/w/", &p, ID, TOKEN_VALUE, BODY),
        Err(MIXED)
    );
    assert!(fixture.finish().is_empty());
}

#[test]
fn publish_put_failures_never_delete_or_retry() {
    let cases = [
        (reply("412 Precondition Failed", &[], b""), EXISTS),
        (reply("409 Conflict", &[], b""), EXISTS),
        (reply("401 Unauthorized", &[], b""), DENIED),
        (reply("403 Forbidden", &[], b""), DENIED),
        (reply("413 Payload Too Large", &[], b""), REFUSED),
        (reply("500 Internal Server Error", &[], b""), UNSURE),
        (
            reply("503 Service Unavailable", &[("Retry-After", "1")], b""),
            UNSURE,
        ),
        (reply("202 Accepted", &[], b""), UNSURE),
        (Vec::new(), UNSURE),
        (b"garbage\r\n\r\n".to_vec(), UNSURE),
    ];
    for (first, want) in cases {
        let (result, seen) = publish_with(vec![first, text(BODY), text(BODY)], BODY);
        assert_eq!(result, Err(want));
        assert_eq!(seen.len(), 1, "{want}");
        assert_eq!(seen[0].method, "PUT");
    }
}

#[test]
fn publish_does_not_follow_redirects() {
    let elsewhere = Fixture::new(vec![created(), text(BODY)]);
    let location = format!("http://127.0.0.1:{}/w/{ID}.txt", elsewhere.port);
    for status in [
        "301 Moved Permanently",
        "302 Found",
        "307 Temporary Redirect",
        "308 Permanent Redirect",
    ] {
        let (result, seen) = publish_with(
            vec![reply(status, &[("Location", location.as_str())], b"")],
            BODY,
        );
        assert_eq!(result, Err(REDIRECT));
        assert_eq!(seen.len(), 1);
    }
    let (result, seen) = publish_with(
        vec![
            created(),
            reply("302 Found", &[("Location", location.as_str())], b""),
        ],
        BODY,
    );
    assert_eq!(result, Err(UNVERIFIED));
    assert_eq!(seen.len(), 2);
    assert!(elsewhere.finish().is_empty());
}

#[test]
fn publish_rejects_unverified_public_copies() {
    let mut gzip = Vec::from(BODY);
    gzip.reverse();
    let mut large = Vec::from(BODY);
    large.resize(MAX_TEXT + 10, b'a');
    let cases = [
        reply(
            "200 OK",
            &[("Content-Type", "text/html; charset=utf-8")],
            BODY,
        ),
        reply(
            "200 OK",
            &[
                ("Content-Type", "text/plain; charset=utf-8"),
                ("Content-Type", "text/html"),
            ],
            BODY,
        ),
        reply(
            "200 OK",
            &[("Content-Type", "application/octet-stream")],
            BODY,
        ),
        reply("200 OK", &[("Content-Type", "image/svg+xml")], BODY),
        reply("200 OK", &[], BODY),
        reply("200 OK", &[("Content-Type", "text/plain")], BODY),
        reply(
            "200 OK",
            &[("Content-Type", "text/plain; charset=iso-8859-1")],
            BODY,
        ),
        reply(
            "200 OK",
            &[("Content-Type", "text/plain; charset=utf-8; charset=utf-8")],
            BODY,
        ),
        reply(
            "200 OK",
            &[
                ("Content-Type", "text/plain;charset=utf-8"),
                ("Content-Encoding", "gzip"),
            ],
            &gzip,
        ),
        text(b"Task snapshot\n- step one \xe2\x9c\x93\n\n"),
        text(b"something else"),
        text(&large),
        reply(
            "200 OK",
            &[
                ("Content-Type", "text/plain; charset=utf-8"),
                ("Content-Length", "999"),
            ],
            BODY,
        ),
        reply(
            "206 Partial Content",
            &[("Content-Type", "text/plain; charset=utf-8")],
            BODY,
        ),
        reply(
            "404 Not Found",
            &[("Content-Type", "text/plain; charset=utf-8")],
            BODY,
        ),
        reply("401 Unauthorized", &[], b""),
        Vec::new(),
    ];
    for (n, get) in cases.into_iter().enumerate() {
        let (result, seen) = publish_with(vec![created(), get, text(BODY)], BODY);
        assert_eq!(result, Err(UNVERIFIED), "case {n}");
        assert_eq!(seen.len(), 2, "case {n}");
        assert!(seen.iter().all(|s| s.method != "DELETE"));
    }
}

#[test]
fn publish_reports_unreachable_host_as_nothing_shared() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let b = format!("http://127.0.0.1:{port}/w/");
    assert_eq!(publish(&b, &b, ID, TOKEN_VALUE, BODY), Err(NETWORK));
}

#[test]
fn revoke_deletes_then_requires_anonymous_absence() {
    for gone in ["404 Not Found", "410 Gone"] {
        let (result, seen) = revoke_with(vec![
            reply("204 No Content", &[], b""),
            reply(gone, &[], b""),
        ]);
        assert_eq!(result, Ok(()));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].method, "DELETE");
        assert_eq!(seen[0].path, format!("/w/{ID}.txt"));
        assert_eq!(
            seen[0].header("authorization"),
            Some(format!("Bearer {TOKEN_VALUE}").as_str())
        );
        assert_eq!(seen[1].method, "GET");
        assert_eq!(seen[1].path, format!("/p/{ID}.txt"));
        assert_eq!(seen[1].header("authorization"), None);
        assert_eq!(seen[1].header("cookie"), None);
    }
    let (result, seen) = revoke_with(vec![
        reply("404 Not Found", &[], b""),
        reply("404 Not Found", &[], b""),
    ]);
    assert_eq!(result, Ok(()));
    assert_eq!(seen.len(), 2);
}

#[test]
fn revoke_reports_failures() {
    let cases = [
        (
            vec![reply("204 No Content", &[], b""), text(BODY)],
            STILL_PUBLIC,
            2,
        ),
        (
            vec![reply("202 Accepted", &[], b""), text(BODY)],
            STILL_PUBLIC,
            2,
        ),
        (
            vec![
                reply("204 No Content", &[], b""),
                reply("500 Internal Server Error", &[], b""),
            ],
            UNCONFIRMED,
            2,
        ),
        (
            vec![
                reply("204 No Content", &[], b""),
                reply("302 Found", &[("Location", "http://127.0.0.1:1/")], b""),
            ],
            UNCONFIRMED,
            2,
        ),
        (
            vec![
                reply("204 No Content", &[], b""),
                reply("403 Forbidden", &[], b""),
            ],
            UNCONFIRMED,
            2,
        ),
        (
            vec![reply("204 No Content", &[], b""), Vec::new()],
            UNCONFIRMED,
            2,
        ),
        (
            vec![
                reply("401 Unauthorized", &[], b""),
                reply("404 Not Found", &[], b""),
            ],
            DENIED,
            1,
        ),
        (
            vec![
                reply(
                    "307 Temporary Redirect",
                    &[("Location", "http://127.0.0.1:1/")],
                    b"",
                ),
                reply("404 Not Found", &[], b""),
            ],
            REDIRECT,
            1,
        ),
        (
            vec![
                reply("500 Internal Server Error", &[], b""),
                reply("404 Not Found", &[], b""),
            ],
            UNREVOKED,
            1,
        ),
        (
            vec![Vec::new(), reply("404 Not Found", &[], b"")],
            UNREVOKED,
            1,
        ),
    ];
    for (replies, want, count) in cases {
        let (result, seen) = revoke_with(replies);
        assert_eq!(result, Err(want));
        assert_eq!(seen.len(), count, "{want}");
    }
}

#[test]
fn revoke_validates_before_any_request() {
    let fixture = Fixture::new(vec![
        reply("204 No Content", &[], b""),
        reply("404 Not Found", &[], b""),
    ]);
    let w = fixture.base("w");
    let p = fixture.base("p");
    assert_eq!(revoke(&w, &p, "nope", TOKEN_VALUE), Err(BAD_ID));
    assert_eq!(revoke(&w, &p, ID, ""), Err(TOKEN));
    assert_eq!(
        revoke(&w, "https://paste.example.org/p/", ID, TOKEN_VALUE),
        Err(MIXED)
    );
    assert_eq!(revoke(&format!("{w}?x"), &p, ID, TOKEN_VALUE), Err(EXTRAS));
    assert!(fixture.finish().is_empty());
}

#[test]
fn errors_never_carry_secrets_or_addresses() {
    for error in [
        ADDRESS,
        SCHEME,
        EXTRAS,
        PATH,
        LONG,
        CANONICAL,
        MIXED,
        BAD_ID,
        TOKEN,
        EMPTY,
        LARGE,
        UTF8,
        SECRET,
        NETWORK,
        DENIED,
        REDIRECT,
        EXISTS,
        REFUSED,
        UNSURE,
        UNVERIFIED,
        UNREVOKED,
        STILL_PUBLIC,
        UNCONFIRMED,
    ] {
        assert!(
            !error.contains(TOKEN_VALUE) && !error.contains("127.0.0.1:") && !error.contains(ID)
        );
    }
}
