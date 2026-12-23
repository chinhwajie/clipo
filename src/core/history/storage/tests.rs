use std::{fs, sync::Arc};

use anyhow::Result;
use futures_lite::future::block_on;
use sqlx::SqliteConnection;

use crate::core::{
    history::{Capture, EntryId, PAGE, Payload},
    settings::{MIB, SearchMode, Settings},
};

use super::{HistoryReader, HistoryWriter, object_path, test_db};

fn scalar(conn: &mut SqliteConnection, sql: &'static str) -> sqlx::Result<i64> {
    block_on(sqlx::query_scalar(sql).fetch_one(conn))
}

fn text(id: u64, s: String) -> Arc<Capture> {
    Arc::new(Capture::new(EntryId(id), Payload::Text(s)))
}

#[test]
fn dedup_pagination_and_cleanup_follow_id_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = HistoryWriter::open(dir.path())?;
    assert!(HistoryWriter::open(dir.path()).is_err());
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
    assert_eq!(recent[0].id, EntryId(135));
    assert_eq!(recent[0].copy_order, 136);
    assert_eq!(recent[0].first_copied_ms, rows[134].summary.first_copied_ms);
    let mut reader = HistoryReader::open(dir.path())?;
    let page = reader.page(
        recent.last().unwrap().copy_order,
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
    let mut db = HistoryWriter::open(dir.path())?;
    assert_eq!(db.recent()?.0.bytes, MIB / 2 + 1);
    assert_eq!(db.last_copy_order()?, 139);
    Ok(())
}

#[test]
fn interrupted_publish_only_reclaims_unreferenced_objects() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = HistoryWriter::open(dir.path())?;
    let orphan = object_path(&db.objects, 22);
    let stage = db.objects.join(".stage-interrupted");
    fs::write(&orphan, b"orphan")?;
    fs::write(&stage, b"pending")?;
    drop(db);
    let _db = HistoryWriter::open(dir.path())?;
    assert!(!orphan.exists() && !stage.exists());
    Ok(())
}

#[test]
fn ten_thousand_copies_keep_a_bounded_first_page_and_search_the_tail() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = HistoryWriter::open(dir.path())?;
    let settings = Settings::default();
    for start in (1..=10_000).step_by(16) {
        let batch = (start..start + 16)
            .map(|id| {
                Arc::new(Capture::new(
                    EntryId(id),
                    Payload::Text(format!(
                        "{} {id:05} {} {}",
                        "共同开头".repeat(20),
                        if id == 1 {
                            "hard-to-find"
                        } else {
                            "ordinary-row"
                        },
                        "共同结尾".repeat(20),
                    )),
                ))
            })
            .collect::<Vec<_>>();
        db.commit(&batch, &settings)?;
    }
    let (usage, recent) = db.recent()?;
    assert_eq!(usage.count, 10_000);
    assert_eq!(recent.len(), PAGE);
    let duplicate = Payload::Text(format!(
        "{} {:05} {} {}",
        "共同开头".repeat(20),
        1,
        "hard-to-find",
        "共同结尾".repeat(20),
    ));
    let mut promotion = Capture::new(EntryId(1), duplicate);
    promotion.summary.copy_order = 10_001;
    let started = std::time::Instant::now();
    db.commit(&[Arc::new(promotion)], &settings)?;
    eprintln!(
        "10,000 similar entries, stable-ID update in {:?}",
        started.elapsed()
    );
    let (usage, recent) = db.recent()?;
    assert_eq!(usage.count, 10_000);
    assert_eq!(recent[0].id, EntryId(1));
    assert_eq!(recent[0].copy_order, 10_001);
    let mut reader = HistoryReader::open(dir.path())?;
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

#[test]
fn startup_migrates_legacy_content_keys_atomically() -> Result<()> {
    let root = tempfile::tempdir()?;
    let settings = Settings::default();
    let entries = [
        text(1, "already indexed".into()),
        text(2, "旧文本".into()),
        text(3, "https://example.com/".into()),
        Arc::new(Capture::new(
            EntryId(4),
            Payload::Files(vec!["file:///tmp/legacy.txt".into()]),
        )),
        text(5, String::new()),
    ];
    let mut db = HistoryWriter::open(root.path())?;
    db.commit(&entries, &settings)?;
    test_db::execute(
        &mut db.conn,
        "DROP TABLE _sqlx_migrations;
         ALTER TABLE history DROP COLUMN first_copied_ms;
         PRAGMA user_version=0;
         CREATE TABLE history_meta (
             id INTEGER PRIMARY KEY CHECK(id=1), legacy_content_ceiling INTEGER NOT NULL
         );
         INSERT INTO history_meta VALUES (1, 5);
         CREATE INDEX history_kind_bytes ON history(kind, bytes);
         DELETE FROM content_key WHERE id > 1;
         CREATE TRIGGER fail_backfill BEFORE INSERT ON content_key
         WHEN (SELECT count(*) FROM content_key) > 1
         BEGIN
             SELECT RAISE(ABORT, 'test backfill failure');
         END;",
    )?;
    drop(db);

    assert!(HistoryWriter::open(root.path()).is_err());
    let mut conn = test_db::connect(root.path())?;
    assert_eq!(scalar(&mut conn, "PRAGMA user_version")?, 0);
    assert_eq!(scalar(&mut conn, "SELECT count(*) FROM content_key")?, 1);
    assert_eq!(
        scalar(
            &mut conn,
            "SELECT count(*) FROM sqlite_schema WHERE name='_sqlx_migrations'"
        )?,
        0
    );
    test_db::execute(&mut conn, "DROP TRIGGER fail_backfill")?;
    drop(conn);

    let mut db = HistoryWriter::open(root.path())?;
    assert_eq!(scalar(&mut db.conn, "PRAGMA user_version")?, 1);
    assert_eq!(
        scalar(
            &mut db.conn,
            "SELECT max(version) FROM _sqlx_migrations WHERE success"
        )?,
        2
    );
    assert_eq!(
        scalar(
            &mut db.conn,
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('history_meta', 'history_kind_bytes')",
        )?,
        0
    );
    drop(db);

    let mut db = HistoryWriter::open(root.path())?;
    let mut reader = HistoryReader::open(root.path())?;
    for entry in &entries[..4] {
        assert_eq!(
            reader
                .duplicate_matches(entry)?
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [entry.summary.id]
        );
    }
    assert!(reader.duplicate_matches(&entries[4])?.is_empty());
    let copy = text(6, "旧文本".into());
    db.commit(std::slice::from_ref(&copy), &settings)?;
    let (usage, recent) = db.recent()?;
    assert_eq!(usage.count, entries.len());
    assert_eq!(recent[0].id, EntryId(2));
    assert_eq!(recent[0].copy_order, 6);
    assert_eq!(recent[0].first_copied_ms, None);
    assert_eq!(recent[0].copied_ms, copy.summary.copied_ms);
    Ok(())
}

#[test]
fn startup_adopts_previously_migrated_history() -> Result<()> {
    let root = tempfile::tempdir()?;
    let entry = text(1, "already migrated".into());
    let mut db = HistoryWriter::open(root.path())?;
    db.commit(&[entry.clone()], &Settings::default())?;
    test_db::execute(
        &mut db.conn,
        "DROP TABLE _sqlx_migrations; ALTER TABLE history DROP COLUMN first_copied_ms;",
    )?;
    drop(db);

    let mut db = HistoryWriter::open(root.path())?;
    assert_eq!(
        scalar(
            &mut db.conn,
            "SELECT max(version) FROM _sqlx_migrations WHERE success"
        )?,
        2
    );
    let mut reader = HistoryReader::open(root.path())?;
    assert_eq!(reader.duplicate_matches(&entry)?[0].id, EntryId(1));
    Ok(())
}

#[test]
fn startup_rejects_a_newer_history_schema() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut conn = test_db::connect(root.path())?;
    test_db::execute(&mut conn, "PRAGMA user_version=2147483647")?;
    drop(conn);

    let Err(error) = HistoryWriter::open(root.path()) else {
        panic!("a newer history schema should prevent opening the writer");
    };
    assert!(error.to_string().contains("newer than this Clipo supports"));

    let mut conn = test_db::connect(root.path())?;
    assert_eq!(
        scalar(&mut conn, "PRAGMA user_version")?,
        i64::from(i32::MAX)
    );
    Ok(())
}

#[test]
fn legacy_records_keep_their_ids_when_copy_order_changes() -> Result<()> {
    let root = tempfile::tempdir()?;
    let settings = Settings::default();
    let mut db = HistoryWriter::open(root.path())?;
    let entries: Vec<_> = (1..=70)
        .map(|id| {
            Arc::new(Capture::new(
                EntryId(id),
                Payload::Text(format!("item {id}")),
            ))
        })
        .collect();
    db.commit(&entries, &settings)?;
    // Recreate the schema that precedes copy-order tracking and content keys.
    test_db::execute(
        &mut db.conn,
        "DROP TABLE _sqlx_migrations;
         DROP INDEX history_copy_order;
         ALTER TABLE history DROP COLUMN copy_order;
         ALTER TABLE history DROP COLUMN first_copied_ms;
         DROP TABLE content_key;
         PRAGMA user_version=0;",
    )?;
    drop(db);

    let mut db = HistoryWriter::open(root.path())?;
    let mut reader = HistoryReader::open(root.path())?;
    assert_eq!(db.last_copy_order()?, 70);
    let page = reader.page(i64::MAX as u64, "", SearchMode::Contains, &[], || false)?;
    let cursor = page.rows.last().unwrap().copy_order;
    assert_eq!(cursor, 7);

    let mut recent = Capture::new(EntryId(1), Payload::Text("item 1".to_owned()));
    recent.summary.copy_order = 71;
    recent.summary.copied_ms = 2;
    let pending = [Arc::new(recent)];
    let older = reader.page(cursor, "", SearchMode::Contains, &pending, || false)?;
    assert_eq!(
        older.rows.iter().map(|row| row.id.0).collect::<Vec<_>>(),
        [6, 5, 4, 3, 2]
    );
    db.commit(&pending, &settings)?;
    let (usage, current) = db.recent()?;
    assert_eq!(usage.count, 70);
    assert_eq!(current[0].id, EntryId(1));
    assert_eq!(current[0].copy_order, 71);
    assert_eq!(db.last_copy_order()?, 71);
    assert_eq!(
        scalar(&mut db.conn, "SELECT copied_ms FROM history WHERE id=1")?,
        2
    );

    let limited = Settings {
        max_entries: 1,
        ..settings
    };
    db.commit(&[], &limited)?;
    let (usage, latest) = db.recent()?;
    assert_eq!(usage.count, 1);
    assert_eq!(latest[0].id, EntryId(1));
    Ok(())
}

#[cfg(target_os = "windows")]
#[test]
fn native_bitmap_round_trip_preserves_color_alpha_and_row_order() {
    use crate::platform::clipboard::bitmap;
    use image::{ExtendedColorType, ImageEncoder, ImageFormat, codecs::png::PngEncoder};

    let dir = tempfile::tempdir().unwrap();
    let mut db = HistoryWriter::open(dir.path()).unwrap();
    let path = dir.path().join("source.png");
    let pixels = [255, 3, 4, 95, 33, 155, 244, 255];
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, 1, 2, ExtendedColorType::Rgba8)
        .unwrap();
    std::fs::write(&path, &png).unwrap();

    let (original, dib) = bitmap::replay("public.png", &path, png.len()).unwrap();
    assert_eq!(original, png);
    let settings = Settings::default();
    let payload = bitmap::stage(dir.path(), &settings, dib, false).unwrap();
    let id = EntryId(1);
    db.commit(&[Arc::new(Capture::new(id, payload))], &settings)
        .unwrap();
    let mut reader = HistoryReader::open(dir.path()).unwrap();
    let Payload::Image { source, .. } = reader.payload(id).unwrap() else {
        panic!("expected a staged PNG");
    };
    let round_trip = std::fs::read(source.path()).unwrap();
    let decoded = image::load_from_memory_with_format(&round_trip, ImageFormat::Png).unwrap();
    assert_eq!(decoded.into_rgba8().as_raw(), &pixels);
}
