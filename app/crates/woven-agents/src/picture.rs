use std::sync::Arc;

use base64::Engine;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Kind {
    pub fn mime(self) -> &'static str {
        match self {
            Kind::Png => "image/png",
            Kind::Jpeg => "image/jpeg",
            Kind::Gif => "image/gif",
            Kind::Webp => "image/webp",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub kind: Kind,
    pub bytes: Arc<[u8]>,
    pub name: Option<String>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} of {} bytes", self.kind, self.bytes.len())
    }
}

impl Picture {
    pub(crate) fn data(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }

    pub fn claude_block(&self) -> Value {
        json!({
            "type": "image",
            "source": { "type": "base64", "media_type": self.kind.mime(), "data": self.data() },
        })
    }
}

pub fn claude_content(text: &str, pictures: &[Picture]) -> Value {
    if pictures.is_empty() {
        return json!(text);
    }
    let mut blocks: Vec<Value> = (!text.is_empty())
        .then(|| json!({ "type": "text", "text": text }))
        .into_iter()
        .collect();
    blocks.extend(pictures.iter().map(Picture::claude_block));
    Value::Array(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_message_carries_its_images_as_blocks() {
        let png = Picture {
            kind: Kind::Png,
            bytes: Arc::from(&b"png"[..]),
            name: None,
        };
        assert_eq!(claude_content("Hi", &[]), json!("Hi"));
        let image = json!({
            "type": "image",
            "source": { "type": "base64", "media_type": "image/png", "data": "cG5n" },
        });
        assert_eq!(
            claude_content("What is this", std::slice::from_ref(&png)),
            json!([{ "type": "text", "text": "What is this" }, image])
        );
        assert_eq!(claude_content("", &[png.clone()]), json!([image]));
        assert_eq!(format!("{png:?}"), "Png of 3 bytes", "never its bytes");
    }
}
