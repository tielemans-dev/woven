use serde_json::{Value, json};

pub const MOST_RECENT: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub rail: Option<bool>,
    pub on_top: bool,
    pub recent: Vec<String>,
}

impl Kept {
    pub fn read(text: &str) -> Self {
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        Self {
            rail: map.get("rail").and_then(Value::as_bool),
            on_top: map.get("on_top").and_then(Value::as_bool).unwrap_or(false),
            recent: map
                .get("recent")
                .and_then(Value::as_array)
                .map(|keys| {
                    let keys = keys.iter().filter_map(Value::as_str);
                    keys.take(MOST_RECENT).map(str::to_owned).collect()
                })
                .unwrap_or_default(),
        }
    }

    pub fn write(&self) -> String {
        let mut map = serde_json::Map::new();
        if let Some(rail) = self.rail {
            map.insert("rail".into(), json!(rail));
        }
        if self.on_top {
            map.insert("on_top".into(), json!(true));
        }
        if !self.recent.is_empty() {
            let keys = &self.recent[..self.recent.len().min(MOST_RECENT)];
            map.insert("recent".into(), json!(keys));
        }
        match map.is_empty() {
            true => String::new(),
            false => Value::Object(map).to_string(),
        }
    }
}

pub fn read_room(text: &str) -> Option<String> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else {
        return None;
    };
    map.get("room")?.as_str().map(str::to_owned)
}

pub fn write_room(room: &str) -> String {
    json!({ "room": room }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_set_by_hand_survives_a_write_and_a_read() {
        let kept = Kept {
            rail: Some(false),
            on_top: true,
            recent: vec!["b".into(), "a".into()],
        };
        assert_eq!(Kept::read(&kept.write()), kept);
    }

    #[test]
    fn a_window_that_set_nothing_keeps_no_text() {
        assert_eq!(Kept::default().write(), "");
        assert_eq!(Kept::read(""), Kept::default());
    }

    #[test]
    fn a_rail_the_user_never_moved_stays_unknown_apart_from_one_they_opened() {
        assert_eq!(Kept::read("{\"on_top\":true}").rail, None);
        assert_eq!(Kept::read("{\"rail\":true}").rail, Some(true));
        assert_eq!(Kept::read("{\"rail\":false}").rail, Some(false));
    }

    #[test]
    fn text_that_is_not_ours_reads_as_nothing_kept() {
        for text in ["nope", "[]", "{\"rail\":\"yes\",\"recent\":3}", "null"] {
            assert_eq!(Kept::read(text), Kept::default(), "{text}");
        }
    }

    #[test]
    fn the_recent_list_is_cut_at_the_most_and_skips_what_is_no_key() {
        let keys: Vec<String> = (0..40).map(|each| each.to_string()).collect();
        let kept = Kept {
            recent: keys.clone(),
            ..Kept::default()
        };
        assert_eq!(Kept::read(&kept.write()).recent, keys[..MOST_RECENT]);
        let mixed = Kept::read("{\"recent\":[\"a\",1,null,\"b\"]}");
        assert_eq!(mixed.recent, ["a", "b"]);
    }

    #[test]
    fn the_settings_room_survives_and_nothing_reads_as_none() {
        assert_eq!(
            read_room(&write_room("threads")).as_deref(),
            Some("threads")
        );
        assert_eq!(read_room(""), None);
        assert_eq!(read_room("{\"room\":3}"), None);
    }
}
