use super::{DISABLED, Scope};
use crate::command::{Agent, Printed, Session, exit};
use serde_json::{Value, json};
use std::path::Path;

const USAGE: &str = "Use --client <handle> guide, skills list, skills show <id>, memory list, memory search <text>, memory read <id>, history search <text> or history read <id>. Add --offset <number> to a list or search. Results are JSON.";
const TASKS: &str = "Use --client <handle> task submit <key> <text|->, task list, task wait <id> [seconds], task status|read|stop|archive|delete <id>, task resume <id> [text|-], or task queue|steer <id> <text|->. A dash reads the text from stdin. Reuse the same key if submission is interrupted.";
const CLOSED: &str = "The local client disconnected. Check its access in Settings › Developers.";

fn arguments(words: &[String]) -> Option<(&'static str, Value)> {
    let mut args = json!({});
    let words = if let [head @ .., flag, offset] = words
        && flag == "--offset"
    {
        args["offset"] = Value::from(offset.parse::<u32>().ok()?);
        head
    } else {
        words
    };
    let (name, value) = match words {
        [one] if one == "guide" || one == "help" => ("guide", None),
        [group, action] if action == "list" && group == "memory" => ("memory_list", None),
        [group, action] if action == "list" && group == "skills" => ("skills_list", None),
        [group, action, value] if !value.trim().is_empty() => {
            let name = match (group.as_str(), action.as_str()) {
                ("skills", "show") => "skills_show",
                ("memory", "search") => "memory_search",
                ("memory", "read") => "memory_read",
                ("history", "search") => "history_search",
                ("history", "read") => "history_read",
                _ => return None,
            };
            (name, Some(value))
        }
        _ => return None,
    };
    if args.get("offset").is_some() && !(name.ends_with("_list") || name.ends_with("_search")) {
        return None;
    }
    if let Some(value) = value {
        let field = if name.ends_with("_search") {
            "query"
        } else {
            "id"
        };
        args[field] = json!(value);
    }
    Some((name, args))
}

fn fail(code: i32, kind: &str, message: &str) -> Printed {
    Printed {
        out: String::new(),
        err: format!("{}\n", json!({"error":kind,"message":message})),
        code,
    }
}
pub fn run(
    root: &Path,
    args: &[String],
    input: impl std::io::Read + Send + 'static,
    output: impl std::io::Write,
) -> Printed {
    let disabled = || fail(exit::DISABLED, "disabled", DISABLED);
    let usage = || fail(exit::USAGE, "usage", USAGE);
    let [id, words @ ..] = args else {
        return usage();
    };
    let Some(scope) = Scope::from_id(id) else {
        return disabled();
    };
    let mcp = matches!(words,[key] if key=="--mcp");
    let Some(connection) = super::read(root, id) else {
        return disabled();
    };
    if mcp {
        return match crate::bridge::run(&connection.socket, &connection.token, None, input, output)
        {
            Ok(()) => Printed {
                out: String::new(),
                err: String::new(),
                code: 0,
            },
            Err(_) => disabled(),
        };
    }
    let words = words.strip_suffix(&["--json".to_owned()]).unwrap_or(words);
    let (name, arguments) =
        if scope == Scope::Trigger || words.first().is_some_and(|word| word == "fire") {
            if scope != Scope::Trigger {
                return disabled();
            }
            let parsed = match words {
                [one] if one == "guide" || one == "help" => Some(("guide", json!({}))),
                _ => super::trigger::arguments(words),
            };
            let Some(parsed) = parsed else {
                return fail(exit::USAGE, "usage", super::trigger::USAGE);
            };
            parsed
        } else if words.first().is_some_and(|word| word == "task") {
            if scope != Scope::Tasks {
                return disabled();
            }
            let Some(parsed) = super::jobs::arguments(words, input) else {
                return fail(exit::USAGE, "usage", TASKS);
            };
            parsed
        } else {
            let Some(parsed) = arguments(words) else {
                return if scope == Scope::Tasks {
                    fail(exit::USAGE, "usage", TASKS)
                } else {
                    usage()
                };
            };
            parsed
        };
    if !scope.allows(name) {
        return disabled();
    }
    dispatch(root, id, scope, connection, name, arguments)
}

pub(crate) fn message(root: &Path, id: &str, args: Value) -> Printed {
    let Some(connection) =
        super::read(root, id).filter(|_| Scope::from_id(id) == Some(Scope::Tasks))
    else {
        return fail(exit::DISABLED, "disabled", DISABLED);
    };
    dispatch(
        root,
        id,
        Scope::Tasks,
        connection,
        crate::peer::message::TOOL,
        args,
    )
}

fn dispatch(
    root: &Path,
    id: &str,
    scope: Scope,
    connection: super::Connection,
    name: &str,
    arguments: Value,
) -> Printed {
    let disabled = || fail(exit::DISABLED, "disabled", DISABLED);
    let agent = Agent {
        token: connection.token,
        address: connection.socket,
    };
    let mut client = match Session::open(&agent, "Local client", None) {
        Ok(session) => session,
        Err((exit::NOT_RUNNING, _)) => return fail(exit::NOT_RUNNING, "unavailable", CLOSED),
        Err(_) => return disabled(),
    };
    let Ok(result) = client.request("tools/call", json!({"name":name,"arguments":arguments}))
    else {
        if super::read(root, id).is_none() {
            return disabled();
        }
        return fail(exit::NOT_RUNNING, "disconnected", CLOSED);
    };
    let Some(text) = result.pointer("/content/0/text").and_then(Value::as_str) else {
        return fail(exit::REFUSED, "failed", "The browser returned no result.");
    };
    if result["isError"] == true {
        if text == DISABLED {
            return disabled();
        }
        return fail(exit::REFUSED, "refused", text);
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return fail(exit::REFUSED, "failed", "The response couldn’t be read.");
    };
    let outcome = value.get("outcome").and_then(Value::as_str);
    let code = match outcome {
        _ if scope == Scope::Trigger && name == "routine_fire" => match outcome {
            Some("started" | "duplicate") => 0,
            Some("busy" | "capped") => exit::CONFLICT,
            _ => exit::REFUSED,
        },
        _ if scope != Scope::Tasks => 0,
        Some("refused") => exit::REFUSED,
        Some("failed") => exit::FAILED,
        Some("cancelled") => exit::CANCELLED,
        Some("timeout") => exit::TIMEOUT,
        Some("active" | "conflict") => exit::CONFLICT,
        _ => 0,
    };
    Printed {
        out: format!("{value}\n"),
        err: String::new(),
        code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_calls_are_translated() {
        let parse =
            |word: &str| arguments(&word.split(' ').map(str::to_string).collect::<Vec<_>>());
        assert_eq!(parse("guide"), Some(("guide", json!({}))));
        assert_eq!(
            parse("memory search coffee --offset 10"),
            Some(("memory_search", json!({"query":"coffee","offset":10})))
        );
        assert_eq!(
            parse("skills show item"),
            Some(("skills_show", json!({"id":"item"})))
        );
        assert_eq!(
            parse("history read 8"),
            Some(("history_read", json!({"id":"8"})))
        );
        for line in [
            "memory write text",
            "skills show id --offset 1",
            "history list",
            "guide --as owner",
            "memory read",
            "memory search a b",
            "memory list --offset -4",
            "eval code",
        ] {
            assert_eq!(parse(line), None, "{line}");
        }
    }
}
