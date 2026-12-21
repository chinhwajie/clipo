use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags, params};

use crate::core::{
    history::{
        Capture, EntryId, EntrySummary, ImageSource, PAGE, Page, Payload, display_files,
        pending_overlay,
    },
    settings::SearchMode,
};

use super::deduplication::{content_fingerprint, duplicate_ids, payload_fields};
use super::{COLUMNS, COPY_ORDER, object_path, summary};

pub(in crate::core) struct HistoryReader {
    conn: Connection,
    objects: PathBuf,
}

impl HistoryReader {
    pub fn open(root: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(
            root.join("history.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        conn.execute_batch("PRAGMA cache_size=-2048;")?;
        Ok(Self {
            conn,
            objects: root.join("objects"),
        })
    }

    pub fn payload(&self, id: EntryId) -> Result<Payload> {
        let (kind, body, bytes): (String, String, usize) = self.conn.query_row(
            "SELECT kind,body,bytes FROM history JOIN payload USING(id) WHERE id=?",
            [id.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(match kind.as_str() {
            "text" | "link" => Payload::Text(body),
            "files" => Payload::Files(serde_json::from_str(&body)?),
            _ => Payload::Image {
                format: kind,
                source: ImageSource::Saved(object_path(&self.objects, id.0)),
                bytes,
            },
        })
    }

    pub fn duplicate_ids(&self, capture: &Capture) -> Result<Vec<EntryId>> {
        let (kind, body) = payload_fields(&capture.payload, capture.summary.kind)?;
        if body.is_empty() {
            return Ok(Vec::new());
        }
        duplicate_ids(
            &self.conn,
            kind,
            capture.summary.byte_count,
            &body,
            content_fingerprint(&body),
        )
    }

    pub fn page(
        &self,
        before: u64,
        query: &str,
        mode: SearchMode,
        pending: &[Arc<Capture>],
        canceled: impl Fn() -> bool,
    ) -> Result<Page> {
        let query = Query {
            text: query.trim().to_lowercase(),
            mode,
        };
        let mut page = Page::default();
        let mut cursor = before;
        let (visible, covered) = pending_overlay(pending.iter());
        for entry in visible {
            if entry.summary.copy_order < before
                && (query.text.is_empty() || query.matches_pending(&entry.payload, &entry.summary))
            {
                page.rows.push(entry.summary.clone());
            }
        }
        let sql = if query.text.is_empty() {
            format!(
                "SELECT {COLUMNS} FROM history WHERE {COPY_ORDER} < ? ORDER BY {COPY_ORDER} DESC LIMIT ?"
            )
        } else {
            format!(
                "SELECT {COLUMNS},body FROM history JOIN payload USING(id) WHERE {COPY_ORDER} < ? ORDER BY {COPY_ORDER} DESC LIMIT ?"
            )
        };
        let mut stmt = self.conn.prepare_cached(&sql)?;
        // Release the read transaction between pages even for a search without hits.
        let mut stored = 0;
        while stored <= PAGE {
            let mut rows = stmt.query(params![cursor, PAGE])?;
            let mut scanned = 0;
            while let Some(row) = rows.next()? {
                ensure!(!canceled(), "Canceled");
                scanned += 1;
                cursor = row.get(6)?;
                if covered.contains(&EntryId(row.get(0)?)) {
                    continue;
                }
                if !query.text.is_empty() {
                    let body = row.get_ref(7)?.as_str()?;
                    let matches = match row.get_ref(1)?.as_str()? {
                        "text" | "link" => query.matches_text(body),
                        "files" => query.matches_files(&serde_json::from_str::<Vec<String>>(body)?),
                        _ => query.matches_text(row.get_ref(2)?.as_str()?),
                    };
                    if !matches {
                        continue;
                    }
                }
                page.rows.push(summary(row)?);
                stored += 1;
                if stored > PAGE {
                    break;
                }
            }
            if scanned < PAGE {
                break;
            }
        }
        page.rows
            .sort_unstable_by_key(|row| std::cmp::Reverse(row.copy_order));
        page.more = page.rows.len() > PAGE;
        page.rows.truncate(PAGE);
        Ok(page)
    }
}

struct Query {
    text: String,
    mode: SearchMode,
}

impl Query {
    fn matches_pending(&self, payload: &Payload, row: &EntrySummary) -> bool {
        match payload {
            Payload::Text(text) => self.matches_text(text),
            Payload::Files(urls) => self.matches_files(urls),
            Payload::Image { .. } => self.matches_text(&row.row_preview),
        }
    }

    fn matches_text(&self, text: &str) -> bool {
        self.mode.matches(&text.to_lowercase(), &self.text)
    }

    fn matches_files(&self, urls: &[String]) -> bool {
        display_files(urls).lines().any(|path| {
            self.matches_text(path)
                || Path::new(path)
                    .file_name()
                    .is_some_and(|name| self.matches_text(&name.to_string_lossy()))
        })
    }
}
