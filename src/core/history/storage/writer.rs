use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};

use crate::core::{
    history::{Capture, EntryId, EntrySummary, ImageSource, PAGE, Payload},
    settings::{MIB, Settings},
};

use super::deduplication::{content_fingerprint, duplicate_ids, payload_fields};
use super::{COLUMNS, COPY_ORDER, StorageStats, object_path, summary};

pub(in crate::core) struct HistoryWriter {
    pub(super) conn: Connection,
    pub(super) objects: PathBuf,
    // Only one process may recover orphaned objects or allocate capture IDs.
    _lock: File,
}

fn stats(conn: &Connection) -> Result<StorageStats> {
    Ok(
        conn.query_row("SELECT entries,bytes FROM usage WHERE id=1", [], |r| {
            Ok(StorageStats {
                count: r.get(0)?,
                bytes: r.get(1)?,
            })
        })?,
    )
}

impl HistoryWriter {
    pub fn open(root: &Path) -> Result<Self> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("writer.lock"))?;
        lock.try_lock()
            .context("Clipo is already using this history")?;
        let objects = root.join("objects");
        fs::create_dir_all(&objects)?;
        let conn = Connection::open(root.join("history.sqlite3"))?;
        conn.busy_timeout(Duration::from_millis(180))?;
        conn.execute_batch(
            "
            PRAGMA auto_vacuum=INCREMENTAL;
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=FULL;
            PRAGMA foreign_keys=ON;
            PRAGMA cache_size=-2048;
            CREATE TABLE IF NOT EXISTS history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                copied_ms INTEGER NOT NULL,
                kind TEXT NOT NULL,
                label TEXT NOT NULL,
                preview TEXT NOT NULL,
                shortened INTEGER NOT NULL,
                bytes INTEGER NOT NULL,
                copy_order INTEGER
            );
            CREATE INDEX IF NOT EXISTS history_kind_bytes ON history(kind, bytes);
            CREATE TABLE IF NOT EXISTS usage (
                id INTEGER PRIMARY KEY CHECK(id=1), entries INTEGER NOT NULL, bytes INTEGER NOT NULL
            );
            INSERT INTO usage SELECT 1,(SELECT count(*) FROM history),
                (SELECT coalesce(sum(bytes),0) FROM history) WHERE NOT EXISTS(SELECT 1 FROM usage);
            CREATE TRIGGER IF NOT EXISTS count_added AFTER INSERT ON history BEGIN
                UPDATE usage SET entries=entries+1, bytes=bytes+new.bytes WHERE id=1;
            END;
            CREATE TRIGGER IF NOT EXISTS count_removed AFTER DELETE ON history BEGIN
                UPDATE usage SET entries=entries-1, bytes=bytes-old.bytes WHERE id=1;
            END;
            CREATE TABLE IF NOT EXISTS payload (
                id INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
                body TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS content_key (
                id INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
                fingerprint INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS content_key_fingerprint ON content_key(fingerprint);
            CREATE TABLE IF NOT EXISTS history_meta (
                id INTEGER PRIMARY KEY CHECK(id=1), legacy_content_ceiling INTEGER NOT NULL
            );
            INSERT INTO history_meta
            SELECT 1, COALESCE((
                SELECT max(h.id) FROM history h
                WHERE h.kind IN ('text', 'files', 'link')
                  AND NOT EXISTS(SELECT 1 FROM content_key k WHERE k.id=h.id)
            ), 0)
            WHERE NOT EXISTS(SELECT 1 FROM history_meta);",
        )?;
        // Legacy rows keep their original order through the ID fallback.
        // Adding a nullable column leaves their payloads and timestamps untouched.
        let has_copy_order: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('history') WHERE name='copy_order')",
            [],
            |row| row.get(0),
        )?;
        if !has_copy_order {
            conn.execute("ALTER TABLE history ADD COLUMN copy_order INTEGER", [])?;
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS history_copy_order ON history(COALESCE(copy_order, id))",
            [],
        )?;
        let db = Self {
            conn,
            objects,
            _lock: lock,
        };
        db.recover()?;
        Ok(db)
    }

    fn recover(&self) -> Result<()> {
        let mut referenced = self.conn.prepare("SELECT 1 FROM history WHERE id=?")?;
        for entry in fs::read_dir(&self.objects)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let orphan = if let Some(id) = name
                .strip_suffix(".image")
                .and_then(|s| s.parse::<u64>().ok())
            {
                !referenced.exists([id])?
            } else {
                name.starts_with(".stage-")
            };
            if orphan {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub fn last_copy_order(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row(
                "SELECT MAX(
                    COALESCE((SELECT seq FROM sqlite_sequence WHERE name='history'), 0),
                    COALESCE((SELECT MAX(COALESCE(copy_order, id)) FROM history), 0)
                )",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    pub fn recent(&self) -> Result<(StorageStats, Vec<EntrySummary>)> {
        let sql = format!("SELECT {COLUMNS} FROM history ORDER BY {COPY_ORDER} DESC LIMIT ?");
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt
            .query_map([PAGE], summary)?
            .collect::<rusqlite::Result<_>>()?;
        Ok((stats(&self.conn)?, rows))
    }

    pub fn commit(&mut self, entries: &[Arc<Capture>], settings: &Settings) -> Result<()> {
        let mut published = Vec::new();
        let result = self.write(entries, settings, &mut published);
        if result.is_err() {
            // A failed commit can have an ambiguous outcome. Only remove confirmed orphans.
            for id in published {
                if matches!(
                    self.conn
                        .query_row("SELECT count(*) FROM history WHERE id=?", [id], |r| r
                            .get::<_, u64>(0)),
                    Ok(0)
                ) {
                    let _ = fs::remove_file(object_path(&self.objects, id));
                }
            }
        }
        result
    }

    fn write(
        &mut self,
        entries: &[Arc<Capture>],
        settings: &Settings,
        published: &mut Vec<u64>,
    ) -> Result<()> {
        // Publish newly staged images before taking the SQLite write lock.
        // Existing images already own their object file.
        for entry in entries {
            if let Payload::Image {
                source: ImageSource::Staged(source),
                ..
            } = entry.payload.as_ref()
            {
                let id = entry.summary.id.0;
                if !published.contains(&id)
                    && !self.conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM history WHERE id=?)",
                        [id],
                        |row| row.get::<_, bool>(0),
                    )?
                {
                    // Windows needs a writable handle to flush the staged file.
                    File::options()
                        .read(true)
                        .write(cfg!(windows))
                        .open(source)?
                        .sync_all()?;
                    fs::hard_link(source, object_path(&self.objects, id))?;
                    published.push(id);
                }
            }
        }
        #[cfg(unix)]
        if !published.is_empty() {
            File::open(&self.objects)?.sync_all()?;
        }

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut garbage = Vec::new();
        for entry in entries {
            let row = &entry.summary;
            if row.id.0 != row.copy_order && update_recency(&tx, row.id, entry)? {
                // The lookup already compared these other IDs by exact content.
                // The selected record's payload stays where it is.
                for duplicate in &entry.superseded {
                    tx.execute("DELETE FROM history WHERE id=?", [duplicate.0])?;
                }
                continue;
            }
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM history WHERE id=?)",
                [row.id.0],
                |row| row.get::<_, bool>(0),
            )? {
                // A retry may be following a commit that already reached SQLite.
                continue;
            }

            let (kind, body) = payload_fields(&entry.payload, row.kind)?;
            let fingerprint = (!body.is_empty()).then(|| content_fingerprint(&body));
            if let Some(fingerprint) = fingerprint {
                // Recheck in the write transaction if our preferred row has
                // disappeared or another batch saved the same content first.
                let duplicates = duplicate_ids(&tx, kind, row.byte_count, &body, fingerprint)?;
                if let Some(id) = duplicates.iter().min_by_key(|id| id.0).copied() {
                    update_recency(&tx, id, entry)?;
                    for duplicate in duplicates.into_iter().filter(|duplicate| *duplicate != id) {
                        tx.execute("DELETE FROM history WHERE id=?", [duplicate.0])?;
                    }
                    continue;
                }
            }

            if matches!(
                entry.payload.as_ref(),
                Payload::Image {
                    source: ImageSource::Saved(_),
                    ..
                }
            ) {
                // An image can be evicted while its replay is queued.
                // Never recreate a row pointing at an evicted object.
                continue;
            }
            tx.execute(
                "INSERT INTO history (id,copied_ms,kind,label,preview,shortened,bytes,copy_order) VALUES (?,?,?,?,?,?,?,?)",
                params![
                    row.id.0, entry.copied_ms, kind, row.row_preview.as_ref(),
                    row.preview.as_ref(), row.preview_truncated, row.byte_count, row.copy_order,
                ],
            )?;
            tx.execute(
                "INSERT INTO payload VALUES (?,?)",
                params![row.id.0, body.as_ref()],
            )?;
            if let Some(fingerprint) = fingerprint {
                tx.execute(
                    "INSERT INTO content_key VALUES (?,?)",
                    params![row.id.0, fingerprint],
                )?;
            }
        }
        let mut usage = stats(&tx)?;
        let mut cutoff = None;
        {
            let mut stmt = tx.prepare("SELECT id,bytes,kind,COALESCE(copy_order,id) FROM history ORDER BY COALESCE(copy_order,id)")?;
            let mut rows = stmt.query([])?;
            while usage.count > settings.max_entries || usage.bytes > settings.storage_mib * MIB {
                let Some(row) = rows.next()? else { break };
                let id = row.get::<_, u64>(0)?;
                cutoff = Some(row.get::<_, u64>(3)?);
                if row.get::<_, String>(2)?.starts_with("public.") {
                    garbage.push(id);
                }
                usage.count -= 1;
                usage.bytes -= row.get::<_, usize>(1)?;
            }
        }
        if let Some(order) = cutoff {
            tx.execute(
                "DELETE FROM history WHERE COALESCE(copy_order,id)<=?",
                [order],
            )?;
        }
        tx.commit()?;
        for id in garbage {
            let _ = fs::remove_file(object_path(&self.objects, id));
        }
        if cutoff.is_some() {
            let _ = self.conn.execute_batch("PRAGMA incremental_vacuum(256)");
        }
        Ok(())
    }
}

fn update_recency(tx: &Connection, id: EntryId, entry: &Capture) -> Result<bool> {
    let order = entry.summary.copy_order;
    Ok(tx.execute(
        "UPDATE history SET copied_ms=?, copy_order=? WHERE id=? AND COALESCE(copy_order,id) < ?",
        params![entry.copied_ms, order, id.0, order],
    )? > 0)
}
