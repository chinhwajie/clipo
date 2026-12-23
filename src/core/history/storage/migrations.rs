use anyhow::{Context, Result, ensure};
use futures_lite::StreamExt;
use sqlx::{Connection, SqliteConnection, migrate::Migrator};

use super::deduplication::content_fingerprint;

static MIGRATOR: Migrator = sqlx::migrate!();

pub(super) async fn migrate(conn: &mut SqliteConnection) -> Result<()> {
    // user_version is the legacy format marker. SQLx tracks new versions in _sqlx_migrations.
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await?;
    ensure!(
        (0..=1).contains(&version),
        "History schema version {version} is newer than this Clipo supports (1)"
    );

    if version == 0 {
        migrate_legacy(conn)
            .await
            .context("Could not migrate legacy history")?;
    }

    MIGRATOR.run(conn).await?;
    Ok(())
}

async fn migrate_legacy(conn: &mut SqliteConnection) -> Result<()> {
    let mut tx = conn.begin().await?;
    let needs_copy_order: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='history')
            AND NOT EXISTS(SELECT 1 FROM pragma_table_info('history') WHERE name='copy_order')",
    )
    .fetch_one(&mut *tx)
    .await?;
    if needs_copy_order {
        sqlx::query("ALTER TABLE history ADD COLUMN copy_order INTEGER")
            .execute(&mut *tx)
            .await?;
    }

    // SQLx runs v1 in a savepoint so its history entry and the backfill commit together.
    MIGRATOR.run_to(1, &mut *tx).await?;
    let mut keys = Vec::new();
    {
        let mut rows = sqlx::query_as::<_, (i64, String)>(
            "SELECT h.id, p.body FROM history h JOIN payload p ON p.id=h.id
             WHERE h.kind IN ('text', 'link', 'files') AND p.body <> ''
               AND NOT EXISTS(SELECT 1 FROM content_key k WHERE k.id=h.id)",
        )
        .fetch(&mut *tx);
        while let Some((id, body)) = rows.try_next().await? {
            keys.push((id, content_fingerprint(&body)));
        }
    }
    for (id, fingerprint) in keys {
        super::queries::insert_content_key(&mut tx, id, fingerprint).await?;
    }
    sqlx::raw_sql(
        "DROP TABLE IF EXISTS history_meta;
         DROP INDEX IF EXISTS history_kind_bytes;
         PRAGMA user_version=1;",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
