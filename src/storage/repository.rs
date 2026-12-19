use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};

use crate::application::{
    history::{
        Capture, EntryId, EntryKind, EntrySummary, ImageSource, PAGE, Page, Payload, display_files,
    },
    settings::{MIB, SearchMode, Settings},
};

const COLUMNS: &str = "id, kind, label, preview, shortened, bytes";

#[derive(Clone, Copy, Default)]
pub(crate) struct Stats {
    pub count: usize,
    pub bytes: usize,
}

pub(crate) struct Database {
    conn: Connection,
    objects: PathBuf,
    // Only one process may recover orphaned objects or allocate capture IDs.
    _lock: File,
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
    })
}

fn stats(conn: &Connection) -> Result<Stats> {
    Ok(
        conn.query_row("SELECT entries,bytes FROM usage WHERE id=1", [], |r| {
            Ok(Stats {
                count: r.get(0)?,
                bytes: r.get(1)?,
            })
        })?,
    )
}

impl Database {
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
                bytes INTEGER NOT NULL
            );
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
            );",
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

    pub fn last_id(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name='history'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    pub fn recent(&self) -> Result<(Stats, Vec<EntrySummary>)> {
        let sql = format!("SELECT {COLUMNS} FROM history ORDER BY id DESC LIMIT ?");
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
        for entry in entries {
            if let Payload::Image { source, .. } = &entry.payload {
                let id = entry.summary.id.0;
                // Windows requires a writable handle to flush file data.
                File::options()
                    .read(true)
                    .write(cfg!(windows))
                    .open(source.path())?
                    .sync_all()?;
                fs::hard_link(source.path(), object_path(&self.objects, id))?;
                published.push(id);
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
            let (kind, body) = match &entry.payload {
                Payload::Text(s) => (
                    if row.kind == EntryKind::Link {
                        "link"
                    } else {
                        "text"
                    },
                    std::borrow::Cow::Borrowed(s.as_str()),
                ),
                Payload::Files(urls) => (
                    "files",
                    std::borrow::Cow::Owned(serde_json::to_string(urls)?),
                ),
                Payload::Image { format, .. } => (format.as_str(), std::borrow::Cow::Borrowed("")),
            };
            // Compare adjacent copies only. Preserve the new ID across the pending/committed boundary.
            let duplicate: Option<u64> = tx
                .query_row(
                    "SELECT h.id FROM history h JOIN payload p ON h.id=p.id
                 WHERE h.id=(SELECT max(id) FROM history) AND h.kind=? AND h.bytes=? AND p.body=?",
                    params![kind, row.byte_count, body.as_ref()],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(id) = duplicate {
                let identical = match &entry.payload {
                    Payload::Image { source, .. } => {
                        same_file(source.path(), &object_path(&self.objects, id)).unwrap_or(false)
                    }
                    _ => true,
                };
                if identical {
                    tx.execute("DELETE FROM history WHERE id=?", [id])?;
                    if row.kind == EntryKind::Image {
                        garbage.push(id);
                    }
                }
            }
            let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
            tx.execute(
                "INSERT INTO history (id,copied_ms,kind,label,preview,shortened,bytes) VALUES (?,?,?,?,?,?,?)",
                params![
                    row.id.0,
                    time,
                    kind,
                    row.row_preview.as_ref(),
                    row.preview.as_ref(),
                    row.preview_truncated,
                    row.byte_count
                ],
            )?;
            tx.execute(
                "INSERT INTO payload VALUES (?,?)",
                params![row.id.0, body.as_ref()],
            )?;
        }

        let mut usage = stats(&tx)?;
        let mut cutoff = None;
        {
            let mut stmt = tx.prepare("SELECT id,bytes,kind FROM history ORDER BY id")?;
            let mut rows = stmt.query([])?;
            while usage.count > settings.max_entries || usage.bytes > settings.storage_mib * MIB {
                let Some(row) = rows.next()? else { break };
                let id = row.get::<_, u64>(0)?;
                cutoff = Some(id);
                if row.get::<_, String>(2)?.starts_with("public.") {
                    garbage.push(id);
                }
                usage.count -= 1;
                usage.bytes -= row.get::<_, usize>(1)?;
            }
        }
        if let Some(id) = cutoff {
            tx.execute("DELETE FROM history WHERE id<=?", [id])?;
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

fn same_file(a: &Path, b: &Path) -> Result<bool> {
    let mut a = BufReader::new(File::open(a)?);
    let mut b = BufReader::new(File::open(b)?);
    let mut buf = [0; 16384];
    let mut other = [0; 16384];
    loop {
        let n = a.read(&mut buf)?;
        if n == 0 {
            return Ok(b.read(&mut other)? == 0);
        }
        b.read_exact(&mut other[..n])?;
        if buf[..n] != other[..n] {
            return Ok(false);
        }
    }
}

pub(crate) struct Reader {
    conn: Connection,
    objects: PathBuf,
}

impl Reader {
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

    pub fn page(
        &self,
        before: u64,
        query: &str,
        mode: SearchMode,
        pending: &[Arc<Capture>],
        canceled: impl Fn() -> bool,
    ) -> Result<Page> {
        let query = query.trim().to_lowercase();
        let mut page = Page::default();
        let mut cursor = before;
        for entry in pending.iter().rev() {
            if entry.summary.id.0 >= before {
                continue;
            }
            cursor = entry.summary.id.0;
            if query.is_empty() || matches_query(&entry.payload, &entry.summary, &query, mode) {
                page.rows.push(entry.summary.clone());
            }
        }
        let sql = if query.is_empty() {
            format!("SELECT {COLUMNS} FROM history WHERE id < ? ORDER BY id DESC LIMIT ?")
        } else {
            format!(
                "SELECT {COLUMNS},body FROM history JOIN payload USING(id) WHERE id < ? ORDER BY id DESC LIMIT ?"
            )
        };
        let mut stmt = self.conn.prepare_cached(&sql)?;
        // Release the read transaction between pages even for a search without hits.
        while page.rows.len() <= PAGE {
            let mut rows = stmt.query(params![cursor, PAGE])?;
            let mut scanned = 0;
            while let Some(row) = rows.next()? {
                ensure!(!canceled(), "Canceled");
                scanned += 1;
                cursor = row.get(0)?;
                if !query.is_empty() {
                    let body = row.get_ref(6)?.as_str()?;
                    let matches = match row.get_ref(1)?.as_str()? {
                        "text" | "link" => mode.matches(&body.to_lowercase(), &query),
                        "files" => {
                            matches_files(&serde_json::from_str::<Vec<String>>(body)?, &query, mode)
                        }
                        _ => mode.matches(&row.get_ref(2)?.as_str()?.to_lowercase(), &query),
                    };
                    if !matches {
                        continue;
                    }
                }
                page.rows.push(summary(row)?);
                if page.rows.len() > PAGE {
                    break;
                }
            }
            if scanned < PAGE {
                break;
            }
        }
        page.more = page.rows.len() > PAGE;
        page.rows.truncate(PAGE);
        Ok(page)
    }
}

fn matches_query(payload: &Payload, row: &EntrySummary, query: &str, mode: SearchMode) -> bool {
    let matches = |s: &str| mode.matches(&s.to_lowercase(), query);
    match payload {
        Payload::Text(text) => matches(text),
        Payload::Files(urls) => matches_files(urls, query, mode),
        Payload::Image { .. } => matches(&row.row_preview),
    }
}

fn matches_files(urls: &[String], query: &str, mode: SearchMode) -> bool {
    display_files(urls).lines().any(|path| {
        mode.matches(&path.to_lowercase(), query)
            || Path::new(path)
                .file_name()
                .is_some_and(|name| mode.matches(&name.to_string_lossy().to_lowercase(), query))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(id: u64, s: String) -> Arc<Capture> {
        Arc::new(Capture::new(EntryId(id), Payload::Text(s)))
    }

    #[test]
    fn dedup_pagination_and_cleanup_follow_id_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Database::open(dir.path())?;
        assert!(Database::open(dir.path()).is_err());
        let mut settings = Settings::default();
        let rows = (1..=135)
            .map(|n| text(n, format!("测试 № {n}")))
            .collect::<Vec<_>>();
        for batch in rows.chunks(16) {
            db.commit(batch, &settings)?;
        }
        db.commit(&[text(136, "测试 № 135".to_owned())], &settings)?;
        let (stats, recent) = db.recent()?;
        assert_eq!(stats.count, 135);
        assert_eq!(recent.len(), PAGE);
        assert_eq!(recent[0].id, EntryId(136));
        let reader = Reader::open(dir.path())?;
        let page = reader.page(
            recent.last().unwrap().id.0,
            "测试",
            SearchMode::StartsWith,
            &[],
            || false,
        )?;
        assert_eq!(page.rows.len(), PAGE);
        assert_eq!(page.rows[0].id, EntryId(71));
        assert!(page.more);
        let tail = reader.page(8, "", SearchMode::Contains, &[], || false)?;
        assert_eq!(tail.rows.len(), 7);
        assert!(!tail.more);
        assert!(
            reader
                .page(100, "missing", SearchMode::Contains, &[], || true)
                .is_err()
        );
        settings.storage_mib = 1;
        db.commit(
            &[
                text(137, "x".repeat(MIB / 2)),
                text(138, "y".repeat(MIB / 2)),
            ],
            &settings,
        )?;
        let (stats, rows) = db.recent()?;
        assert_eq!((stats.count, stats.bytes), (2, MIB));
        assert_eq!(rows[1].id, EntryId(137));
        db.commit(&[text(139, "z".into())], &settings)?;
        assert!(reader.payload(EntryId(137)).is_err());
        drop(db);
        let db = Database::open(dir.path())?;
        assert_eq!(db.recent()?.0.bytes, MIB / 2 + 1);
        assert_eq!(db.last_id()?, 139);
        Ok(())
    }

    #[test]
    fn interrupted_publish_only_reclaims_unreferenced_objects() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Database::open(dir.path())?;
        let orphan = object_path(&db.objects, 22);
        let stage = db.objects.join(".stage-interrupted");
        fs::write(&orphan, b"orphan")?;
        fs::write(&stage, b"pending")?;
        drop(db);
        let _db = Database::open(dir.path())?;
        assert!(!orphan.exists() && !stage.exists());
        Ok(())
    }
}

#[test]
fn ten_thousand_copies_keep_a_bounded_first_page_and_search_the_tail() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = Database::open(dir.path())?;
    let settings = Settings::default();
    for start in (1..=10_000).step_by(16) {
        let batch = (start..start + 16)
            .map(|id| {
                Arc::new(Capture::new(
                    EntryId(id),
                    Payload::Text(format!(
                        "示例文本 {id} {}",
                        if id == 1 { "hard-to-find" } else { "" }
                    )),
                ))
            })
            .collect::<Vec<_>>();
        db.commit(&batch, &settings)?;
    }
    let (usage, recent) = db.recent()?;
    assert_eq!(usage.count, 10_000);
    assert_eq!(recent.len(), PAGE);
    let reader = Reader::open(dir.path())?;
    let started = std::time::Instant::now();
    let results = reader.page(
        i64::MAX as u64,
        "HARD-to-find",
        SearchMode::Contains,
        &[],
        || false,
    )?;
    eprintln!("10,000 short texts, full scan {:?}", started.elapsed());
    assert_eq!(results.rows.len(), 1);
    assert_eq!(results.rows[0].id, EntryId(1));
    Ok(())
}
