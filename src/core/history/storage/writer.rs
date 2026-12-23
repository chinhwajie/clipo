use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result};
use futures_lite::{StreamExt, future::block_on};
use sqlx::{Connection, SqliteConnection};

use crate::core::{
    history::{Capture, EntryId, EntrySummary, ImageSource, Payload},
    settings::{MIB, Settings},
};

use super::deduplication::{content_fingerprint, payload_fields};
use super::{StorageStats, migrations, object_path, open_writer, queries};

pub(in crate::core) struct HistoryWriter {
    pub(super) conn: SqliteConnection,
    pub(super) objects: PathBuf,
    // Only one process may recover orphaned objects or allocate capture IDs.
    _lock: File,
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
        block_on(async {
            let mut conn = open_writer(root).await?;
            migrations::migrate(&mut conn).await?;
            let mut db = Self {
                conn,
                objects,
                _lock: lock,
            };
            db.recover().await?;
            Ok(db)
        })
    }

    async fn recover(&mut self) -> Result<()> {
        for entry in fs::read_dir(&self.objects)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let orphan = if let Some(id) = name
                .strip_suffix(".image")
                .and_then(|s| s.parse::<u64>().ok())
            {
                !queries::history_contains(&mut self.conn, EntryId(id)).await?
            } else {
                name.starts_with(".stage-")
            };
            if orphan {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    pub fn last_copy_order(&mut self) -> Result<u64> {
        block_on(queries::last_copy_order(&mut self.conn))
    }

    pub fn recent(&mut self) -> Result<(StorageStats, Vec<EntrySummary>)> {
        block_on(async {
            let rows = queries::recent(&mut self.conn).await?;
            Ok((queries::stats(&mut self.conn).await?, rows))
        })
    }

    pub fn commit(&mut self, entries: &[Arc<Capture>], settings: &Settings) -> Result<()> {
        block_on(async {
            let mut published = Vec::new();
            let result = self.write(entries, settings, &mut published).await;
            if result.is_err() {
                // A failed commit can have an ambiguous outcome. Only remove confirmed orphans.
                for id in published {
                    if matches!(
                        queries::history_contains(&mut self.conn, EntryId(id)).await,
                        Ok(false)
                    ) {
                        let _ = fs::remove_file(object_path(&self.objects, id));
                    }
                }
            }
            result
        })
    }

    async fn write(
        &mut self,
        entries: &[Arc<Capture>],
        settings: &Settings,
        published: &mut Vec<u64>,
    ) -> Result<()> {
        // Publish newly staged images before taking the SQLite write lock.
        // Existing images already own their object file.
        for entry in entries {
            if let Payload::Image { source, .. } = entry.payload.as_ref()
                && let Some(source) = source.staged_path()
            {
                let id = entry.summary.id;
                if !published.contains(&id.0)
                    && !queries::history_contains(&mut self.conn, id).await?
                {
                    // Windows needs a writable handle to flush the staged file.
                    File::options()
                        .read(true)
                        .write(cfg!(windows))
                        .open(source)?
                        .sync_all()?;
                    fs::hard_link(source, object_path(&self.objects, id.0))?;
                    published.push(id.0);
                }
            }
        }
        #[cfg(unix)]
        if !published.is_empty() {
            File::open(&self.objects)?.sync_all()?;
        }

        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        for entry in entries {
            let row = &entry.summary;
            if row.id.0 != row.copy_order && queries::update_recency(&mut tx, row.id, entry).await?
            {
                // The lookup already compared these other IDs by exact content.
                // The selected record's payload stays where it is.
                for duplicate in &entry.superseded {
                    queries::merge_duplicate(&mut tx, row.id, *duplicate).await?;
                }
                continue;
            }
            if queries::history_contains(&mut tx, row.id).await? {
                // A retry may be following a commit that already reached SQLite.
                continue;
            }

            let (kind, body) = payload_fields(&entry.payload, row.kind)?;
            let fingerprint = (!body.is_empty()).then(|| content_fingerprint(&body));
            if let Some(fingerprint) = fingerprint {
                // Recheck in case the preferred row disappeared or another batch saved it first.
                let duplicates =
                    queries::duplicate_matches(&mut tx, kind, row.byte_count, &body, fingerprint)
                        .await?;
                if let Some(id) = duplicates
                    .iter()
                    .map(|record| record.id)
                    .min_by_key(|id| id.0)
                {
                    queries::update_recency(&mut tx, id, entry).await?;
                    for duplicate in duplicates
                        .into_iter()
                        .map(|record| record.id)
                        .filter(|duplicate| *duplicate != id)
                    {
                        queries::merge_duplicate(&mut tx, id, duplicate).await?;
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
            queries::insert_entry(&mut tx, entry, kind, &body, fingerprint).await?;
        }

        let mut usage = queries::stats(&mut tx).await?;
        let mut cutoff = None;
        let mut garbage = Vec::new();
        if usage.count > settings.max_entries || usage.bytes > settings.storage_mib * MIB {
            let mut rows = queries::oldest(&mut tx);
            while usage.count > settings.max_entries || usage.bytes > settings.storage_mib * MIB {
                let Some(row) = rows.try_next().await? else {
                    break;
                };
                cutoff = Some(row.copy_order);
                if row.kind.starts_with("public.") {
                    garbage.push(u64::try_from(row.id)?);
                }
                usage.count -= 1;
                usage.bytes -= usize::try_from(row.bytes)?;
            }
        }
        if let Some(order) = cutoff {
            queries::delete_through(&mut tx, order).await?;
        }
        tx.commit().await?;
        for id in garbage {
            let _ = fs::remove_file(object_path(&self.objects, id));
        }
        if cutoff.is_some() {
            let _ = sqlx::query("PRAGMA incremental_vacuum(256)")
                .execute(&mut self.conn)
                .await;
        }
        Ok(())
    }
}
