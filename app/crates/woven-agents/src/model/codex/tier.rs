use super::{Cancel, Codex, Failure, Listed, Result, Session, Wire};
use crate::model::http::{Endpoint, Key};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTier {
    model: String,
    id: String,
    name: String,
    description: String,
    default: bool,
}

impl ServiceTier {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn is_default(&self) -> bool {
        self.default
    }

    pub fn has_usage_terms(&self) -> bool {
        let terms = self.description.to_ascii_lowercase();
        [
            "no extra cost",
            "no additional cost",
            "no extra usage",
            "same cost",
            "same rate",
            "standard pricing",
            "no charge",
            "included in your plan",
        ]
        .iter()
        .any(|phrase| terms.contains(phrase))
            || (terms.contains(|c: char| c.is_ascii_digit())
                && [
                    "usage",
                    "cost",
                    "price",
                    "credit",
                    "allowance",
                    "rate limit",
                    "tokens",
                    "$",
                    "€",
                    "£",
                ]
                .iter()
                .any(|unit| terms.contains(unit)))
    }

    pub fn applies_to(&self, listed: &Listed) -> bool {
        !self.default
            && self.has_usage_terms()
            && self.model == listed.id
            && listed.caps.service_tiers.contains(self)
    }

    pub fn endpoint(&self, listed: &Listed, endpoint: &Endpoint) -> Option<Arc<Endpoint>> {
        let Key::Codex(session) = endpoint.key.as_ref()? else {
            return None;
        };
        if !self.applies_to(listed) || session.tier.is_some() {
            return None;
        }
        let session = Session {
            server: session.server.clone(),
            cwd: session.cwd.clone(),
            tier: Some(self.clone()),
        };
        Some(Arc::new(Endpoint {
            key: Some(Key::Codex(Arc::new(session))),
            ..endpoint.clone()
        }))
    }
}

fn display(value: &Value, limit: usize) -> Option<&str> {
    let text = value.as_str()?;
    (!text.trim().is_empty()
        && text.trim() == text
        && text.len() <= limit
        && !text
            .chars()
            .any(|c| c.is_control() || crate::request::invisible(c)))
    .then_some(text)
}

pub(super) fn listed(model: &str, data: &Value) -> Vec<ServiceTier> {
    let Some(entries) = data["serviceTiers"].as_array().filter(|a| a.len() <= 16) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries {
        let (Some(id), Some(name), Some(description)) = (
            entry["id"].as_str(),
            display(&entry["name"], 40),
            display(&entry["description"], 320),
        ) else {
            continue;
        };
        if id.is_empty()
            || id.len() > 40
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            continue;
        }
        if entries
            .iter()
            .filter(|e| {
                e["id"] == id
                    || display(&e["name"], 40).is_some_and(|s| s.eq_ignore_ascii_case(name))
            })
            .count()
            != 1
        {
            continue;
        }
        result.push(ServiceTier {
            model: model.to_owned(),
            id: id.into(),
            name: name.into(),
            description: description.into(),
            default: data["defaultServiceTier"] == id,
        });
    }
    result
}

impl Session {
    pub(super) fn catalog(&self, cancel: &Cancel) -> Result<Vec<Listed>> {
        let mut cursor = Value::Null;
        let mut items = Vec::new();
        for _ in 0..4 {
            let page = self.server.call(
                "model/list",
                json!({
                    "limit":64,"includeHidden":false,"cursor":cursor,"modelProvider":"openai"
                }),
                cancel,
            )?;
            items.extend(Codex.models(&page));
            cursor = page["nextCursor"].clone();
            if cursor.as_str().is_none_or(str::is_empty) {
                break;
            }
        }
        if items.is_empty() {
            return Err(Failure::Withdrawn);
        }
        Ok(items)
    }

    pub(super) fn check_account(
        &self,
        model: &str,
        effort: Option<&str>,
        cancel: &Cancel,
    ) -> Result<()> {
        let response = self
            .server
            .call("account/read", json!({"refreshToken":false}), cancel)?;
        if response["account"]["type"] != "chatgpt" {
            return Err(Failure::Refused);
        }
        let items = self.catalog(cancel)?;
        let mut matching = items.iter().filter(|listed| listed.id == model);
        let listed = matching.next().ok_or(Failure::Withdrawn)?;
        if matching.next().is_some() {
            return Err(Failure::Withdrawn);
        }
        if effort.is_some_and(|value| !listed.caps.efforts.iter().any(|s| s == value)) {
            return Err(Failure::Other(
                "The Codex reasoning levels changed. Reconnect in Models and choose a level again."
                    .into(),
            ));
        }
        if self
            .tier
            .as_ref()
            .is_some_and(|tier| !tier.applies_to(listed))
        {
            return Err(changed());
        }
        Ok(())
    }

    pub(super) fn settings(&self, mut params: Value) -> Value {
        if let Some(tier) = &self.tier {
            params["serviceTier"] = json!(tier.id);
        }
        params
    }

    pub(super) fn check_tier(&self, started: &Value) -> Result<()> {
        if self
            .tier
            .as_ref()
            .is_some_and(|tier| started["serviceTier"] != tier.id)
        {
            return Err(changed());
        }
        Ok(())
    }
}

fn changed() -> Failure {
    Failure::Other("The Codex speed or usage terms changed. Choose a speed again in Ask.".into())
}
