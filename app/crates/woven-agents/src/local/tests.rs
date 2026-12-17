use super::*;
use crate::{command::exit, tools};

#[test]
fn separate_lists_and_authority() {
    for scope in Scope::ALL {
        let id = scope.id("test");
        assert_eq!(Scope::from_id(&id), Some(scope));
        let list = tools::names(&id);
        assert!(list.iter().all(|n| scope.allows(n)));
        for (name, _) in TOOLS {
            assert_eq!(scope.allows(name), list.contains(&name.to_owned()));
            assert_eq!(
                scope.allows(name),
                tools::has(&id, name, tools::Shown::default())
            );
            for other in ["command", "claude-code", "task-1", "task-1-2"] {
                assert!(!tools::has(other, name, tools::Shown::default()));
            }
        }
        for forbidden in [
            "open_tab",
            "click",
            "run_steps",
            "read_file",
            "write_file",
            "memory_write",
            "evaluate",
            "sign_in",
            "request",
            "upload",
            "snapshot",
        ] {
            assert!(!tools::has(&id, forbidden, tools::Shown::default()));
        }
        assert_eq!(
            list.contains(&"history_read".to_string()),
            scope == Scope::History
        );
        assert_eq!(
            list.contains(&"memory_read".to_string()),
            matches!(scope, Scope::Library | Scope::Memory)
        );
    }
}

#[test]
fn an_unavailable_local_client_never_falls_back_to_the_browser() {
    let root = std::env::temp_dir();
    for invalid in [
        "",
        "task-1",
        "grant-foo-xx",
        "../x",
        "grant-library-aabbb",
        "grant-history-00000000000000000000000000000000",
    ] {
        let reply = run(
            &root,
            &[invalid.into(), "guide".into()],
            std::io::empty(),
            std::io::sink(),
        );
        assert_eq!(reply.code, exit::DISABLED);
        assert!(reply.out.is_empty());
        assert_eq!(
            serde_json::from_str::<Value>(&reply.err).unwrap()["error"],
            "disabled"
        );
    }
}

#[test]
fn sweep_removes_only_previous_valid_tickets_for_this_socket() {
    let dir = std::env::temp_dir().join(format!("old-ticket-{}", getrandom::u64().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let socket = dir.join("server");
    let abandoned = Ticket::create(&dir, &socket, Scope::Library).unwrap();
    let other = Ticket::create(&dir, &dir.join("other"), Scope::Skills).unwrap();
    let changed = Ticket::create(&dir, &socket, Scope::History).unwrap();
    std::fs::write(&changed.path, "different content").unwrap();
    let before = abandoned.path.metadata().unwrap().modified().unwrap();
    sweep(&dir, &socket, before);
    assert!(abandoned.path.exists());
    sweep(&dir, &socket, before + std::time::Duration::from_secs(1));
    assert!(!abandoned.path.exists());
    assert!(other.path.exists());
    assert_eq!(
        std::fs::read_to_string(&changed.path).unwrap(),
        "different content"
    );
    drop((abandoned, other, changed));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tickets_are_bound_to_their_scope_and_remove_only_their_own_files() {
    let dir = std::env::temp_dir().join(format!("woven-ticket-{}", getrandom::u64().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    let socket = dir.join("server");
    let ticket = Ticket::create(&dir, &socket, Scope::Memory).unwrap();
    let id = ticket.id().to_owned();
    let file = ticket.path.clone();
    assert_eq!(read(&dir, &id).unwrap().socket, socket);
    let other = path(&dir, &id.replace("-memory-", "-history-"));
    std::fs::copy(&file, &other).unwrap();
    assert!(read(&dir, &id.replace("-memory-", "-history-")).is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read(&dir, &id).is_none());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_file(&file).unwrap();
        symlink(&other, &file).unwrap();
        assert!(read(&dir, &id).is_none());
        std::fs::remove_file(&file).unwrap();
        std::fs::copy(&other, &file).unwrap();
    }
    drop(ticket);
    assert!(!file.exists());
    assert!(read(&dir, &id).is_none());
    let replaced = Ticket::create(&dir, &socket, Scope::Skills).unwrap();
    let keep = replaced.path.clone();
    std::fs::write(&keep, "not a ticket").unwrap();
    drop(replaced);
    assert_eq!(std::fs::read_to_string(keep).unwrap(), "not a ticket");
    std::fs::remove_dir_all(dir).unwrap();
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wt-{tag}-{}", getrandom::u32().unwrap()));
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn triggers_expose_only_guide_and_routine_fire() {
    let id = Scope::Trigger.id("fixture");
    assert_eq!(Scope::from_id(&id), Some(Scope::Trigger));
    assert!(id.starts_with("grant-trigger-"));
    assert_eq!(Scope::Trigger.label(), "Routine trigger");
    assert_eq!(Scope::Trigger.names(), ["guide", "routine_fire"]);
    assert_eq!(tools::names(&id), ["guide", "routine_fire"]);
    assert_eq!(Scope::Trigger.guide(), trigger::GUIDE);
    for name in jobs::TOOLS.iter().chain(TOOLS.iter()).map(|(n, _)| *n) {
        assert_eq!(Scope::Trigger.allows(name), name == "guide", "{name}");
    }
    for scope in Scope::ALL.into_iter().filter(|s| *s != Scope::Trigger) {
        assert!(!scope.allows("routine_fire"));
        assert!(!scope.names().contains(&"routine_fire"));
    }
    let tools = Scope::Trigger.tools();
    let fire = &tools.as_array().unwrap()[1];
    assert_eq!(fire["name"], "routine_fire");
    assert_eq!(fire["annotations"]["readOnlyHint"], false);
    assert_eq!(fire["annotations"]["destructiveHint"], false);
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
}

#[cfg(unix)]
fn serve(socket: &Path, result: Value) -> std::thread::JoinHandle<Value> {
    use std::io::{BufRead, BufReader};
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut lines = BufReader::new(stream).lines();
        let _token = lines.next().unwrap().unwrap();
        writeln!(writer, "{{}}").unwrap();
        let mut call = Value::Null;
        for line in lines {
            let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let Some(id) = message.get("id") else {
                continue;
            };
            let reply = if message["method"] == "tools/call" {
                call = message["params"].clone();
                result.clone()
            } else {
                json!({})
            };
            writeln!(
                writer,
                "{}",
                json!({"jsonrpc":"2.0","id":id,"result":reply})
            )
            .unwrap();
        }
        call
    })
}

#[cfg(unix)]
#[test]
fn fire_reports_outcomes_and_keeps_json_on_conflict() {
    let dir = scratch("fire");
    let socket = dir.join("s");
    let ticket = Ticket::create(&dir, &socket, Scope::Trigger).unwrap();
    let id = ticket.id().to_owned();
    let words = |line: &str| {
        std::iter::once(id.clone())
            .chain(line.split(' ').map(str::to_owned))
            .collect::<Vec<_>>()
    };
    for (outcome, code) in [
        ("started", 0),
        ("duplicate", 0),
        ("busy", exit::CONFLICT),
        ("capped", exit::CONFLICT),
        ("other", exit::REFUSED),
    ] {
        let body = json!({"outcome":outcome});
        let server = serve(
            &socket,
            json!({"content":[{"type":"text","text":body.to_string()}]}),
        );
        let reply = run(
            &dir,
            &words("fire event-1 --json"),
            std::io::empty(),
            std::io::sink(),
        );
        assert_eq!(reply.code, code, "{outcome}");
        assert_eq!(serde_json::from_str::<Value>(&reply.out).unwrap(), body);
        assert_eq!(
            server.join().unwrap(),
            json!({"name":"routine_fire","arguments":{"key":"event-1"}})
        );
        std::fs::remove_file(&socket).unwrap();
    }
    let server = serve(
        &socket,
        json!({"content":[{"type":"text","text":DISABLED}],"isError":true}),
    );
    let suspended = run(
        &dir,
        &words("fire event-2"),
        std::io::empty(),
        std::io::sink(),
    );
    assert_eq!(suspended.code, exit::DISABLED);
    assert!(suspended.out.is_empty());
    server.join().unwrap();
    std::fs::remove_file(&socket).unwrap();
    let offline = run(
        &dir,
        &words("fire event-3"),
        std::io::empty(),
        std::io::sink(),
    );
    assert_eq!(offline.code, exit::NOT_RUNNING);
    assert_eq!(
        serde_json::from_str::<Value>(&offline.err).unwrap()["error"],
        "unavailable"
    );
    for line in [
        "fire",
        "fire a/b",
        "fire a b",
        "memory list",
        "task submit k text",
        "fire --offset 1",
    ] {
        let reply = run(&dir, &words(line), std::io::empty(), std::io::sink());
        assert_eq!(reply.code, exit::USAGE, "{line}");
        assert!(reply.err.contains("fire <key>"), "{line}");
    }
    let tasks = Ticket::create(&dir, &socket, Scope::Tasks).unwrap();
    let reply = run(
        &dir,
        &[tasks.id().into(), "fire".into(), "event-4".into()],
        std::io::empty(),
        std::io::sink(),
    );
    assert_eq!(reply.code, exit::DISABLED);
    drop((ticket, tasks));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_trigger_tickets_are_kept_and_reopened_on_their_socket() {
    let dir = scratch("reopen");
    let socket = dir.join("s");
    let mut ticket = Ticket::create(&dir, &socket, Scope::Trigger).unwrap();
    let id = ticket.id().to_owned();
    let file = ticket.path.clone();
    ticket.keep_on_drop();
    drop(ticket);
    assert!(file.exists());
    assert!(Ticket::reopen(&dir, &id, &dir.join("other")).is_none());
    assert!(Ticket::reopen(&dir, &id, Path::new("s")).is_none());
    assert!(Ticket::reopen(&dir, &id.replace("-trigger-", "-tasks-"), &socket).is_none());
    let mut memory = Ticket::create(&dir, &socket, Scope::Memory).unwrap();
    let memory_id = memory.id().to_owned();
    assert!(Ticket::reopen(&dir, &memory_id, &socket).is_none());
    memory.keep_on_drop();
    let memory_file = memory.path.clone();
    drop(memory);
    assert!(!memory_file.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(Ticket::reopen(&dir, &id, &socket).is_none());
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let linked = dir.join("linked");
        std::fs::hard_link(&file, &linked).unwrap();
        assert!(Ticket::reopen(&dir, &id, &socket).is_none());
        std::fs::remove_file(&linked).unwrap();
        let moved = dir.join("moved");
        std::fs::rename(&file, &moved).unwrap();
        symlink(&moved, &file).unwrap();
        assert!(Ticket::reopen(&dir, &id, &socket).is_none());
        std::fs::remove_file(&file).unwrap();
        std::fs::rename(&moved, &file).unwrap();
    }
    let reopened = Ticket::reopen(&dir, &id, &socket).unwrap();
    assert_eq!(reopened.id(), id);
    let (token, _) = reopened.pair();
    assert_eq!(Scope::Trigger.id(&token), id);
    let mut again = Ticket::reopen(&dir, &id, &socket).unwrap();
    again.keep_on_drop();
    drop(again);
    assert!(file.exists());
    drop(reopened);
    assert!(!file.exists());
    assert!(Ticket::reopen(&dir, &id, &socket).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sweep_keeps_trigger_tickets_for_31_days_only() {
    let dir = scratch("expiry");
    let socket = dir.join("s");
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let now = std::time::SystemTime::now();
    let tickets = [30, 32].map(|age| {
        let mut t = Ticket::create(&dir, &socket, Scope::Trigger).unwrap();
        t.keep_on_drop();
        std::fs::File::options()
            .write(true)
            .open(&t.path)
            .unwrap()
            .set_modified(now - day * age)
            .unwrap();
        t.path.clone()
    });
    let mut fresh = Ticket::create(&dir, &socket, Scope::Trigger).unwrap();
    fresh.keep_on_drop();
    let fresh = fresh.path.clone();
    let mut elsewhere = Ticket::create(&dir, &dir.join("other"), Scope::Trigger).unwrap();
    elsewhere.keep_on_drop();
    let elsewhere_path = elsewhere.path.clone();
    std::fs::File::options()
        .write(true)
        .open(&elsewhere_path)
        .unwrap()
        .set_modified(now - day * 40)
        .unwrap();
    drop(elsewhere);
    let memory = Ticket::create(&dir, &socket, Scope::Memory).unwrap();
    let later = now + std::time::Duration::from_secs(5);
    sweep(&dir, &socket, later);
    assert!(tickets[0].exists());
    assert!(!tickets[1].exists());
    assert!(fresh.exists());
    assert!(elsewhere_path.exists());
    assert!(!memory.path.exists());
    sweep(
        &dir,
        &socket,
        now + day * 31 + std::time::Duration::from_secs(5),
    );
    assert!(!fresh.exists());
    drop(memory);
    std::fs::remove_dir_all(dir).unwrap();
}
