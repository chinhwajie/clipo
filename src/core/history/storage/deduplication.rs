use anyhow::Result;

use crate::core::history::{EntryKind, Payload};

pub(super) fn payload_fields(
    payload: &Payload,
    kind: EntryKind,
) -> Result<(&str, std::borrow::Cow<'_, str>)> {
    use std::borrow::Cow;
    Ok(match payload {
        Payload::Text(text) => (
            if kind == EntryKind::Link {
                "link"
            } else {
                "text"
            },
            Cow::Borrowed(text),
        ),
        Payload::Files(urls) => ("files", Cow::Owned(serde_json::to_string(urls)?)),
        Payload::Image { format, .. } => (format, Cow::Borrowed("")),
    })
}

pub(super) fn content_fingerprint(body: &str) -> i64 {
    xxhash_rust::xxh3::xxh3_64(body.as_bytes()) as i64
}
