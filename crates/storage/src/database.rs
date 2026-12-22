use sqlx::{
    Sqlite, SqlitePool,
    pool::PoolConnection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::sync::Semaphore;

pub(super) const WRITE_CAPACITY: usize = 32;

#[derive(Clone)]
pub(super) struct Database {
    pub read: SqlitePool,
    writer: SqlitePool,
    slots: Arc<Semaphore>,
}
impl Database {
    pub async fn open(path: &Path, migrations: &sqlx::migrate::Migrator) -> sqlx::Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(2));
        let pool = |n| {
            SqlitePoolOptions::new()
                .max_connections(n)
                .acquire_timeout(Duration::from_secs(3))
        };
        let writer = pool(1)
            .connect_with(options.clone().create_if_missing(true))
            .await?;
        migrations.run(&writer).await?;
        let read = pool(2).connect_with(options.read_only(true)).await?;
        Ok(Self {
            writer,
            read,
            slots: Arc::new(Semaphore::new(WRITE_CAPACITY)),
        })
    }

    /// SQLx serializes admitted writers on a single connection. Never queue beyond capacity.
    pub async fn write(&self) -> sqlx::Result<PoolConnection<Sqlite>> {
        let _admission = self
            .slots
            .try_acquire()
            .map_err(|_| sqlx::Error::PoolTimedOut)?;
        self.writer.acquire().await
    }
    #[cfg(test)]
    pub async fn close(&self) {
        self.read.close().await;
        self.writer.close().await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn overload_does_not_block_readers_or_other_database() -> sqlx::Result<()> {
        let root = std::env::temp_dir().join(format!("pm-queue-{}", std::process::id()));
        let storage = crate::Storage::open(&root).await?;
        let app = &storage.app;
        let active = app.write().await?;
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..WRITE_CAPACITY {
            let db = app.clone();
            tasks.spawn(async move { db.write().await.map(drop) });
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            while app.slots.available_permits() > 0 {
                tokio::task::yield_now().await
            }
        })
        .await
        .unwrap();
        assert!(matches!(app.write().await, Err(sqlx::Error::PoolTimedOut)));
        assert_eq!(storage.health().await, (true, true));
        drop(storage.market.write().await?);
        assert!(
            sqlx::query("CREATE TABLE forbidden(x)")
                .execute(&app.read)
                .await
                .is_err()
        );
        drop(active);
        while let Some(result) = tasks.join_next().await {
            result.unwrap()?
        }
        assert_eq!(app.slots.available_permits(), WRITE_CAPACITY);
        app.close().await;
        storage.market.close().await;
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
