use super::{Error, clean};
use serde_json::Value;

const BAD: Error =
    "These arguments don’t match the tool’s schema. Check the names, types and required fields.";
const UNSUPPORTED: Error = "This tool uses an unsupported schema.";
const SENSITIVE: Error =
    "Tools for credentials, cookies, browser scripts and command execution are unavailable.";

fn blocked(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['-', '.', '_'], "");
    [
        "password",
        "credential",
        "passphrase",
        "cookie",
        "autofill",
        "privatekey",
        "accesstoken",
        "refreshtoken",
        "apikey",
        "authorization",
        "sessionid",
        "secret",
        "keychain",
        "vault",
        "shell",
        "terminal",
        "javascript",
        "script",
        "evaluate",
        "exec",
        "command",
        "runjs",
        "runpython",
        "runfile",
        "gettoken",
        "bearer",
    ]
    .iter()
    .any(|key| name.contains(key))
}

fn short(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn check(schema: &Value, value: &Value, depth: usize) -> Result<(), Error> {
    let obj = schema.as_object().ok_or(UNSUPPORTED)?;
    if depth > 8
        || obj.keys().any(|s| {
            !matches!(
                s.as_str(),
                "$schema"
                    | "title"
                    | "description"
                    | "type"
                    | "default"
                    | "examples"
                    | "deprecated"
                    | "enum"
                    | "const"
                    | "required"
                    | "properties"
                    | "additionalProperties"
                    | "items"
                    | "minItems"
                    | "maxItems"
                    | "minLength"
                    | "maxLength"
                    | "minimum"
                    | "maximum"
            )
        })
    {
        return Err(UNSUPPORTED);
    }
    if let Some(choices) = obj.get("enum")
        && !choices.as_array().is_some_and(|a| a.contains(value))
    {
        return Err(BAD);
    }
    if obj.get("const").is_some_and(|x| x != value) {
        return Err(BAD);
    }
    let length = |size: usize, min: &str, max: &str| -> Result<(), Error> {
        if let Some(lower) = obj.get(min)
            && (size as u64) < lower.as_u64().ok_or(UNSUPPORTED)?
        {
            return Err(BAD);
        }
        if let Some(upper) = obj.get(max)
            && size as u64 > upper.as_u64().ok_or(UNSUPPORTED)?
        {
            return Err(BAD);
        }
        Ok(())
    };
    match obj.get("type").and_then(Value::as_str).ok_or(UNSUPPORTED)? {
        "object" => {
            let args = value.as_object().ok_or(BAD)?;
            if obj
                .get("additionalProperties")
                .is_some_and(|v| !v.is_boolean())
            {
                return Err(UNSUPPORTED);
            }
            if let Some(required) = obj.get("required") {
                for name in required.as_array().ok_or(UNSUPPORTED)? {
                    if !args.contains_key(name.as_str().ok_or(UNSUPPORTED)?) {
                        return Err(BAD);
                    }
                }
            }
            for (key, v) in args {
                if !short(key) || blocked(key) {
                    return Err(SENSITIVE);
                }
                check(
                    schema
                        .get("properties")
                        .and_then(|p| p.get(key))
                        .ok_or(BAD)?,
                    v,
                    depth + 1,
                )?;
            }
        }
        "array" => {
            let values = value.as_array().ok_or(BAD)?;
            length(values.len(), "minItems", "maxItems")?;
            for item in values {
                check(obj.get("items").ok_or(UNSUPPORTED)?, item, depth + 1)?;
            }
        }
        "integer" | "number" => {
            if schema["type"] == "integer" && !(value.is_u64() || value.is_i64()) {
                return Err(BAD);
            }
            let number = value.as_f64().ok_or(BAD)?;
            if let Some(min) = obj.get("minimum")
                && number < min.as_f64().ok_or(UNSUPPORTED)?
            {
                return Err(BAD);
            }
            if let Some(max) = obj.get("maximum")
                && number > max.as_f64().ok_or(UNSUPPORTED)?
            {
                return Err(BAD);
            }
        }
        "string" => {
            let s = value.as_str().ok_or(BAD)?;
            if !clean(s) || s.to_ascii_lowercase().contains("javascript:") {
                return Err(SENSITIVE);
            }
            length(s.chars().count(), "minLength", "maxLength")?;
        }
        "boolean" if value.is_boolean() => {}
        "null" if value.is_null() => {}
        _ => return Err(BAD),
    }
    Ok(())
}

pub(super) fn allowed(name: &str) -> bool {
    short(name) && !blocked(name)
}

pub(super) fn validate(name: &str, schema: &Value, args: &Value) -> Result<(), Error> {
    if !allowed(name) {
        return Err(SENSITIVE);
    }
    if schema["type"] != "object" || !args.is_object() || args.to_string().len() > 4096 {
        return Err(BAD);
    }
    check(schema, args, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_dangerous_names_unknown_keys_and_bad_types() {
        let schema = json!({"type":"object","required":["n"],"properties":{"n":{"type":"integer","minimum":1,"maximum":4},"id":{"type":"string","enum":["first","second"]},"password":{"type":"string"}}});
        assert!(validate("project.list", &schema, &json!({"n":1,"id":"second"})).is_ok());
        for v in [
            json!({"n":0}),
            json!({"n":1,"password":"x"}),
            json!({"n":2.5}),
            json!({"n":4,"arg":"x"}),
            json!([]),
            json!({"n":2,"id":"x"}),
        ] {
            assert!(validate("list", &schema, &v).is_err());
        }
        assert_eq!(
            validate("read_Cookies", &schema, &json!({"n":1})),
            Err(SENSITIVE)
        );
        assert_eq!(
            validate("x", &json!({"type":"object","oneOf":[]}), &json!({})),
            Err(UNSUPPORTED)
        );
    }
}
