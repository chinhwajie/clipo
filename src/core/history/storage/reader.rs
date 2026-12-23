use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Result, ensure};
use futures_lite::{StreamExt, future::block_on};
use sqlx::{ConnectOptions, SqliteConnection};

use crate::core::{
    history::{
        Capture, EntryId, EntrySummary, ImageSource, PAGE, Page, Payload, display_files,
        pending_overlay,
    },
    settings::SearchMode,
};

use super::deduplication::{content_fingerprint, payload_fields};
use super::{connection_options, object_path, queries};

pub(in crate::core) struct HistoryReader {
    conn: SqliteConnection,
    objects: PathBuf,
}

impl HistoryReader {
    pub fn open(root: &Path) -> Result<Self> {
        let conn = block_on(connection_options(root).read_only(true).connect())?;
        Ok(Self {
            conn,
            objects: root.join("objects"),
        })
    }

    pub fn payload(&mut self, id: EntryId) -> Result<Payload> {
        let row = block_on(queries::payload(&mut self.conn, id))?;
        Ok(match row.kind.as_str() {
            "text" | "link" => Payload::Text(row.body),
            "files" => Payload::Files(serde_json::from_str(&row.body)?),
            _ => Payload::Image {
                format: row.kind,
                source: ImageSource::Saved(object_path(&self.objects, id.0)),
                bytes: row.bytes.try_into()?,
            },
        })
    }

    pub fn first_copied_ms(&mut self, id: EntryId) -> Result<Option<u64>> {
        block_on(queries::first_copied_ms(&mut self.conn, id))
    }

    pub fn duplicate_matches(&mut self, capture: &Capture) -> Result<Vec<queries::CopyMatch>> {
        let (kind, body) = payload_fields(&capture.payload, capture.summary.kind)?;
        if body.is_empty() {
            return Ok(Vec::new());
        }
        block_on(queries::duplicate_matches(
            &mut self.conn,
            kind,
            capture.summary.byte_count,
            &body,
            content_fingerprint(&body),
        ))
    }

    pub fn page(
        &mut self,
        before: u64,
        query: &str,
        mode: SearchMode,
        pending: &[Arc<Capture>],
        canceled: impl Fn() -> bool,
    ) -> Result<Page> {
        block_on(self.read_page(before, query, mode, pending, canceled))
    }

    async fn read_page(
        &mut self,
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
        let mut cursor = i64::try_from(before)?;
        let (visible, covered) = pending_overlay(pending.iter());
        for entry in visible {
            if entry.summary.copy_order < before
                && (query.text.is_empty() || query.matches_pending(&entry.payload, &entry.summary))
            {
                page.rows.push(entry.summary.clone());
            }
        }
        // Release the read transaction between pages even for a search without hits.
        let mut stored = 0;
        while stored <= PAGE {
            let mut rows = queries::page(&mut self.conn, cursor, !query.text.is_empty());
            let mut scanned = 0;
            while let Some(row) = rows.try_next().await? {
                ensure!(!canceled(), "Canceled");
                scanned += 1;
                cursor = row.copy_order;
                if covered.contains(&EntryId(row.id.try_into()?)) {
                    continue;
                }
                if let Some(body) = row.body.as_deref() {
                    let matches = match row.kind.as_str() {
                        "text" | "link" => query.matches_text(body),
                        "files" => query.matches_files(&serde_json::from_str::<Vec<String>>(body)?),
                        _ => query.matches_text(&row.label),
                    };
                    if !matches {
                        continue;
                    }
                }
                page.rows.push(row.into_summary()?);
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
