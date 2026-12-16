use std::io::{BufReader, Cursor, ErrorKind, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::sync::atomic::AtomicUsize;
use std::thread;
use std::time::Instant;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;

use super::*;
use crate::bridge;

const TOKEN: &str = "s3cret";

pub fn socket() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("agents-{}-{number}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    address(&folder)
}

fn server() -> (Server, Tokens, UnboundedReceiver<Event>) {
    server_waiting(TOKEN_WAIT)
}

fn server_waiting(token_wait: Duration) -> (Server, Tokens, UnboundedReceiver<Event>) {
    let tokens: Tokens = Arc::default();
    tokens
        .lock()
        .unwrap()
        .insert(TOKEN.into(), "claude-code".into());
    let (events, handed) = futures::channel::mpsc::unbounded();
    (
        Server::listen(&socket(), tokens.clone(), on(), events, token_wait).unwrap(),
        tokens,
        handed,
    )
}

fn on() -> Switches {
    Switches {
        threads: Arc::new(AtomicBool::new(true)),
        others: Arc::new(AtomicBool::new(true)),
        local: Arc::default(),
        peer: None,
        your_tabs: Arc::new(AtomicBool::new(true)),
        page_tools: Arc::new(AtomicBool::new(true)),
    }
}

const BOUND: Duration = Duration::from_secs(10);

fn read_byte(reader: &mut impl Read) -> std::io::Result<usize> {
    let start = Instant::now();
    loop {
        match reader.read(&mut [0]) {
            Err(error) if error.kind() == ErrorKind::Interrupted && start.elapsed() < BOUND => {}
            read => return read,
        }
    }
}

struct Client {
    writer: Stream,
    reader: BufReader<Stream>,
}

impl Client {
    fn open(server: &Server) -> Client {
        let stream = connect(server.path()).unwrap();
        Client {
            writer: stream.try_clone().unwrap(),
            reader: BufReader::new(stream),
        }
    }

    fn open_bounded(server: &Server) -> Client {
        let client = Client::open(server);
        client
            .reader
            .get_ref()
            .set_read_timeout(Some(BOUND))
            .unwrap();
        client
    }

    fn closed(mut self) {
        match read_byte(&mut self.reader) {
            Ok(0) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {
                panic!("a connection's read was interrupted again and again for {BOUND:?}")
            }
            read => panic!("a connection that sent no token was still open {BOUND:?} on: {read:?}"),
        }
    }

    fn with(server: &Server, token: &str) -> (Client, Value) {
        let mut client = Client::open(server);
        let answer = client.ask(json!({ "token": token }));
        (client, answer)
    }

    fn connect(server: &Server) -> Client {
        let (client, answer) = Client::with(server, TOKEN);
        assert_eq!(answer, json!({ "ok": true }));
        client
    }

    fn send(&mut self, message: Value) {
        writeln!(self.writer, "{message}").unwrap();
    }

    fn read(&mut self) -> Option<Value> {
        read_line(&mut self.reader).map(|line| serde_json::from_str(&line).unwrap())
    }

    fn ask(&mut self, message: Value) -> Value {
        self.send(message);
        self.read().expect("an answer")
    }

    fn initialize(&mut self) -> Value {
        self.ask(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "claude-code", "version": "2.0.0" },
            },
        }))
    }
}

fn next(handed: &mut UnboundedReceiver<Event>) -> Option<Event> {
    futures::executor::block_on(handed.next())
}

#[test]
fn local_access_is_independent_of_browser_access_and_closes_on_revoke() {
    let (server, tokens, mut events) = server();
    let id = crate::local::Scope::Skills.id("skill-test-token");
    tokens
        .lock()
        .unwrap()
        .insert("skill-test-token".into(), id.clone());
    let (_, refused) = Client::with(&server, "skill-test-token");
    assert!(refused["error"].is_string());
    server.shared.switches.local.store(true, Ordering::SeqCst);
    server.shared.switches.others.store(false, Ordering::SeqCst);
    server
        .shared
        .switches
        .threads
        .store(false, Ordering::SeqCst);
    let (mut client, ok) = Client::with(&server, "skill-test-token");
    assert_eq!(ok, json!({"ok":true}));
    let answer = client.initialize();
    assert_eq!(answer["result"]["instructions"], crate::local::GUIDE);
    assert!(matches!(next(&mut events),Some(Event::Hello{agent,..}) if agent==id));
    let list = client.ask(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let names = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["guide", "skills_list", "skills_show"]);
    tokens.lock().unwrap().remove("skill-test-token");
    server.disconnect(&id);
    assert_eq!(client.read(), None);
    let (_, again) = Client::with(&server, "skill-test-token");
    assert_eq!(again["error"], UNKNOWN_TOKEN);
}

#[cfg(unix)]
#[test]
fn the_socket_is_the_users_alone() {
    let (server, _, _handed) = server();
    let path = server.path().to_path_buf();
    let metadata = std::fs::metadata(&path).unwrap();
    assert!(metadata.file_type().is_socket());
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    assert!(!PathBuf::from(format!("{}.new", path.display())).exists());
    drop(server);
    assert!(!path.exists(), "the socket stayed once the server stopped");
}

#[cfg(unix)]
#[test]
fn a_socket_left_behind_gives_way() {
    let path = socket();
    std::fs::write(&path, "left").unwrap();
    let (events, _handed) = futures::channel::mpsc::unbounded();
    let server = Server::start(&path, Tokens::default(), on(), events).unwrap();
    assert!(
        std::fs::metadata(server.path())
            .unwrap()
            .file_type()
            .is_socket()
    );
}

#[cfg(windows)]
#[test]
fn the_pipe_is_the_servers_alone() {
    let (server, _, _handed) = server();
    let path = server.path().to_path_buf();
    assert!(path.to_str().unwrap().starts_with(r"\\.\pipe\"));
    let (events, _second) = futures::channel::mpsc::unbounded();
    assert!(Server::start(&path, Tokens::default(), on(), events).is_err());
    drop(server);
    assert!(
        connect(&path).is_err(),
        "the pipe stayed once the server stopped"
    );
    let (events, _again) = futures::channel::mpsc::unbounded();
    let again = Server::start(&path, Tokens::default(), on(), events).unwrap();
    assert!(connect(again.path()).is_ok());
}

#[test]
fn a_connection_without_a_valid_token_is_refused() {
    let (server, _, mut handed) = server();
    let (mut guess, answer) = Client::with(&server, "guess");
    assert_eq!(
        answer,
        json!({ "error": "The token isn't one the browser gave. Connect the client again in \
                          Settings › Providers." })
    );
    assert_eq!(guess.read(), None, "a refused connection stayed open");
    let mut early = Client::open(&server);
    let answer = early.ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert!(answer.get("error").is_some());
    assert_eq!(early.read(), None);
    drop(server);
    assert!(
        next(&mut handed).is_none(),
        "a refused connection reached the UI"
    );
}

#[test]
fn a_full_server_says_so() {
    use super::super::bridge;
    let (server, _, _handed) = server_waiting(Duration::from_secs(60));
    let _silent: Vec<Client> = (0..MAX_CONNECTIONS)
        .map(|_| Client::open(&server))
        .collect();
    let refused = bridge::run(
        server.path(),
        TOKEN,
        None,
        Cursor::new(Vec::new()),
        Output::default(),
    );
    assert_eq!(refused.unwrap_err(), FULL);
}

#[test]
fn connections_that_never_read_hold_up_no_one() {
    let (server, _, _handed) = server_waiting(Duration::from_secs(1));
    let silent: Vec<Client> = (0..MAX_CONNECTIONS)
        .map(|_| Client::open_bounded(&server))
        .collect();
    let deaf: Vec<Client> = (0..8).map(|_| Client::open(&server)).collect();
    for client in silent {
        client.closed();
    }
    let stream = connect(server.path())
        .expect("no connection once places were free, behind connections that never read");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut client = Client {
        writer: stream.try_clone().unwrap(),
        reader: BufReader::new(stream),
    };
    client.send(json!({ "token": TOKEN }));
    let answer = read_line(&mut client.reader)
        .expect("no answer to the token 10 s on, behind connections that never read");
    assert_eq!(
        serde_json::from_str::<Value>(&answer).unwrap(),
        json!({ "ok": true })
    );
    for mut client in deaf {
        assert_eq!(client.read(), Some(json!({ "error": FULL })));
        assert_eq!(client.read(), None);
    }
}

#[test]
fn an_interrupted_read_is_read_again() {
    struct Interrupted(usize);
    impl Read for Interrupted {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            match self.0 {
                0 => Ok(0),
                _ => {
                    self.0 -= 1;
                    Err(ErrorKind::Interrupted.into())
                }
            }
        }
    }
    assert_eq!(read_byte(&mut Interrupted(3)).unwrap(), 0);
}

#[test]
fn connections_that_send_no_token_give_way() {
    let (server, _, _handed) = server_waiting(Duration::from_millis(200));
    let silent: Vec<Client> = (0..MAX_CONNECTIONS)
        .map(|_| Client::open_bounded(&server))
        .collect();
    for client in silent {
        client.closed();
    }
    let mut client = Client::connect(&server);
    let answer = client.ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(answer, json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
}

#[test]
fn initialize_begins_a_session() {
    let (server, _, mut handed) = server();
    let mut client = Client::connect(&server);
    let answer = client.initialize();
    assert_eq!(answer["id"], 1);
    let result = &answer["result"];
    assert_eq!(result["protocolVersion"], "2025-03-26");
    assert_eq!(result["serverInfo"]["name"], env!("PRODUCT_NAME"));
    assert_eq!(result["capabilities"]["tools"]["listChanged"], false);
    assert!(
        result["instructions"]
            .as_str()
            .unwrap()
            .contains("tabs of your own")
    );
    match next(&mut handed) {
        Some(Event::Hello {
            agent,
            client,
            connection,
        }) => {
            assert_eq!(
                (agent.as_str(), client.as_str()),
                ("claude-code", "claude-code")
            );
            assert_ne!(connection, 0, "0 is the UI's for no connection");
        }
        _ => panic!("the UI didn't hear the agent's hello"),
    }
    let newest = client.ask(json!({
        "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" },
    }));
    assert_eq!(newest["result"]["protocolVersion"], VERSIONS[0]);
}

#[test]
fn hello_gives_the_clients_title_else_its_name() {
    let (server, _, mut handed) = server();
    for (info, named) in [
        (
            json!({ "name": "zed", "title": " Zed ", "version": "1" }),
            "Zed",
        ),
        (json!({ "name": "zed", "title": "", "version": "1" }), "zed"),
        (json!({ "version": "1" }), ""),
    ] {
        let mut client = Client::connect(&server);
        client.ask(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": info },
        }));
        match next(&mut handed) {
            Some(Event::Hello { client, .. }) => assert_eq!(client, named),
            _ => panic!("the UI didn't hear the agent's hello"),
        }
        drop(client);
        assert!(matches!(next(&mut handed), Some(Event::Closed { .. })));
        assert!(matches!(next(&mut handed), Some(Event::Bye { .. })));
    }
}

#[test]
fn hello_and_calls_carry_their_connection() {
    let (server, _, mut handed) = server();
    let (mut first, _first_answers) = session(&server, &mut handed);
    let (mut second, _second_answers) = session(&server, &mut handed);
    send_call(&mut first, 2, "read_page", json!({ "tab": 1 }));
    let on_first = next_call(&mut handed).expect("the first connection's call");
    send_call(&mut second, 2, "read_page", json!({ "tab": 2 }));
    let on_second = next_call(&mut handed).expect("the second connection's call");
    assert_ne!(on_first.connection, on_second.connection);

    let mut third = Client::connect(&server);
    third.initialize();
    let Some(Event::Hello { connection, .. }) = next(&mut handed) else {
        panic!("the UI didn't hear the agent's hello");
    };
    third.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "read_page", "arguments": { "tab": 3 } },
    }));
    let on_third = next_call(&mut handed).expect("the third connection's call");
    assert_eq!(on_third.connection, connection);
    assert!(![on_first.connection, on_second.connection].contains(&connection));
}

#[test]
fn the_server_answers_what_needs_no_browser() {
    let (server, _, _handed) = server();
    let mut client = Client::connect(&server);
    let list = client.ask(json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/list" }));
    let names: Vec<_> = (list["result"]["tools"].as_array().unwrap().iter())
        .map(|tool| tool["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "list_profiles",
            "list_tabs",
            "open_tab",
            "close_tab",
            "split_tabs",
            "add_to_split",
            "separate_tab",
            "list_split",
            "navigate",
            "snapshot",
            "read_page",
            "wait_for_event",
            "page_log",
            "offered_tools",
            "use_offered_tool",
            "click",
            "type",
            "click_at",
            "type_at",
            "drag",
            "select",
            "press_key",
            "scroll",
            "screenshot",
            "request",
            "run_steps",
            "upload",
            "hand_off",
            "sign_in",
            "ask_for_tab",
            "give_tab_to_user",
            "pin_tab",
            "unpin_tab",
            "remove_tab",
            "sort_tabs_by_site",
            "title",
            "done",
        ]
    );
    assert_eq!(list["id"], "a");
    client.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let ping = client.ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }));
    assert_eq!(
        (ping["id"].clone(), ping["result"].clone()),
        (json!(2), json!({}))
    );
    let unknown = client.ask(json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }));
    assert_eq!(unknown["error"]["code"], -32601);
    writeln!(client.writer, "{{").unwrap();
    assert_eq!(client.read().unwrap()["error"]["code"], -32700);
    let batch = client.ask(json!([{ "jsonrpc": "2.0", "id": 4, "method": "ping" }]));
    assert_eq!(batch["error"]["code"], -32600);
    assert_eq!(
        client.ask(json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }))["id"],
        5
    );
}

#[test]
fn a_tool_call_is_the_ui_threads_to_answer() {
    let (server, _, mut handed) = server();
    let mut client = Client::connect(&server);
    client.initialize();
    assert!(matches!(next(&mut handed), Some(Event::Hello { .. })));
    let calling = thread::spawn(move || {
        client.ask(json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "read_page", "arguments": { "tab": 20 } },
        }))
    });
    match next(&mut handed) {
        Some(Event::Call(call)) => {
            assert_eq!(
                (call.agent.as_str(), call.tool.as_str()),
                ("claude-code", "read_page")
            );
            assert_eq!(call.arguments, json!({ "tab": 20 }));
            call.reply.send(ToolResult::text("Example Domain")).unwrap();
        }
        _ => panic!("the call didn't reach the UI thread"),
    }
    let answer = calling.join().unwrap();
    assert_eq!(answer["id"], 7);
    assert_eq!(
        answer["result"]["content"][0],
        json!({ "type": "text", "text": "Example Domain" })
    );
    assert_eq!(answer["result"]["isError"], false);
}

#[test]
fn a_dropped_call_is_an_error() {
    let (server, _, mut handed) = server();
    let mut client = Client::connect(&server);
    client.initialize();
    assert!(matches!(next(&mut handed), Some(Event::Hello { .. })));
    let calling = thread::spawn(move || {
        let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_tabs" } });
        client.ask(call)
    });
    drop(next(&mut handed));
    assert_eq!(calling.join().unwrap()["result"]["isError"], true);
}

#[test]
fn each_connection_closing_says_so_and_the_last_says_bye() {
    let (server, _, mut handed) = server();
    let mut first = Client::connect(&server);
    first.initialize();
    let Some(Event::Hello {
        connection: one, ..
    }) = next(&mut handed)
    else {
        panic!("the UI didn't hear the first hello");
    };
    let mut second = Client::connect(&server);
    second.initialize();
    let Some(Event::Hello {
        connection: two, ..
    }) = next(&mut handed)
    else {
        panic!("the UI didn't hear the second hello");
    };
    drop(first);
    match next(&mut handed) {
        Some(Event::Closed { agent, connection }) => {
            assert_eq!((agent.as_str(), connection), ("claude-code", one))
        }
        _ => panic!("the UI didn't hear the first connection close"),
    }
    drop(second);
    match next(&mut handed) {
        Some(Event::Closed { agent, connection }) => {
            assert_eq!((agent.as_str(), connection), ("claude-code", two))
        }
        _ => panic!("the agent said bye with a connection left"),
    }
    match next(&mut handed) {
        Some(Event::Bye { agent }) => assert_eq!(agent, "claude-code"),
        _ => panic!("the UI didn't hear the agent go"),
    }
    drop(server);
    assert!(next(&mut handed).is_none(), "the agent said bye twice");
}

#[test]
fn a_client_closing_while_a_call_waits_ends_its_session() {
    let (server, _, mut handed) = server();
    let mut client = Client::connect(&server);
    client.initialize();
    assert!(matches!(next(&mut handed), Some(Event::Hello { .. })));
    client.send(json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "open_tab", "arguments": { "url": "bank.example" } },
    }));
    let Some(Event::Call(waiting)) = next(&mut handed) else {
        panic!("the call didn't reach the UI thread");
    };
    close_write(&mut client.writer).unwrap();
    assert!(matches!(next(&mut handed), Some(Event::Closed { .. })));
    match next(&mut handed) {
        Some(Event::Bye { agent }) => assert_eq!(agent, "claude-code"),
        _ => panic!("the UI didn't hear the agent go while its call waited"),
    }
    drop(waiting);
    assert_eq!(client.read().unwrap()["result"]["isError"], true);
    assert_eq!(client.read(), None, "the server kept the connection open");
}

#[test]
fn a_call_before_initialize_is_refused() {
    let (server, _, mut handed) = server();
    let mut client = Client::connect(&server);
    (client.reader.get_ref().set_read_timeout(Some(BOUND))).unwrap();
    let answer = client.ask(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": { "name": "open_tab", "arguments": { "url": "example.org" } },
    }));
    assert_eq!(answer["id"], 3);
    assert!(answer.get("error").is_some(), "{answer}");
    assert!(no_call(&mut handed), "the call reached the UI");
    client.initialize();
    assert!(matches!(next(&mut handed), Some(Event::Hello { .. })));
    client.send(json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": { "name": "list_tabs" },
    }));
    assert!(
        next_call(&mut handed).is_some(),
        "an initialized call didn't go"
    );
}

#[test]
fn a_connection_that_floods_its_queue_closes() {
    let (server, _, mut handed) = server();
    let (mut writer, _answers) = session(&server, &mut handed);
    send_call(&mut writer, 1, "snapshot", json!({ "tab": 20 }));
    let held = next_call(&mut handed).expect("the first call");
    for id in 2..(2 + MAX_WAITING as u64 + 1) {
        if writeln!(
            writer,
            "{}",
            json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                    "params": { "name": "snapshot", "arguments": { "tab": 20 } } })
        )
        .is_err()
        {
            break;
        }
    }
    let until = Instant::now() + BOUND;
    let closed = loop {
        match handed.try_recv() {
            Ok(Event::Closed { .. }) => break true,
            Ok(_) => {}
            Err(_) if Instant::now() > until => break false,
            Err(_) => thread::sleep(std::time::Duration::from_millis(5)),
        }
    };
    drop(held);
    assert!(closed, "a flooded connection stayed open");
}

#[test]
fn a_disconnected_agents_connection_closes() {
    let (server, tokens, _handed) = server();
    let mut closed = Client::connect(&server);
    server.disconnect("claude-code");
    assert_eq!(closed.read(), None);

    let mut later = Client::connect(&server);
    tokens.lock().unwrap().clear();
    later.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(later.read(), None);
}

#[test]
fn lines_are_read_one_after_another() {
    let mut reader = Cursor::new(&b"{\"a\":1}\r\n{\"b\":2}\nlast"[..]);
    assert_eq!(read_line(&mut reader).as_deref(), Some("{\"a\":1}"));
    assert_eq!(read_line(&mut reader).as_deref(), Some("{\"b\":2}"));
    assert_eq!(read_line(&mut reader).as_deref(), Some("last"));
    assert_eq!(read_line(&mut reader), None);
    let endless = "a".repeat(MAX_LINE + 10);
    assert_eq!(read_line(&mut Cursor::new(endless.as_bytes())), None);
}

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_bridge_carries_a_clients_stdio() {
    use super::super::bridge;
    let (server, _, _handed) = server();
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n".to_vec();
    let output = Output::default();
    bridge::run(
        server.path(),
        TOKEN,
        None,
        Cursor::new(input),
        output.clone(),
    )
    .unwrap();
    let written = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    assert!(written.ends_with('\n') && written.lines().count() == 1);
    let answer: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(answer, json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));

    let refused = bridge::run(
        server.path(),
        "guess",
        None,
        Cursor::new(Vec::new()),
        Output::default(),
    );
    assert!(refused.unwrap_err().contains(UNKNOWN_TOKEN));
    let path = server.path().to_path_buf();
    drop(server);
    let off = bridge::run(
        &path,
        TOKEN,
        None,
        Cursor::new(Vec::new()),
        Output::default(),
    );
    let said = format!(
        "{0} isn't running, or access for other apps is off. Open {0} and turn it on in Settings › \
         Providers.",
        env!("PRODUCT_NAME")
    );
    assert_eq!(bridge::off(), said);
    assert!(off.unwrap_err().contains(&said));
}

#[test]
fn with_other_apps_off_an_apps_agent_is_answered_as_with_agents_off() {
    use super::super::{bridge, command};
    let tokens: Tokens = Arc::default();
    tokens.lock().unwrap().extend([
        (TOKEN.to_string(), "claude-code".to_string()),
        ("terminal".into(), "ilo-command".into()),
        ("own".into(), "task-1".into()),
    ]);
    let switches = on();
    let (events, mut handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens, switches.clone(), events, TOKEN_WAIT).unwrap();
    let mut open = Client::connect(&server);
    switches.others.store(false, Ordering::SeqCst);
    open.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(open.read(), None, "an app's connection answered once off");

    let (mut refused, answer) = Client::with(&server, TOKEN);
    assert_eq!(answer, json!({ "error": bridge::off() }));
    assert_eq!(refused.read(), None, "a refused connection stayed open");
    let path = server.path().to_path_buf();
    let bridged = |path: &Path| {
        bridge::run(
            path,
            TOKEN,
            None,
            Cursor::new(Vec::new()),
            Output::default(),
        )
        .unwrap_err()
    };
    let typed = |path: &Path| {
        let agent = command::Agent {
            address: path.into(),
            token: "terminal".into(),
        };
        command::run(vec!["help".into()], None, None, Some(agent), String::new)
    };
    let (bridged_off, typed_off) = (bridged(&path), typed(&path));
    let (_, own) = Client::with(&server, "own");
    assert_eq!(own, json!({ "ok": true }), "a task's own token was refused");

    drop(server);
    assert_eq!(bridged_off, bridged(&path));
    assert_eq!(typed_off, typed(&path));
    assert_eq!(typed_off.code, command::exit::NOT_RUNNING);
    while let Some(event) = next(&mut handed) {
        assert!(
            !matches!(event, Event::Hello { .. } | Event::Call(_)),
            "the UI heard an app's agent"
        );
    }
}

fn typed_in(path: &Path, handed: &mut UnboundedReceiver<Event>, key: Option<&str>) -> u64 {
    use super::super::command;
    let agent = command::Agent {
        address: path.into(),
        token: "terminal".into(),
    };
    let key = key.map(String::from);
    let typing = thread::spawn(move || {
        command::run(vec!["tabs".into()], None, key, Some(agent), String::new)
    });
    let call = next_call(handed).expect("the command's call");
    _ = call.reply.send(ToolResult::text("No tabs."));
    assert_eq!(typing.join().unwrap().code, 0);
    call.connection
}

#[test]
fn the_commands_of_one_conversation_are_one_session() {
    let tokens: Tokens = Arc::default();
    tokens.lock().unwrap().extend([
        (TOKEN.to_string(), "claude-code".to_string()),
        ("terminal".into(), "ilo-command".into()),
    ]);
    let (events, mut handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens, on(), events, TOKEN_WAIT).unwrap();
    let path = server.path().to_path_buf();
    let first = typed_in(&path, &mut handed, Some("thread-a"));
    let again = typed_in(&path, &mut handed, Some("thread-a"));
    let other = typed_in(&path, &mut handed, Some("thread-b"));
    assert_eq!(first, again, "one key, one session");
    assert_ne!(first, other, "two keys, two sessions");
    let bare = typed_in(&path, &mut handed, None);
    assert!(
        bare < CONVERSATIONS,
        "a command without a key took a conversation"
    );

    let app = hello_in(&server, &mut handed, "thread-a");
    let other_app = hello_in(&server, &mut handed, "thread-a");
    assert!(app >= CONVERSATIONS, "an app's connection kept to itself");
    assert_eq!(app, other_app, "one key, one session across connections");
    assert_eq!(
        app, first,
        "an app and the command of one key didn't share a session"
    );
}

fn hello_in(server: &Server, handed: &mut UnboundedReceiver<Event>, key: &str) -> u64 {
    let mut app = Client::connect(server);
    app.ask(json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "conversation": key },
    }));
    loop {
        match next(handed) {
            Some(Event::Hello {
                agent, connection, ..
            }) if agent == "claude-code" => break connection,
            Some(_) => {}
            None => panic!("the UI didn't hear the app's hello"),
        }
    }
}

#[test]
fn the_bridge_sends_its_conversation_in_initialize_and_nothing_else() {
    let (server, _, mut handed) = server();
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "conversation": "forged" } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
    ]
    .map(|line| format!("{line}\n"))
    .concat()
    .into_bytes();
    bridge::run(
        server.path(),
        TOKEN,
        Some("thread-b".into()),
        Cursor::new(input),
        Output::default(),
    )
    .unwrap();
    let connection = loop {
        match next(&mut handed) {
            Some(Event::Hello { connection, .. }) => break connection,
            Some(_) => {}
            None => panic!("the UI didn't hear the bridge's hello"),
        }
    };
    assert!(connection >= CONVERSATIONS, "the bridge's key wasn't used");
    assert_eq!(
        connection,
        conversation("thread-b"),
        "the agent's own key outranked the environment's"
    );
}

#[test]
fn the_bridge_adds_a_key_only_to_initialize() {
    let key = "thread-c";
    let initialize =
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"x"}}}"#;
    let sent: Value = serde_json::from_slice(&bridge::with_conversation(initialize, key)).unwrap();
    assert_eq!(sent["params"]["conversation"], key);
    assert_eq!(sent["params"]["clientInfo"]["name"], "x");
    let bare = br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#;
    let sent: Value = serde_json::from_slice(&bridge::with_conversation(bare, key)).unwrap();
    assert_eq!(sent["params"]["conversation"], key);
    for other in [
        &br#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"x"}}"#[..],
        b"not json at all\n",
        br#"[1,2]"#,
        br#"{"method":"initialize","params":"text"}"#,
    ] {
        assert_eq!(bridge::with_conversation(other, key), other);
    }
}

#[test]
fn a_conversation_keeps_its_session_over_a_restart_and_no_other_takes_it() {
    let tokens: Tokens = Arc::default();
    tokens
        .lock()
        .unwrap()
        .insert("terminal".into(), "ilo-command".into());
    let (events, mut handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens.clone(), on(), events, TOKEN_WAIT).unwrap();
    let before = typed_in(server.path(), &mut handed, Some("restart-before"));
    drop(server);
    let (events, mut handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens, on(), events, TOKEN_WAIT).unwrap();
    let after = typed_in(server.path(), &mut handed, Some("restart-after"));
    assert_ne!(
        before, after,
        "a new conversation took an old one's session"
    );
    let again = typed_in(server.path(), &mut handed, Some("restart-before"));
    assert_eq!(
        before, again,
        "a conversation lost its session to the restart"
    );
}

fn next_call(handed: &mut UnboundedReceiver<Event>) -> Option<Call> {
    call_within(handed, 1000)
}

fn no_call(handed: &mut UnboundedReceiver<Event>) -> bool {
    call_within(handed, 100).is_none()
}

fn call_within(handed: &mut UnboundedReceiver<Event>, milliseconds: u64) -> Option<Call> {
    let until = Instant::now() + std::time::Duration::from_millis(milliseconds);
    while Instant::now() < until {
        match handed.try_recv() {
            Ok(Event::Call(call)) => return Some(call),
            Ok(_) => {}
            Err(_) => thread::sleep(std::time::Duration::from_millis(5)),
        }
    }
    None
}

fn session(
    server: &Server,
    handed: &mut UnboundedReceiver<Event>,
) -> (Stream, mpsc::Receiver<Value>) {
    let mut client = Client::connect(server);
    client.initialize();
    assert!(matches!(next(handed), Some(Event::Hello { .. })));
    let (answered, answers) = mpsc::channel();
    let writer = client.writer.try_clone().unwrap();
    thread::spawn(move || {
        while let Some(answer) = client.read() {
            _ = answered.send(answer);
        }
    });
    (writer, answers)
}

fn send_call(writer: &mut Stream, id: u64, tool: &str, arguments: Value) {
    let call = json!({
        "jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments },
    });
    writeln!(writer, "{call}").unwrap();
}

fn answered(answers: &mpsc::Receiver<Value>) -> Value {
    answers
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("an answer")["id"]
        .clone()
}

#[test]
fn a_slow_call_on_one_tab_holds_no_other_tab() {
    let (server, _, mut handed) = server();
    let (mut writer, answers) = session(&server, &mut handed);
    send_call(&mut writer, 2, "click", json!({ "tab": 1, "ref": "e1" }));
    send_call(&mut writer, 3, "click", json!({ "tab": 2, "ref": "e1" }));
    let mut calls = [
        next_call(&mut handed).expect("a tab's call"),
        next_call(&mut handed).expect("one tab's call waited for the other's"),
    ];
    calls.sort_by_key(|call| call.arguments["tab"].as_u64());
    let [slow, quick] = calls;
    let tabs = (
        slow.arguments["tab"].clone(),
        quick.arguments["tab"].clone(),
    );
    assert_eq!(tabs, (json!(1), json!(2)));
    quick.reply.send(ToolResult::text("Clicked.")).unwrap();
    assert_eq!(answered(&answers), 3);
    slow.reply.send(ToolResult::text("Clicked.")).unwrap();
    assert_eq!(answered(&answers), 2);
}

#[test]
fn a_tabs_calls_keep_their_order() {
    let (server, _, mut handed) = server();
    let (mut writer, answers) = session(&server, &mut handed);
    send_call(&mut writer, 2, "click", json!({ "tab": 1, "ref": "e1" }));
    send_call(
        &mut writer,
        3,
        "type",
        json!({ "tab": 1, "ref": "e2", "text": "Closed" }),
    );
    send_call(&mut writer, 4, "press_key", json!({ "key": "Enter" }));
    let first = next_call(&mut handed).expect("the first call");
    assert_eq!(first.tool, "click");
    assert!(
        no_call(&mut handed),
        "a call went before the one ahead of it"
    );
    first.reply.send(ToolResult::text("Clicked.")).unwrap();
    assert_eq!(answered(&answers), 2);
    let second = next_call(&mut handed).expect("the second call");
    assert_eq!(second.tool, "type");
    assert!(
        no_call(&mut handed),
        "the call with no tab went before tab 1's"
    );
    second.reply.send(ToolResult::text("Typed.")).unwrap();
    assert_eq!(answered(&answers), 3);
    let last = next_call(&mut handed).expect("the call with no tab");
    assert_eq!(last.tool, "press_key");
}

#[test]
fn asks_come_one_at_a_time() {
    let (server, _, mut handed) = server();
    let (mut writer, answers) = session(&server, &mut handed);
    send_call(&mut writer, 2, "ask_for_tab", json!({ "tab": 1 }));
    send_call(&mut writer, 3, "ask_for_tab", json!({ "tab": 2 }));
    send_call(&mut writer, 4, "click", json!({ "tab": 3, "ref": "e1" }));
    let first = next_call(&mut handed).expect("the first ask_for_tab or tab 3's call");
    let second = next_call(&mut handed).expect("tab 3's call or the first ask_for_tab waited");
    let (asking, click) = match first.tool.as_str() {
        "click" => (second, first),
        _ => (first, second),
    };
    assert_eq!(
        (asking.tool.as_str(), asking.arguments["tab"].clone()),
        ("ask_for_tab", json!(1))
    );
    assert_eq!(click.tool, "click", "two asks at once");
    assert!(no_call(&mut handed), "two asks at once");
    click.reply.send(ToolResult::text("Clicked.")).unwrap();
    assert_eq!(answered(&answers), 4);
    asking.reply.send(ToolResult::text("Done.")).unwrap();
    assert_eq!(answered(&answers), 2);
    let next_ask = next_call(&mut handed).expect("the second ask_for_tab");
    assert_eq!(next_ask.arguments["tab"], 2);
    next_ask.reply.send(ToolResult::text("Done.")).unwrap();
    assert_eq!(answered(&answers), 3);

    for id in 5..15 {
        let url = format!("case-{id}.example");
        send_call(&mut writer, id, "open_tab", json!({ "url": url }));
    }
    let opening: Vec<Call> = (5..15).filter_map(|_| next_call(&mut handed)).collect();
    assert_eq!(opening.len(), 10, "a turn's tabs opened one after another");
}

#[test]
fn hand_offs_on_two_tabs_wait_for_neither() {
    let (server, _, mut handed) = server();
    let (mut writer, answers) = session(&server, &mut handed);
    send_call(
        &mut writer,
        2,
        "hand_off",
        json!({ "tab": 1, "reason": "Sign in" }),
    );
    send_call(
        &mut writer,
        3,
        "hand_off",
        json!({ "tab": 2, "reason": "Sign in" }),
    );
    let mut calls: Vec<Call> = (0..2).filter_map(|_| next_call(&mut handed)).collect();
    assert_eq!(
        calls.len(),
        2,
        "the second tab's hand_off waited for the first's"
    );
    calls.sort_by_key(|call| call.arguments["tab"].as_u64());
    let [one, two] = <[Call; 2]>::try_from(calls).ok().unwrap();
    two.reply.send(ToolResult::text("Handed back.")).unwrap();
    assert_eq!(answered(&answers), 3, "tab 2's hand-off waited for tab 1's");
    one.reply.send(ToolResult::text("Handed back.")).unwrap();
    assert_eq!(answered(&answers), 2);
    send_call(
        &mut writer,
        4,
        "hand_off",
        json!({ "tab": 1, "reason": "Sign in" }),
    );
    send_call(&mut writer, 5, "click", json!({ "tab": 1, "ref": "e1" }));
    let again = next_call(&mut handed).expect("tab 1's hand_off");
    assert_eq!(again.tool, "hand_off");
    assert!(
        no_call(&mut handed),
        "a click on a tab the user has went before it was handed back"
    );
    again.reply.send(ToolResult::text("Handed back.")).unwrap();
    assert_eq!(answered(&answers), 4);
    assert_eq!(next_call(&mut handed).expect("tab 1's click").tool, "click");
}

#[test]
fn a_stopped_agents_connection_closes_once_it_has_answered() {
    let (server, _, mut handed) = server();
    let (mut writer, answers) = session(&server, &mut handed);
    send_call(&mut writer, 2, "click", json!({ "tab": 1, "ref": "e1" }));
    let under_way = next_call(&mut handed).expect("the call under way");
    server.stop("claude-code");
    send_call(&mut writer, 3, "click", json!({ "tab": 2, "ref": "e1" }));
    let refused = answers
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("an answer to the call after Stop");
    assert_eq!(refused["id"], 3);
    assert_eq!(refused["result"]["isError"], true);
    assert_eq!(
        refused["result"]["content"][0]["text"],
        super::super::STOPPED
    );
    assert!(no_call(&mut handed), "a call after Stop reached the UI");
    under_way
        .reply
        .send(ToolResult::error(super::super::STOPPED))
        .unwrap();
    assert_eq!(answered(&answers), 2);
    assert!(
        matches!(
            answers.recv_timeout(std::time::Duration::from_secs(1)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ),
        "the connection stayed open once it had answered"
    );
    let until = Instant::now() + std::time::Duration::from_secs(1);
    let mut bye = false;
    while !bye && Instant::now() < until {
        match handed.try_recv() {
            Ok(Event::Bye { agent }) => bye = agent == "claude-code",
            Ok(_) => {}
            Err(_) => thread::sleep(std::time::Duration::from_millis(5)),
        }
    }
    assert!(bye, "the UI didn't hear the stopped agent's bye");
}

#[test]
fn done_waits_for_the_calls_before_it() {
    let line = |tool: &str, arguments: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments}}}}}"#
        )
    };
    let done = lanes(&line("done", "{}"));
    for (tool, arguments) in [
        ("hand_off", r#"{"tab":7,"reason":"Sign in"}"#),
        ("ask", r#"{"question":"Which one?"}"#),
        ("click", r#"{"tab":7,"ref":"e1"}"#),
    ] {
        let before = lanes(&line(tool, arguments));
        assert!(
            done.iter()
                .any(|lane| before.iter().any(|other| lane.meets(*other))),
            "done didn't wait for {tool}"
        );
    }
}

#[test]
fn a_kind_is_the_agent_id_alone() {
    assert_eq!(side("task-12"), Some(Side::Inside));
    for neither in [
        "task-", "task-1a", "xtask-1", "task--1", "", "Task-1", "ilo",
    ] {
        assert_eq!(side(neither), None, "{neither:?}");
    }
    for client in super::super::clients::Client::ALL {
        assert_eq!(side(client.id()), Some(Side::Outside), "{}", client.id());
    }
}

#[test]
fn a_connections_kind_is_its_tokens_alone() {
    let tokens: Tokens = Arc::default();
    tokens.lock().unwrap().extend([
        (TOKEN.to_string(), "claude-code".to_string()),
        ("own".into(), "task-1".into()),
    ]);
    let switches = on();
    switches.threads.store(false, Ordering::SeqCst);
    let (events, _handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens, switches.clone(), events, TOKEN_WAIT).unwrap();
    let first = |token: &str, says: Value| {
        let mut client = Client::open(&server);
        let mut line = json!({ "token": token });
        line.as_object_mut()
            .unwrap()
            .extend(says.as_object().unwrap().clone());
        client.ask(line)
    };
    let as_task = json!({ "client": "task-1", "kind": "inside", "agent": "task-1" });
    assert_eq!(first(TOKEN, as_task), json!({ "ok": true }), "inside off");
    let as_app = json!({ "client": "claude-code", "kind": "outside", "agent": "claude-code" });
    assert_ne!(
        first("own", as_app.clone()),
        json!({ "ok": true }),
        "inside off"
    );
    switches.threads.store(true, Ordering::SeqCst);
    switches.others.store(false, Ordering::SeqCst);
    assert_eq!(first("own", as_app), json!({ "ok": true }), "outside off");
    let as_task = json!({ "client": "task-1", "kind": "inside" });
    assert_ne!(first(TOKEN, as_task), json!({ "ok": true }), "outside off");
}

#[test]
fn a_task_token_is_inside_only() {
    let tokens: Tokens = Arc::default();
    tokens.lock().unwrap().extend([
        (TOKEN.to_string(), "claude-code".to_string()),
        ("own".into(), "task-1".into()),
        ("odd".into(), "task-x".into()),
    ]);
    let switches = on();
    let (events, _handed) = futures::channel::mpsc::unbounded();
    let server = Server::listen(&socket(), tokens, switches.clone(), events, TOKEN_WAIT).unwrap();
    let ok = json!({ "ok": true });
    for (threads, others) in [(true, true), (true, false), (false, true), (false, false)] {
        switches.threads.store(threads, Ordering::SeqCst);
        switches.others.store(others, Ordering::SeqCst);
        let let_in = |token: &str| Client::with(&server, token).1 == ok;
        let state = format!("threads {threads}, others {others}");
        assert_eq!(let_in("own"), threads, "a task's token, {state}");
        assert_eq!(let_in(TOKEN), others, "an app's token, {state}");
        assert!(!let_in("odd"), "neither kind, {state}");
        assert!(!let_in("unknown"), "an unknown token, {state}");
    }
    switches.threads.store(true, Ordering::SeqCst);
    switches.others.store(true, Ordering::SeqCst);
    let (mut own, answer) = Client::with(&server, "own");
    assert_eq!(answer, ok);
    let (mut app, answer) = Client::with(&server, TOKEN);
    assert_eq!(answer, ok);
    switches.threads.store(false, Ordering::SeqCst);
    own.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(
        own.read(),
        None,
        "a task's connection answered with the inside switch off"
    );
    app.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert!(
        app.read().is_some(),
        "an app's connection ended with the inside switch"
    );
}

#[test]
fn task_wait_follows_initialize_and_does_not_hold_up_stop() {
    let client = crate::local::Scope::Tasks.id("fixture");
    let setup = lanes_for(&client, r#"{"method":"initialize","id":1}"#);
    let wait = lanes_for(
        &client,
        r#"{"method":"tools/call","id":2,"params":{"name":"task_wait"}}"#,
    );
    let stop = lanes_for(
        &client,
        r#"{"method":"tools/call","id":3,"params":{"name":"task_stop"}}"#,
    );
    let blocked = |a: &[Lane], b: &[Lane]| {
        a.iter()
            .any(|lane| b.iter().any(|other| lane.meets(*other)))
    };
    assert!(blocked(&setup, &wait) && blocked(&setup, &stop));
    assert!(!blocked(&wait, &stop));
}
