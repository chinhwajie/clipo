mod deduplication;
mod migrations;
mod queries;
mod reader;
mod writer;

#[cfg(test)]
mod tests;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use sqlx::{
    SqliteConnection,
    sqlite::{SqliteAutoVacuum, SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous},
};

pub(super) use reader::HistoryReader;
pub(super) use writer::HistoryWriter;

#[derive(Clone, Copy, Default)]
pub(crate) struct StorageStats {
    pub count: usize,
    pub bytes: usize,
}

fn connection_options(root: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(root.join("history.sqlite3"))
        .pragma("cache_size", "-2048")
        .row_buffer_size(4)
}

async fn open_writer(root: &Path) -> sqlx::Result<SqliteConnection> {
    use sqlx::ConnectOptions;

    connection_options(root)
        .create_if_missing(true)
        .auto_vacuum(SqliteAutoVacuum::Incremental)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(Duration::from_millis(180))
        .connect()
        .await
}

fn object_path(objects: &Path, id: u64) -> PathBuf {
    objects.join(format!("{id}.image"))
}

#[cfg(test)]
pub(super) mod test_db {
    use super::{Path, SqliteConnection, connection_options};
    use futures_lite::future::block_on;
    use sqlx::ConnectOptions;

    pub(in crate::core::history) fn connect(root: &Path) -> sqlx::Result<SqliteConnection> {
        block_on(connection_options(root).create_if_missing(true).connect())
    }

    pub(in crate::core::history) fn execute(
        conn: &mut SqliteConnection,
        sql: &'static str,
    ) -> sqlx::Result<()> {
        block_on(sqlx::raw_sql(sql).execute(conn)).map(|_| ())
    }
}
