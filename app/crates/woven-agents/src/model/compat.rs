use serde_json::{Value, json};

use super::{
    Caps, Delta, Item, Listed, Part, Reader, Request, Stop, Thinking, Wire, args_of, fresh_id,
    text_of,
};

const CONTEXT: u32 = 8192;

pub struct Compat;

impl Wire for Compat {
    fn maker(&self) -> &'static str {
        "compat"
    }

    fn listing(&self) -> &'static str {
        "/models"
    }

    fn auth(&self, key: &str) -> Vec<(&'static str, String)> {
        vec![("authorization", format!("Bearer {key}"))]
    }

    fn models(&self, listing: &Value) -> Vec<Listed> {
        let models = listing.get("data").and_then(Value::as_array);
        models
            .into_iter()
            .flatten()
            .filter_map(|model| {
                let id = model.get("id")?.as_str()?.to_string();
                let name = model
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string();
                let mut caps = Caps::plain(
                    model
                        .get("context_length")
                        .and_then(Value::as_u64)
                        .map_or(CONTEXT, |context| context as u32),
                );
                let takes = |what: &str| {
                    model
                        .get("supported_parameters")
                        .and_then(Value::as_array)
                        .map(|all| all.iter().any(|it| it.as_str() == Some(what)))
                };
                if let Some(tools) = takes("tools") {
                    caps.tools = tools;
                    caps.parallel_tools = tools;
                }
                if takes("reasoning") == Some(true) {
                    caps.thinking = Thinking::Summaries;
                }
                if takes("reasoning_effort") == Some(true)
                    && let Some(levels) = model["supported_reasoning_efforts"].as_array()
                {
                    for level in ["none", "minimal", "low", "medium", "high", "xhigh", "max"] {
                        if levels.iter().any(|entry| entry == level) {
                            caps.efforts.push(level.to_string());
                        }
                    }
                }
                caps.structured = takes("structured_outputs") == Some(true);
                caps.images_in = model
                    .pointer("/architecture/input_modalities")
                    .and_then(Value::as_array)
                    .is_some_and(|all| all.iter().any(|it| it.as_str() == Some("image")));
                Some(Listed { id, name, caps })
            })
            .collect()
    }

    fn call(&self, model: &str, request: &Request) -> (String, Value) {
        let mut body = json!({
            "model": model,
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": request.max_out,
            "messages": messages(request),
        });
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|tool| {
                    json!({ "type": "function", "function": {
                        "name": tool.name, "description": tool.description, "parameters": tool.schema,
                    } })
                })
                .collect();
            if !request.calls {
                body["tool_choice"] = json!("none");
            }
        }
        if let Some(effort) = &request.effort {
            body["reasoning_effort"] = json!(effort);
        }
        if let Some(schema) = &request.schema {
            body["response_format"] = json!({ "type": "json_schema", "json_schema": {
                "name": "answer", "schema": schema, "strict": true,
            } });
        }
        ("/chat/completions".into(), body)
    }

    fn reader(&self) -> Box<dyn Reader> {
        Box::new(Chunks::default())
    }
}

fn messages(request: &Request) -> Vec<Value> {
    let mut messages = vec![json!({ "role": "system", "content": request.instructions })];
    let mut pictures = Vec::new();
    for item in &request.items {
        if !matches!(item, Item::Result { .. }) && !pictures.is_empty() {
            messages.push(json!({ "role": "user", "content": std::mem::take(&mut pictures) }));
        }
        match item {
            Item::User(parts) => {
                messages.push(json!({ "role": "user", "content": content(parts) }))
            }
            Item::Said(text) => messages.push(json!({ "role": "assistant", "content": text })),
            Item::Thought(_) => {}
            Item::Call { id, name, args } => {
                let call = json!({ "id": id, "type": "function", "function": {
                    "name": name, "arguments": args.to_string(),
                } });
                match messages.last_mut() {
                    Some(last) if last["role"] == "assistant" => {
                        match last["tool_calls"].as_array_mut() {
                            Some(calls) => calls.push(call),
                            None => last["tool_calls"] = json!([call]),
                        }
                    }
                    _ => messages.push(
                        json!({ "role": "assistant", "content": null, "tool_calls": [call] }),
                    ),
                }
            }
            Item::Result { id, parts, .. } => {
                messages
                    .push(json!({ "role": "tool", "tool_call_id": id, "content": text_of(parts) }));
                pictures.extend(parts.iter().filter_map(|part| match part {
                    Part::Image { .. } => Some(part_of(part)),
                    Part::Text(_) => None,
                }));
            }
        }
    }
    if !pictures.is_empty() {
        messages.push(json!({ "role": "user", "content": pictures }));
    }
    messages
}

fn content(parts: &[Part]) -> Value {
    match parts.iter().all(|part| matches!(part, Part::Text(_))) {
        true => json!(text_of(parts)),
        false => parts.iter().map(part_of).collect(),
    }
}

fn part_of(part: &Part) -> Value {
    match part {
        Part::Text(text) => json!({ "type": "text", "text": text }),
        Part::Image { media, base64 } => {
            json!({ "type": "image_url", "image_url": { "url": format!("data:{media};base64,{base64}") } })
        }
    }
}

#[derive(Default)]
struct Chunks {
    calls: Vec<(u64, String, String, String)>,
    stop: Option<Stop>,
}

impl Chunks {
    fn finish(&mut self) -> Vec<Delta> {
        let Some(stop) = self.stop.take() else {
            return Vec::new();
        };
        self.calls.sort_by_key(|call| call.0);
        let mut deltas: Vec<Delta> = self
            .calls
            .drain(..)
            .map(|(_, id, name, args)| Delta::Call {
                id: match id.is_empty() {
                    true => fresh_id(),
                    false => id,
                },
                name,
                args: args_of(&args),
            })
            .collect();
        let stop = match deltas.is_empty() {
            true => stop,
            false => Stop::Calls,
        };
        deltas.push(Delta::Ended(stop));
        deltas
    }
}

impl Reader for Chunks {
    fn event(&mut self, _: Option<&str>, data: &str) -> Vec<Delta> {
        if data.trim() == "[DONE]" {
            return self.finish();
        }
        let Ok(chunk) = serde_json::from_str::<Value>(data) else {
            return Vec::new();
        };
        let mut deltas = Vec::new();
        if let Some(message) = chunk.pointer("/error/message").and_then(Value::as_str) {
            return vec![Delta::Failed(super::Failure::Other(message.into()))];
        }
        let choice = chunk.pointer("/choices/0");
        let delta = choice.and_then(|choice| choice.get("delta"));
        let thinking = ["reasoning_content", "reasoning"]
            .into_iter()
            .find_map(|key| {
                let text = delta?.get(key)?.as_str()?;
                (!text.is_empty()).then_some(text)
            });
        if let Some(text) = thinking {
            deltas.push(Delta::Thinking(text.into()));
        }
        if let Some(text) = delta
            .and_then(|delta| delta.get("content"))
            .and_then(Value::as_str)
            && !text.is_empty()
        {
            deltas.push(Delta::Text(text.into()));
        }
        let calls = delta
            .and_then(|delta| delta.get("tool_calls"))
            .and_then(Value::as_array);
        for call in calls.into_iter().flatten() {
            let index = call.get("index").and_then(Value::as_u64).unwrap_or(0);
            let at = match self.calls.iter().position(|call| call.0 == index) {
                Some(at) => at,
                None => {
                    self.calls
                        .push((index, String::new(), String::new(), String::new()));
                    self.calls.len() - 1
                }
            };
            let (_, id, name, args) = &mut self.calls[at];
            if let Some(piece) = call.get("id").and_then(Value::as_str) {
                id.push_str(piece);
            }
            if let Some(piece) = call.pointer("/function/name").and_then(Value::as_str) {
                name.push_str(piece);
            }
            if let Some(piece) = call.pointer("/function/arguments").and_then(Value::as_str) {
                args.push_str(piece);
            }
        }
        if let Some(reason) = choice
            .and_then(|choice| choice.get("finish_reason"))
            .and_then(Value::as_str)
        {
            self.stop = Some(match reason {
                "length" => Stop::Length,
                "tool_calls" => Stop::Calls,
                _ => Stop::Done,
            });
        }
        if let Some(usage) = chunk.get("usage").filter(|usage| usage.is_object()) {
            let count = |key: &str| {
                usage
                    .get(key)
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
            };
            if let Some((input, output)) = count("prompt_tokens").zip(count("completion_tokens")) {
                deltas.push(Delta::Usage { input, output });
            }
        }
        deltas
    }

    fn end(&mut self) -> Vec<Delta> {
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn chunk(delta: Value) -> String {
        json!({ "choices": [{ "delta": delta }] }).to_string()
    }

    #[test]
    fn effort_choices_need_both_the_parameter_and_explicit_levels() {
        let listing = json!({"data":[
            {"id":"plain", "supported_parameters":["reasoning"]},
            {"id":"silent", "supported_parameters":["reasoning_effort"]},
            {"id":"missing", "supported_reasoning_efforts":["low"]},
            {"id":"local", "supported_parameters":["tools","reasoning_effort"],
             "supported_reasoning_efforts":["xhigh","low","low","surprise",true,{"name":"max"}]}
        ]});
        let models = Compat.models(&listing);
        assert_eq!(models.len(), 4);
        assert!(models[..3].iter().all(|m| m.caps.efforts.is_empty()));
        assert_eq!(models[3].caps.efforts, ["low", "xhigh"]);
        assert!(models[3].caps.tools);
    }

    #[test]
    fn a_calls_index_names_it_and_is_never_a_length() {
        let mut chunks = Chunks::default();
        let huge = 1u64 << 40;
        for index in [u64::MAX, huge, 0] {
            chunks.event(
                None,
                &chunk(json!({ "tool_calls": [{
                    "index": index,
                    "id": format!("c{index}"),
                    "function": { "name": "read", "arguments": "{}" },
                }] })),
            );
        }
        assert_eq!(chunks.calls.len(), 3);
        let done = json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] });
        chunks.event(None, &done.to_string());
        let ids: Vec<String> = (chunks.event(None, "[DONE]").into_iter())
            .filter_map(|delta| match delta {
                Delta::Call { id, .. } => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            ids,
            [
                "c0".to_string(),
                format!("c{huge}"),
                format!("c{}", u64::MAX)
            ]
        );
    }

    #[test]
    fn thinking_sent_in_both_fields_comes_once() {
        let mut chunks = Chunks::default();
        let both = chunk(json!({ "reasoning_content": "Hm.", "reasoning": "Hm." }));
        assert_eq!(chunks.event(None, &both), [Delta::Thinking("Hm.".into())]);
        let one = chunk(json!({ "reasoning": "Ok." }));
        assert_eq!(chunks.event(None, &one), [Delta::Thinking("Ok.".into())]);
    }
}
