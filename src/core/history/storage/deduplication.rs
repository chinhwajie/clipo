use anyhow::Result;
use rusqlite::{Connection, params};

use crate::core::history::{EntryId, EntryKind, Payload};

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

pub(super) fn duplicate_ids(
    conn: &Connection,
    kind: &str,
    bytes: usize,
    body: &str,
    fingerprint: i64,
) -> Result<Vec<EntryId>> {
    // Only older entries can lack an index key. Match those by kind and size
    // on demand without loading or rewriting them at startup.
    let mut stmt = conn.prepare_cached(
        "SELECT h.id FROM content_key k INDEXED BY content_key_fingerprint
         CROSS JOIN history h ON h.id=k.id CROSS JOIN payload p ON p.id=k.id
         WHERE k.fingerprint=?4 AND h.kind=?1 AND h.bytes=?2 AND p.body=?3
         UNION ALL
         SELECT h.id FROM history h JOIN payload p USING(id)
         WHERE h.kind=?1 AND h.bytes=?2 AND p.body=?3
           AND h.id <= (SELECT legacy_content_ceiling FROM history_meta WHERE id=1)
           AND NOT EXISTS(SELECT 1 FROM content_key k WHERE k.id=h.id)",
    )?;
    let ids = stmt
        .query_map(params![kind, bytes, body, fingerprint], |row| {
            Ok(EntryId(row.get(0)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}
