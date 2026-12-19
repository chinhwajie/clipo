mod deduplication;
mod reader;
mod writer;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use rusqlite::Row;

use super::{EntryId, EntryKind, EntrySummary};

pub(super) use reader::HistoryReader;
pub(super) use writer::HistoryWriter;

const COPY_ORDER: &str = "COALESCE(copy_order, id)";
const COLUMNS: &str = "id, kind, label, preview, shortened, bytes, COALESCE(copy_order, id)";

#[derive(Clone, Copy, Default)]
pub(crate) struct StorageStats {
    pub count: usize,
    pub bytes: usize,
}

fn object_path(objects: &Path, id: u64) -> PathBuf {
    objects.join(format!("{id}.image"))
}

fn summary(row: &Row<'_>) -> rusqlite::Result<EntrySummary> {
    let kind = match row.get::<_, String>(1)?.as_str() {
        "text" => EntryKind::Text,
        "link" => EntryKind::Link,
        "files" => EntryKind::Files,
        _ => EntryKind::Image,
    };
    Ok(EntrySummary {
        id: EntryId(row.get(0)?),
        kind,
        row_preview: row.get::<_, String>(2)?.into(),
        preview: row.get::<_, String>(3)?.into(),
        preview_truncated: row.get(4)?,
        byte_count: row.get(5)?,
        copy_order: row.get(6)?,
    })
}
