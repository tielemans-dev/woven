use serde_json::{Value, json};

pub const GUIDE: &str = "Fire a routine the user approved in Woven for this client. Use routine_fire with a unique event key of 1 to 64 letters, digits, dashes or underscores. Reusing a key returns duplicate and starts nothing. busy or capped means nothing started; do not retry automatically. A trigger carries no text, model, recipient or content, returns no results, and has no browser, memory or history access.";
pub const TOOLS: [(&str, &str); 1] = [(
    "routine_fire",
    "Start the approved routine once for a unique event key. Reusing a key starts nothing. Returns only the outcome.",
)];
pub(super) const USAGE: &str = "Use --client <handle> fire <key> or guide. The key is 1 to 64 letters, digits, dashes or underscores; reuse it only for the same event. Results are JSON.";

pub fn tool() -> Value {
    json!({
        "name":TOOLS[0].0,"description":TOOLS[0].1,
        "inputSchema":{"type":"object",
            "properties":{"key":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,64}$"}},
            "required":["key"],"additionalProperties":false},
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":true}
    })
}

pub fn parse(args: &Value) -> Option<&str> {
    let input = args.as_object()?;
    if input.len() != 1 {
        return None;
    }
    let key = input.get("key")?.as_str()?;
    ((1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
    .then_some(key)
}

pub(super) fn arguments(words: &[String]) -> Option<(&'static str, Value)> {
    let [verb, key] = words else {
        return None;
    };
    let args = json!({ "key": key });
    (verb == "fire" && parse(&args).is_some()).then_some((TOOLS[0].0, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_valid_key_is_accepted() {
        let max = "a".repeat(64);
        for key in ["a", "Nightly-run_2", max.as_str()] {
            assert_eq!(parse(&json!({ "key": key })), Some(key));
        }
        for bad in [
            json!({}),
            json!({"key":""}),
            json!({"key":"a".repeat(65)}),
            json!({"key":"a b"}),
            json!({"key":"a/b"}),
            json!({"key":"ü"}),
            json!({"key":"a\n"}),
            json!({"key":7}),
            json!({"key":null}),
            json!({"key":["a"]}),
            json!({"key":"a","text":"hi"}),
            json!({"key":"a","model":"x"}),
            json!({"id":"a"}),
            json!("a"),
            json!(["a"]),
            Value::Null,
        ] {
            assert_eq!(parse(&bad), None, "{bad}");
        }
    }

    #[test]
    fn cli_words_translate_only_to_fire() {
        let words = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            arguments(&words("fire build-42")),
            Some(("routine_fire", json!({"key":"build-42"})))
        );
        for line in [
            "fire",
            "fire a b",
            "fire a/b",
            "fire a.b",
            "start a",
            "task submit a hi",
        ] {
            assert_eq!(arguments(&words(line)), None, "{line}");
        }
    }

    #[test]
    fn tool_schema_matches_parser() {
        let tool = tool();
        assert_eq!(tool["inputSchema"]["required"], json!(["key"]));
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["annotations"]["readOnlyHint"], false);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
        assert_eq!(tool["annotations"]["idempotentHint"], true);
    }
}
