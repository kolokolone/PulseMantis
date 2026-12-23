pub mod backtests;
pub mod paper;
mod profiles;
pub mod strategies;
pub use profiles::NamedProfile;
pub use profiles::ProfileChange;
pub use profiles::STANDARD;
pub use profiles::valid_profile_id;
mod cache;
mod candles;
mod inventory;
pub use inventory::Inventory;
mod derived;
mod imports;
mod venue;
mod watches;
pub use candles::*;
pub use imports::*;
pub use venue::ClockReading;
pub use watches::*;
mod agents;
mod database;
pub use agents::*;
use database::Database;
use std::path::Path;
use std::sync::{Arc, Mutex};
#[derive(Clone)]
pub struct Storage {
    sources: std::path::PathBuf,
    app: Database,
    market: Database,
    series_cache: Arc<Mutex<cache::Cache>>,
}
impl Storage {
    pub async fn open(root: &Path) -> sqlx::Result<Self> {
        let db = root.join("db");
        tokio::fs::create_dir_all(&db).await?;
        let app = Database::open(
            &db.join("app.sqlite3"),
            &sqlx::migrate!("../../migrations/app"),
        )
        .await?;
        let market = Database::open(
            &db.join("market.sqlite3"),
            &sqlx::migrate!("../../migrations/market"),
        )
        .await?;
        Ok(Self {
            sources: root.join("strategies"),
            app,
            market,
            series_cache: Arc::default(),
        })
    }
    pub async fn health(&self) -> (bool, bool) {
        async fn check(db: &Database) -> bool {
            sqlx::query("SELECT version FROM _sqlx_migrations WHERE success=1 LIMIT 1")
                .fetch_one(&db.read)
                .await
                .is_ok()
        }
        tokio::join!(check(&self.app), check(&self.market))
    }
}
#[cfg(test)]
mod tests;

mod catalog;
mod commands;
pub use catalog::*;
pub use commands::*;

#[cfg(test)]
mod market_tests;
