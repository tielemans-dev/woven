use std::collections::BTreeMap;

use super::{HOVER_KINDS_ALL, Settings, languages};

const LITTLE_ARCHIVE_AFTER: &str = "little_archive_after";
const HOVER_KINDS: &str = "hover_kinds";
const APPEARANCE: &str = "appearance";
const LANGUAGES: &str = "languages";

const NAME_FIELD: u64 = 1;
const ON_FIELD: u64 = 2;
const NUMBER_FIELD: u64 = 3;
const TEXT_FIELD: u64 = 4;

const VARINT: u64 = 0;
const FIXED64: u64 = 1;
const LENGTH_DELIMITED: u64 = 2;
const FIXED32: u64 = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entity {
    pub name: String,
    pub on: Option<bool>,
    pub number: Option<f64>,
    pub text: Option<String>,
}

fn switches(settings: &mut Settings) -> [(&'static str, &mut bool); 13] {
    [
        ("little_windows", &mut settings.little_windows),
        ("warn_before_quitting", &mut settings.warn_before_quitting),
        ("restore_windows", &mut settings.restore_windows),
        ("warn_moving_profiles", &mut settings.warn_moving_profiles),
        ("ad_blocking", &mut settings.ad_blocking),
        ("relay_calls", &mut settings.relay_calls),
        ("link_previews", &mut settings.link_previews),
        (
            "auto_picture_in_picture",
            &mut settings.auto_picture_in_picture,
        ),
        ("ask_where_to_save", &mut settings.ask_where_to_save),
        ("notification_prompts", &mut settings.notification_prompts),
        ("space_header", &mut settings.space_header),
        (
            "block_third_party_cookies",
            &mut settings.block_third_party_cookies,
        ),
        ("spell_check", &mut settings.spell_check),
    ]
}

pub fn entities(settings: &Settings) -> BTreeMap<String, Entity> {
    let mut all = BTreeMap::new();
    let mut add = |name: &str, entity: Entity| {
        all.insert(
            name.to_owned(),
            Entity {
                name: name.to_owned(),
                ..entity
            },
        );
    };
    for (name, on) in switches(&mut settings.clone()) {
        add(
            name,
            Entity {
                on: Some(*on),
                ..Entity::default()
            },
        );
    }
    let number = |number: f64| Entity {
        number: Some(number),
        ..Entity::default()
    };
    add(LITTLE_ARCHIVE_AFTER, number(settings.little_archive_after));
    add(HOVER_KINDS, number(settings.hover_kinds.into()));
    add(APPEARANCE, number(settings.appearance.into()));
    if let Some(text) = &settings.languages {
        add(
            LANGUAGES,
            Entity {
                text: Some(text.clone()),
                ..Entity::default()
            },
        );
    }
    all
}

pub fn records(settings: &Settings) -> BTreeMap<String, Vec<u8>> {
    (entities(settings).into_iter())
        .map(|(name, entity)| (name, entity.encode()))
        .collect()
}

pub fn set(entity: &Entity, settings: &mut Settings) {
    for (name, field) in switches(settings) {
        if entity.name == name
            && let Some(on) = entity.on
        {
            *field = on;
        }
    }
    let number = entity.number;
    match (entity.name.as_str(), number) {
        (LITTLE_ARCHIVE_AFTER, Some(seconds)) if seconds > 0. && seconds.is_finite() => {
            settings.little_archive_after = seconds;
        }
        (HOVER_KINDS, Some(kinds))
            if (0. ..=f64::from(HOVER_KINDS_ALL)).contains(&kinds) && kinds.fract() == 0. =>
        {
            settings.hover_kinds = kinds as i32;
        }
        (APPEARANCE, Some(appearance)) if [0., 1., 2.].contains(&appearance) => {
            settings.appearance = appearance as i32;
        }
        _ => {}
    }
    if entity.name == LANGUAGES
        && let Some(taken) = entity.text.as_deref().and_then(languages)
    {
        settings.languages = Some(taken);
    }
}

pub fn take(came: &[Entity], settings: &mut Settings) -> Vec<String> {
    let before = entities(settings);
    for entity in came {
        set(entity, settings);
    }
    (entities(settings).into_iter())
        .filter(|(name, entity)| before.get(name) != Some(entity))
        .map(|(name, entity)| match entity {
            Entity { on: Some(on), .. } => format!("{name} {}", if on { "on" } else { "off" }),
            Entity {
                text: Some(text), ..
            } => format!("{name} {text}"),
            Entity { number, .. } => format!("{name} {}", number.unwrap_or_default()),
        })
        .collect()
}

impl Entity {
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        let text = |field: u64, text: &str, bytes: &mut Vec<u8>| {
            varint(field << 3 | LENGTH_DELIMITED, bytes);
            varint(text.len() as u64, bytes);
            bytes.extend_from_slice(text.as_bytes());
        };
        text(NAME_FIELD, &self.name, &mut bytes);
        if let Some(on) = self.on {
            varint(ON_FIELD << 3 | VARINT, &mut bytes);
            varint(on.into(), &mut bytes);
        }
        if let Some(number) = self.number {
            varint(NUMBER_FIELD << 3 | FIXED64, &mut bytes);
            bytes.extend_from_slice(&number.to_le_bytes());
        }
        if let Some(it) = &self.text {
            text(TEXT_FIELD, it, &mut bytes);
        }
        bytes
    }

    pub fn decode(mut bytes: &[u8]) -> Option<Entity> {
        let mut entity = Entity::default();
        while !bytes.is_empty() {
            let key = read_varint(&mut bytes)?;
            let field = key >> 3;
            match key & 7 {
                VARINT => {
                    let value = read_varint(&mut bytes)?;
                    if field == ON_FIELD {
                        entity.on = Some(value != 0);
                    }
                }
                FIXED64 => {
                    let value = take_bytes(&mut bytes, 8)?;
                    if field == NUMBER_FIELD {
                        entity.number = Some(f64::from_le_bytes(value.try_into().ok()?));
                    }
                }
                LENGTH_DELIMITED => {
                    let size = usize::try_from(read_varint(&mut bytes)?).ok()?;
                    let value = take_bytes(&mut bytes, size)?;
                    let value = || String::from_utf8(value.to_vec()).ok();
                    match field {
                        NAME_FIELD => entity.name = value()?,
                        TEXT_FIELD => entity.text = Some(value()?),
                        _ => {}
                    }
                }
                FIXED32 => {
                    take_bytes(&mut bytes, 4)?;
                }
                _ => return None,
            }
            if field == 0 {
                return None;
            }
        }
        (!entity.name.is_empty()).then_some(entity)
    }
}

fn varint(mut value: u64, bytes: &mut Vec<u8>) {
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

fn read_varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

fn take_bytes<'a>(bytes: &mut &'a [u8], size: usize) -> Option<&'a [u8]> {
    if bytes.len() < size {
        return None;
    }
    let (taken, rest) = bytes.split_at(size);
    *bytes = rest;
    Some(taken)
}

#[cfg(test)]
mod tests;
