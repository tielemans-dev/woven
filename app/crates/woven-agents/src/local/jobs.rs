use serde_json::{Value, json};
use std::io::Read;

pub const GUIDE: &str = "Text-only tasks in this profile. Use task_submit once with a unique request key. Reusing the key with identical text returns the same task. The user approves prompts, changes and each result read in Woven. Use task_status or task_wait to follow an existing id. A timeout does not stop or resubmit it. Stop before archiving. Delete only archived tasks. No browsing, tools, files, memories or history are available.";
pub const MAX_TEXT: usize = 16 * 1024;
pub const WAIT: u64 = 45;
pub const TOOLS: [(&str, &str); 11] = [
    (
        "task_submit",
        "Request a new text-only task. Reuse the key on a retry. The user chooses the model and reviews the prompt.",
    ),
    (
        "task_list",
        "List this grant’s task IDs and states. No prompts or answers.",
    ),
    (
        "task_status",
        "Inspect a task state without reading its contents.",
    ),
    (
        "task_wait",
        "Wait for a task to finish. Timeout leaves the task running. Do not resubmit it.",
    ),
    (
        "task_read",
        "Request the exact answer for a completed task. Requires a separate approval.",
    ),
    (
        "task_resume",
        "Continue a finished task with text. Without text, restore an archived task or retry a failed turn.",
    ),
    (
        "task_queue",
        "Ask to queue another message after the current turn.",
    ),
    (
        "task_steer",
        "Ask to send a message during the current turn.",
    ),
    (
        "task_stop",
        "Stop an active task. A stopped task cannot provide a result.",
    ),
    ("task_archive", "Archive a finished task after approval."),
    (
        "task_delete",
        "Permanently remove an archived task after approval.",
    ),
];

pub fn tool(name: &str, description: &str) -> Value {
    let mut props = json!({});
    let mut required = Vec::new();
    if name == "task_submit" {
        props["key"] = json!({"type":"string","pattern":"^[A-Za-z0-9_-]{1,64}$"});
        required.push("key");
    } else if name != "task_list" {
        props["id"] = json!({"type":"string","pattern":"^job-[a-f0-9]{32}$"});
        required.push("id");
    }
    if matches!(
        name,
        "task_submit" | "task_queue" | "task_steer" | "task_resume"
    ) {
        props["text"] = json!({"type":"string","minLength":1,"maxLength":MAX_TEXT});
        if name != "task_resume" {
            required.push("text");
        }
    }
    if name == "task_wait" {
        props["seconds"] = json!({"type":"integer","minimum":0,"maximum":WAIT,"default":30});
    }
    let sends = matches!(
        name,
        "task_submit" | "task_queue" | "task_steer" | "task_resume"
    );
    json!({
        "name":name,"description":description,
        "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
        "annotations":{"readOnlyHint":matches!(name,"task_list"|"task_status"|"task_wait"|"task_read"),
            "destructiveHint":matches!(name,"task_delete"|"task_stop"|"task_steer"),
            "openWorldHint":sends}
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    pub id: &'a str,
    pub text: Option<&'a str>,
    pub seconds: u64,
}

pub fn parse<'a>(name: &str, args: &'a Value) -> Option<Request<'a>> {
    let input = args.as_object()?;
    let fields = input.len();
    let mut expected = 0;
    let id = match name {
        "task_list" => "",
        "task_submit" => {
            expected += 1;
            let key = input.get("key")?.as_str()?;
            if !(1..=64).contains(&key.len())
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return None;
            }
            key
        }
        name if TOOLS.iter().any(|(n, _)| *n == name) => {
            expected += 1;
            let id = input.get("id")?.as_str()?;
            let token = id.strip_prefix("job-")?;
            if token.len() != 32
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return None;
            }
            id
        }
        _ => return None,
    };
    let text = match name {
        "task_resume" if !input.contains_key("text") => None,
        "task_submit" | "task_queue" | "task_steer" | "task_resume" => {
            expected += 1;
            let value = input.get("text")?.as_str()?;
            if value.len() > MAX_TEXT || value.trim().is_empty() {
                return None;
            }
            Some(value)
        }
        _ => None,
    };
    let seconds = if name == "task_wait" && input.contains_key("seconds") {
        expected += 1;
        input.get("seconds")?.as_u64().filter(|s| *s <= WAIT)?
    } else {
        30
    };
    (expected == fields).then_some(Request { id, text, seconds })
}

pub(super) fn arguments(words: &[String], input: impl Read) -> Option<(&'static str, Value)> {
    let [group, verb, rest @ ..] = words else {
        return None;
    };
    if group != "task" {
        return None;
    }
    let name = TOOLS
        .iter()
        .find(|(name, _)| name.strip_prefix("task_") == Some(verb))?
        .0;
    let mut args = json!({});
    if let Some(first) = rest.first() {
        args[if name == "task_submit" { "key" } else { "id" }] = json!(first);
    }
    if let [_, value] = rest {
        match name {
            "task_wait" => args["seconds"] = json!(value.parse::<u64>().ok()?),
            "task_submit" | "task_resume" | "task_queue" | "task_steer" => {
                let text = if value == "-" {
                    let mut text = String::new();
                    input
                        .take((MAX_TEXT + 1) as u64)
                        .read_to_string(&mut text)
                        .ok()?;
                    text
                } else {
                    value.to_owned()
                };
                args["text"] = json!(text);
            }
            _ => return None,
        }
    }
    if rest.len() > 2 {
        return None;
    }
    parse(name, &args)?;
    Some((name, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "job-0123456789abcdef0123456789abcdef";
    #[test]
    fn only_task_scoped_ids_and_strict_schemas() {
        for name in [
            "task_status",
            "task_read",
            "task_resume",
            "task_archive",
            "task_delete",
            "task_stop",
            "task_wait",
        ] {
            assert!(parse(name, &json!({"id":ID})).is_some());
            for other in [
                json!({"id":ID,"model":"bad"}),
                json!({"id":"task-1"}),
                json!({"id":ID,"key":"key"}),
            ] {
                assert!(parse(name, &other).is_none());
            }
        }
        assert!(parse("task_wait", &json!({"id":ID,"seconds":46})).is_none());
        assert!(parse("task_submit", &json!({"key":"foo/bar","text":"Hello"})).is_none());
        assert!(parse("task_list", &json!({"id":ID})).is_none());
        assert!(parse("task_steer", &json!({"id":ID})).is_none());
        assert!(parse("task_queue", &json!({"id":ID,"text":"😀".repeat(MAX_TEXT)})).is_none());
    }
    #[test]
    fn prompts_read_from_stdin_have_a_byte_limit() {
        let command = |s: &str| {
            s.split_ascii_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let submit = command("task submit series-1 -");
        assert_eq!(
            arguments(&submit, "one\ntwo".as_bytes()),
            Some(("task_submit", json!({"key":"series-1","text":"one\ntwo"})))
        );
        assert_eq!(
            arguments(&submit, "z".repeat(MAX_TEXT + 1).as_bytes()),
            None
        );
        assert!(arguments(&command(&format!("task wait {ID} 0")), std::io::empty()).is_some());
        assert!(arguments(&command("task unknown"), std::io::empty()).is_none());
    }
}
