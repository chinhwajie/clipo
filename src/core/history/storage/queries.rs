use anyhow::Result;
use futures_lite::Stream;
use sqlx::SqliteConnection;

use crate::core::history::{Capture, EntryId, EntryKind, EntrySummary, PAGE};

use super::StorageStats;

pub(super) struct StoredEntry {
    pub id: i64,
    pub kind: String,
    pub label: String,
    preview: String,
    shortened: bool,
    bytes: i64,
    pub copy_order: i64,
    first_copied_ms: Option<i64>,
    copied_ms: i64,
    pub body: Option<String>,
}

impl StoredEntry {
    pub(super) fn into_summary(self) -> Result<EntrySummary> {
        let kind = match self.kind.as_str() {
            "text" => EntryKind::Text,
            "link" => EntryKind::Link,
            "files" => EntryKind::Files,
            _ => EntryKind::Image,
        };
        Ok(EntrySummary {
            id: EntryId(self.id.try_into()?),
            kind,
            row_preview: self.label.into(),
            preview: self.preview.into(),
            preview_truncated: self.shortened,
            byte_count: self.bytes.try_into()?,
            copy_order: self.copy_order.try_into()?,
            first_copied_ms: self.first_copied_ms.map(u64::try_from).transpose()?,
            copied_ms: self.copied_ms.try_into()?,
        })
    }
}

pub(super) struct StoredPayload {
    pub kind: String,
    pub body: String,
    pub bytes: i64,
}

pub(super) struct OldestEntry {
    pub id: i64,
    pub kind: String,
    pub bytes: i64,
    pub copy_order: i64,
}

pub(super) async fn stats(conn: &mut SqliteConnection) -> Result<StorageStats> {
    let row = sqlx::query!("SELECT entries, bytes FROM usage WHERE id=1")
        .fetch_one(conn)
        .await?;
    Ok(StorageStats {
        count: row.entries.try_into()?,
        bytes: row.bytes.try_into()?,
    })
}

pub(super) async fn last_copy_order(conn: &mut SqliteConnection) -> Result<u64> {
    let order = sqlx::query_scalar!(
        r#"SELECT MAX(
               COALESCE((SELECT seq FROM sqlite_sequence WHERE name='history'), 0),
               COALESCE((SELECT MAX(COALESCE(copy_order, id)) FROM history), 0)
           ) AS "copy_order!: i64""#
    )
    .fetch_one(conn)
    .await?;
    Ok(order.try_into()?)
}

pub(super) async fn payload(conn: &mut SqliteConnection, id: EntryId) -> Result<StoredPayload> {
    let id = i64::try_from(id.0)?;
    Ok(sqlx::query_as!(
        StoredPayload,
        "SELECT kind, body, bytes FROM history JOIN payload USING(id) WHERE id=?",
        id
    )
    .fetch_one(conn)
    .await?)
}

pub(in crate::core::history) struct CopyMatch {
    pub id: EntryId,
    pub first_copied_ms: Option<u64>,
}

pub(super) async fn first_copied_ms(
    conn: &mut SqliteConnection,
    id: EntryId,
) -> Result<Option<u64>> {
    let id = i64::try_from(id.0)?;
    Ok(
        sqlx::query_scalar!("SELECT first_copied_ms FROM history WHERE id=?", id)
            .fetch_optional(conn)
            .await?
            .flatten()
            .map(u64::try_from)
            .transpose()?,
    )
}

pub(super) async fn duplicate_matches(
    conn: &mut SqliteConnection,
    kind: &str,
    bytes: usize,
    body: &str,
    fingerprint: i64,
) -> Result<Vec<CopyMatch>> {
    let bytes = i64::try_from(bytes)?;
    sqlx::query!(
        "SELECT h.id, h.first_copied_ms FROM content_key k INDEXED BY content_key_fingerprint
         CROSS JOIN history h ON h.id=k.id CROSS JOIN payload p ON p.id=k.id
         WHERE k.fingerprint=? AND h.kind=? AND h.bytes=? AND p.body=?",
        fingerprint,
        kind,
        bytes,
        body
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|row| {
        Ok(CopyMatch {
            id: EntryId(row.id.try_into()?),
            first_copied_ms: row.first_copied_ms.map(u64::try_from).transpose()?,
        })
    })
    .collect()
}

pub(super) async fn recent(conn: &mut SqliteConnection) -> Result<Vec<EntrySummary>> {
    let limit = PAGE as i64;
    sqlx::query_as!(
        StoredEntry,
        r#"SELECT id, kind, label, preview, shortened AS "shortened!: bool", bytes,
                  first_copied_ms, copied_ms,
                  COALESCE(copy_order, id) AS "copy_order!: i64", NULL AS "body?: String"
           FROM history ORDER BY COALESCE(copy_order, id) DESC LIMIT ?"#,
        limit
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(StoredEntry::into_summary)
    .collect()
}

pub(super) fn page(
    conn: &mut SqliteConnection,
    before: i64,
    search: bool,
) -> impl Stream<Item = sqlx::Result<StoredEntry>> + '_ {
    let limit = PAGE as i64;
    if search {
        sqlx::query_as!(
            StoredEntry,
            r#"SELECT id, kind, label, preview, shortened AS "shortened!: bool", bytes,
                  first_copied_ms, copied_ms,
                      COALESCE(copy_order, id) AS "copy_order!: i64", body AS "body?"
               FROM history JOIN payload USING(id)
               WHERE COALESCE(copy_order, id) < ?
               ORDER BY COALESCE(copy_order, id) DESC LIMIT ?"#,
            before,
            limit
        )
        .fetch(conn)
    } else {
        sqlx::query_as!(
            StoredEntry,
            r#"SELECT id, kind, label, preview, shortened AS "shortened!: bool", bytes,
                  first_copied_ms, copied_ms,
                      COALESCE(copy_order, id) AS "copy_order!: i64", NULL AS "body?: String"
               FROM history WHERE COALESCE(copy_order, id) < ?
               ORDER BY COALESCE(copy_order, id) DESC LIMIT ?"#,
            before,
            limit
        )
        .fetch(conn)
    }
}

pub(super) async fn history_contains(conn: &mut SqliteConnection, id: EntryId) -> Result<bool> {
    let id = i64::try_from(id.0)?;
    Ok(sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM history WHERE id=?) AS "found!: bool""#,
        id
    )
    .fetch_one(conn)
    .await?)
}

pub(super) async fn update_recency(
    conn: &mut SqliteConnection,
    id: EntryId,
    entry: &Capture,
) -> Result<bool> {
    let id = i64::try_from(id.0)?;
    let order = i64::try_from(entry.summary.copy_order)?;
    let copied_ms = i64::try_from(entry.summary.copied_ms)?;
    Ok(sqlx::query!(
        "UPDATE history SET copied_ms=?, copy_order=? WHERE id=? AND COALESCE(copy_order,id) < ?",
        copied_ms,
        order,
        id,
        order
    )
    .execute(conn)
    .await?
    .rows_affected()
        > 0)
}

pub(super) async fn merge_duplicate(
    conn: &mut SqliteConnection,
    target: EntryId,
    duplicate: EntryId,
) -> Result<()> {
    let target = i64::try_from(target.0)?;
    let duplicate = i64::try_from(duplicate.0)?;
    sqlx::query!(
        "UPDATE history SET first_copied_ms = MIN(first_copied_ms,
             (SELECT first_copied_ms FROM history WHERE id=?))
         WHERE id=? AND EXISTS(SELECT 1 FROM history WHERE id=?)",
        duplicate,
        target,
        duplicate
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!("DELETE FROM history WHERE id=?", duplicate)
        .execute(conn)
        .await?;
    Ok(())
}

pub(super) async fn insert_entry(
    conn: &mut SqliteConnection,
    entry: &Capture,
    kind: &str,
    body: &str,
    fingerprint: Option<i64>,
) -> Result<()> {
    let row = &entry.summary;
    let id = i64::try_from(row.id.0)?;
    let copied_ms = i64::try_from(row.copied_ms)?;
    let first_copied_ms = row.first_copied_ms.map(i64::try_from).transpose()?;
    let label = row.row_preview.as_ref();
    let preview = row.preview.as_ref();
    let shortened = row.preview_truncated;
    let bytes = i64::try_from(row.byte_count)?;
    let copy_order = i64::try_from(row.copy_order)?;
    sqlx::query!(
        "INSERT INTO history (id,copied_ms,first_copied_ms,kind,label,preview,shortened,bytes,copy_order)
         VALUES (?,?,?,?,?,?,?,?,?)",
        id, copied_ms, first_copied_ms, kind, label, preview, shortened, bytes, copy_order
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!("INSERT INTO payload (id, body) VALUES (?,?)", id, body)
        .execute(&mut *conn)
        .await?;
    if let Some(fingerprint) = fingerprint {
        insert_content_key(conn, id, fingerprint).await?;
    }
    Ok(())
}

pub(super) async fn insert_content_key(
    conn: &mut SqliteConnection,
    id: i64,
    fingerprint: i64,
) -> sqlx::Result<()> {
    sqlx::query!(
        "INSERT INTO content_key (id, fingerprint) VALUES (?,?)",
        id,
        fingerprint
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) fn oldest(
    conn: &mut SqliteConnection,
) -> impl Stream<Item = sqlx::Result<OldestEntry>> + '_ {
    sqlx::query_as!(
        OldestEntry,
        r#"SELECT id, bytes, kind, COALESCE(copy_order, id) AS "copy_order!: i64"
           FROM history ORDER BY COALESCE(copy_order, id)"#
    )
    .fetch(conn)
}

pub(super) async fn delete_through(conn: &mut SqliteConnection, order: i64) -> sqlx::Result<()> {
    sqlx::query!(
        "DELETE FROM history WHERE COALESCE(copy_order,id)<=?",
        order
    )
    .execute(conn)
    .await?;
    Ok(())
}
