//! Live images are inline content, never file references or remote URLs.
//! The renderer re-encodes attachments and the service validates shared images.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};

const PREFIX: &str = "data:image/jpeg;base64,";
const INVALID: &str = "Attach up to four JPEG images, each at most 1600 pixels per side and 512 KiB encoded in total.";
const MAX_BYTES: usize = 512 * 1024;
pub(crate) const QUEUE_BYTES: usize = 2 * 1024 * 1024;
const ROOM_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Images(Vec<String>);

impl Images {
    pub(crate) fn parse(input: &Value) -> Result<Self> {
        let Some(images) = input.get("images") else {
            return Ok(Self::default());
        };
        let entries = images.as_array().filter(|v| v.len() <= 4).ok_or(INVALID)?;
        let mut remaining = MAX_BYTES;
        let mut urls = Vec::new();
        for entry in entries {
            let url = entry.as_str().ok_or(INVALID)?;
            remaining = remaining.checked_sub(url.len()).ok_or(INVALID)?;
            let data = url.strip_prefix(PREFIX).ok_or(INVALID)?;
            let bytes = STANDARD.decode(data).map_err(|_| INVALID)?;
            if !bounded_jpeg(&bytes) {
                return Err(INVALID.into());
            }
            urls.push(url.to_owned());
        }
        Ok(Self(urls))
    }

    pub(crate) fn check_snapshot(snapshot: &Value) -> Result<()> {
        for (key, limit) in [("commands", QUEUE_BYTES), ("messages", ROOM_BYTES)] {
            let mut remaining = limit;
            for row in snapshot[key].as_array().into_iter().flatten() {
                if row.get("images").is_some() {
                    remaining = remaining
                        .checked_sub(Self::parse(row)?.size())
                        .ok_or("The session contains too much image data.")?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn size(&self) -> usize {
        self.0.iter().map(String::len).sum()
    }

    pub(crate) fn include(&self, row: &mut Value) {
        if !self.0.is_empty() {
            row["images"] = json!(self.0);
        }
    }

    pub(super) fn content(&self, protocol: Protocol, text: &str) -> Value {
        if protocol == Protocol::Stream && self.0.is_empty() {
            return json!(text);
        }
        let mut parts = vec![json!({"type":"text","text":text})];
        parts.extend(self.0.iter().map(|url| match protocol {
            Protocol::Server => json!({"type":"image","url":url}),
            Protocol::Stream => json!({"type":"image","source":{
                "type":"base64","media_type":"image/jpeg","data":&url[PREFIX.len()..]
            }}),
        }));
        Value::Array(parts)
    }

    // A successful write or an echoed caption alone does not confirm delivery.
    pub(super) fn matches(&self, protocol: Protocol, text: &str, content: &Value) -> bool {
        if protocol == Protocol::Stream && self.0.is_empty() {
            return content == text;
        }
        let Some(parts) = content.as_array() else {
            return false;
        };
        parts.len() == self.0.len() + 1
            && parts[0]["type"] == "text"
            && parts[0]["text"] == text
            && parts.iter().skip(1).zip(&self.0).all(|(part, url)| {
                part["type"] == "image"
                    && match protocol {
                        Protocol::Server => part["url"] == *url,
                        Protocol::Stream => {
                            let source = &part["source"];
                            source["type"] == "base64"
                                && source["media_type"] == "image/jpeg"
                                && source["data"] == url[PREFIX.len()..]
                        }
                    }
            })
    }
}

// Check dimensions before forwarding any untrusted bytes to a local provider.
// Skip length-delimited segments up to the frame header, without decoding pixels.
fn bounded_jpeg(data: &[u8]) -> bool {
    let Some(mut rest) = data
        .strip_prefix(&[0xff, 0xd8])
        .and_then(|v| v.strip_suffix(&[0xff, 0xd9]))
    else {
        return false;
    };
    while let [0xff, marker, high, low, ..] = rest {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        if length < 2 || length + 2 > rest.len() {
            return false;
        }
        match marker {
            0xc0..=0xc2 => {
                let frame = &rest[4..2 + length];
                return frame.len() >= 6
                    && frame[0] == 8
                    && (1..=1600).contains(&u16::from_be_bytes([frame[1], frame[2]]))
                    && (1..=1600).contains(&u16::from_be_bytes([frame[3], frame[4]]));
            }
            0xda => return false,
            _ => rest = &rest[2 + length..],
        }
    }
    false
}

#[cfg(test)]
pub(crate) const PIXEL: &str = "data:image/jpeg;base64,/9j/2wCEAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDIBCQkJDAsMGA0NGDIhHCEyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMv/AAAsIAAEAAQEBEQD/xADSAAABBQEBAQEBAQAAAAAAAAAAAQIDBAUGBwgJCgsQAAIBAwMCBAMFBQQEAAABfQECAwAEEQUSITFBBhNRYQcicRQygZGhCCNCscEVUtHwJDNicoIJChYXGBkaJSYnKCkqNDU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6g4SFhoeIiYqSk5SVlpeYmZqio6Slpqeoqaqys7S1tre4ubrCw8TFxsfIycrS09TV1tfY2drh4uPk5ebn6Onq8fLz9PX29/j5+v/aAAgBAQAAPwD5/r//2Q==";

#[test]
fn rejects_unbounded_or_non_inline_media() {
    let mut huge = STANDARD
        .decode(PIXEL.strip_prefix(PREFIX).unwrap())
        .unwrap();
    let height = huge.windows(2).position(|v| v == [0xff, 0xc0]).unwrap() + 5;
    huge[height..height + 2].copy_from_slice(&1601_u16.to_be_bytes());
    for entries in [
        json!(null),
        json!([PIXEL, PIXEL, PIXEL, PIXEL, PIXEL]),
        json!(["https://example.com/image.jpeg"]),
        json!(["file:///private/photo.jpg"]),
        json!(["data:image/svg+xml;base64,AA=="]),
        json!([format!("{PREFIX}{}", "a".repeat(MAX_BYTES))]),
        json!([format!("{PREFIX}{}", STANDARD.encode(huge))]),
        json!([format!("{PREFIX}AA==")]),
        json!([format!("{PREFIX}***")]),
    ] {
        assert!(Images::parse(&json!({"images":entries})).is_err());
    }
}

#[test]
fn native_receipts_require_all_images_and_matching_caption() {
    let images = Images::parse(&json!({"images":[PIXEL,PIXEL]})).unwrap();
    for protocol in [Protocol::Stream, Protocol::Server] {
        let mut content = images.content(protocol, "review");
        assert!(images.matches(protocol, "review", &content));
        assert!(!images.matches(protocol, "altered", &content));
        content.as_array_mut().unwrap().pop();
        assert!(!images.matches(protocol, "review", &content));
        assert!(!images.matches(protocol, "review", &json!("review")));
    }
}

#[test]
fn reject_untrusted_image_urls_before_displaying_the_room() {
    Images::check_snapshot(&json!({"commands":[{"images":[PIXEL]}],"messages":[{"text":"plain"}]}))
        .unwrap();
    for key in ["commands", "messages"] {
        let mut snapshot = json!({});
        snapshot[key] = json!([{"images":["https://example.com/image.jpeg"]}]);
        assert!(Images::check_snapshot(&snapshot).is_err());
    }
}
