use super::companion::Companion;
use super::pairing::now;
use super::registry::Registry;
use crate::command::{Printed, exit};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::Duration;

const HELP: &str = "Use woven host listen <name> <private-ip:port>, host work <name> <private-ip:port> <loopback-base> <model>, host list, host status|profiles|alerts|use|forget <name>, or --host <name|@> guide|task …|message|--mcp. The message command reads one JSON message on stdin. Use port 0 for an available port. Type stop in the listening terminal to disconnect.";
const OFFLINE: &str =
    "This host is offline or the pairing has expired. Check its status and reconnect in Woven.";
const UNAVAILABLE: &str = "Choose a paired host by name. Use woven host list to see your devices.";

fn fail(code: i32, kind: &str, message: &str) -> Printed {
    Printed {
        out: String::new(),
        err: format!("{}\n", json!({"error":kind,"message":message})),
        code,
    }
}
fn done(value: Value) -> Printed {
    Printed {
        out: format!("{value}\n"),
        err: String::new(),
        code: 0,
    }
}

pub fn run(
    root: &Path,
    args: &[String],
    input: impl Read + Send + 'static,
    output: impl Write,
    prompts: impl Write,
) -> Printed {
    let usage = || fail(exit::USAGE, "usage", HELP);
    let unknown = || fail(exit::UNKNOWN, "unknown", UNAVAILABLE);
    let offline = || fail(exit::NOT_RUNNING, "offline", OFFLINE);
    let cannot_save = || {
        fail(
            exit::FAILED,
            "storage",
            "Couldn’t open the private list of paired hosts.",
        )
    };
    if args.iter().map(String::as_str).eq(["host", "help"]) {
        return done(json!({"help":HELP}));
    }
    if !root.exists() && std::fs::create_dir_all(root).is_err() {
        return cannot_save();
    }
    let Ok(registry) = Registry::open(root) else {
        return cannot_save();
    };
    match args {
        [flag, alias, words @ ..] if flag == "--host" && !words.is_empty() => {
            let Ok(item) = registry.get(alias) else {
                return unknown();
            };
            if !item.online {
                return offline();
            }
            if !matches!(
                words.first().map(String::as_str),
                Some("task" | "guide" | "help" | "--mcp" | "message")
            ) {
                return usage();
            }
            let result = if words[0] == "message" {
                use super::message::{MAX_PACKET, Message};
                if words.len() != 1 {
                    return usage();
                }
                let mut raw = Vec::new();
                if input.take(MAX_PACKET + 1).read_to_end(&mut raw).is_err()
                    || raw.len() as u64 > MAX_PACKET
                {
                    return usage();
                }
                let Ok(msg) = serde_json::from_slice::<Message>(&raw) else {
                    return fail(
                        exit::USAGE,
                        "message",
                        "Read one JSON message with bot, sender, thread, id, kind, author and text from stdin.",
                    );
                };
                let args = json!(msg);
                if Message::parse(&args).is_none() {
                    return fail(
                        exit::USAGE,
                        "message",
                        "Check the sender, thread, delivery id and text. Attach up to two .txt or .md files of 8 KiB each, 16 KiB total including the prompt.",
                    );
                }
                crate::local::message(&registry.0, &item.client, args)
            } else {
                let mut local = vec![item.client];
                local.extend_from_slice(words);
                crate::local::run(&registry.0, &local, input, output)
            };
            if matches!(result.code, exit::DISABLED | exit::NOT_RUNNING) {
                return offline();
            }
            result
        }
        [host, list] if host == "host" && list == "list" => match registry.list() {
            Ok(records) => {
                done(json!({"hosts":records.iter().map(|r|r.status()).collect::<Vec<_>>()}))
            }
            Err(_) => cannot_save(),
        },
        [host, command, alias] if host == "host" => {
            let Ok(item) = registry.get(alias) else {
                return unknown();
            };
            match command.as_str() {
                "status" => done(item.status()),
                "profiles" => done(json!({"name":item.name,"profiles":[item.host.profile]})),
                "alerts" => done(json!({"name":item.name,"alerts":item.notices})),
                "use" if !item.online => offline(),
                "use" => match registry.select(&item) {
                    Ok(()) => done(json!({"selected":item.name,"profile":item.host.profile})),
                    Err(_) => cannot_save(),
                },
                "forget" if alias == "@" => usage(),
                "forget" => match registry.forget(alias) {
                    Ok(()) => done(json!({"forgot":alias})),
                    Err(_) => fail(
                        exit::CONFLICT,
                        "active",
                        "Type stop in the listening terminal before forgetting this host.",
                    ),
                },
                _ => usage(),
            }
        }
        [host, action, name, address, rest @ ..]
            if host == "host" && matches!(action.as_str(), "work" | "listen") =>
        {
            let Ok(address) = address.parse() else {
                return usage();
            };
            let peer = match (action.as_str(), rest) {
                ("work", [base, model]) => {
                    let model = match super::worker_model::LocalModel::new(base, model) {
                        Ok(model) => model,
                        Err(why) => return fail(exit::USAGE, "model", why),
                    };
                    Companion::work(&registry, name, address, model)
                }
                ("listen", []) => Companion::bind(&registry, name, address),
                _ => return usage(),
            };
            let Ok(peer) = peer else {
                return fail(
                    exit::CONFLICT,
                    "unavailable",
                    "Use a new name and an available private IP address and port. Forget an offline pairing before reusing its name.",
                );
            };
            listen(peer, &registry, input, output, prompts)
        }
        _ => usage(),
    }
}

pub(super) fn listen(
    peer: Companion,
    root: &Registry,
    input: impl Read + Send + 'static,
    mut output: impl Write,
    mut prompts: impl Write,
) -> Printed {
    let bad = || {
        fail(
            exit::REFUSED,
            "invalid",
            "The response didn’t match this request. Start again on both devices.",
        )
    };
    let timeout = || {
        fail(
            exit::TIMEOUT,
            "expired",
            "The pairing expired. Start a new request.",
        )
    };
    let failed = || {
        fail(
            exit::FAILED,
            "unavailable",
            "Couldn’t run this private connection.",
        )
    };
    if writeln!(output, "{}", peer.offer.invitation())
        .and_then(|_| output.flush())
        .is_err()
    {
        return failed();
    }
    if writeln!(prompts,
        "In Woven › Settings › Channels, review this request and paste Woven’s response here within an hour. Exchange both texts directly or over a trusted channel."
    ).and_then(|_|prompts.flush()).is_err(){return failed();}
    let worker = peer.offer.purpose == super::Purpose::Worker;
    if worker && writeln!(prompts,"This worker accepts one owner and runs reviewed text on the selected local model. Keep this terminal open. Type stop to end the pairing.").is_err(){
        return failed();
    }
    let (answer, rx) = std::sync::mpsc::sync_channel(1);
    let (stop, ending) = tokio::sync::oneshot::channel();
    if std::thread::Builder::new()
        .name("woven-peer-input".into())
        .spawn(move || {
            let mut reader = BufReader::new(input);
            let mut value = String::new();
            if reader.by_ref().take(1538).read_line(&mut value).is_err()
                || value.len() > 1537
                || answer.send(value).is_err()
            {
                return;
            }
            loop {
                let mut line = String::new();
                match reader.by_ref().take(128).read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        if worker {
                            let _ = stop.send(());
                        }
                        break;
                    }
                    Ok(128) => {
                        if !line.ends_with('\n') && reader.skip_until(b'\n').is_err() {
                            break;
                        }
                        continue;
                    }
                    Ok(_) => {}
                }
                if line.trim() == "stop" {
                    let _ = stop.send(());
                    break;
                }
            }
        })
        .is_err()
    {
        return failed();
    }
    let answer = match rx.recv_timeout(Duration::from_secs(peer.offer.until.saturating_sub(now())))
    {
        Ok(answer) => answer,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return timeout(),
        Err(_) => return bad(),
    };
    if peer.offer.client_pin(&answer).is_err() {
        return bad();
    }
    if writeln!(
        prompts,
        "Compare {} with Woven before connecting. Type stop here to disconnect.",
        peer.offer.verification(&answer)
    )
    .and_then(|_| prompts.flush())
    .is_err()
    {
        return failed();
    }
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return failed();
    };
    let result = rt.block_on(peer.serve(root, &answer, ending));
    rt.shutdown_timeout(std::time::Duration::from_secs(2));
    match result {
        Ok(()) => done(json!({"status":"disconnected"})),
        Err(err) if err.kind() == std::io::ErrorKind::TimedOut => timeout(),
        Err(_) => failed(),
    }
}
