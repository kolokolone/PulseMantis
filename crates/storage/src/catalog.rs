use crate::Storage;
use domain::{Environment, Listing};
use serde::Serialize;
use sqlx::{Connection, QueryBuilder, Sqlite};

#[derive(sqlx::FromRow, Serialize, Debug)]
pub struct Snapshot {
    pub synced_ms: i64,
    pub count: i64,
}
#[derive(sqlx::FromRow, Serialize, Debug)]
pub struct Entry {
    pub symbol: String,
    pub base: String,
    pub quote: String,
    pub status: String,
    #[sqlx(json)]
    pub filters: serde_json::Value,
}
impl Storage {
    pub async fn save_catalog(&self, venue: &str, rows: &[Listing], now: i64) -> sqlx::Result<()> {
        let mut symbols = std::collections::HashSet::new();
        if rows.is_empty()
            || rows.iter().any(|r| {
                r.instrument.venue.0 != venue
                    || r.instrument.environment != Environment::Public
                    || !symbols.insert(&r.instrument.symbol)
            })
        {
            return Err(sqlx::Error::Protocol("invalid catalog".into()));
        }
        let mut writer = self.market.write().await?;
        let mut tx = writer.begin().await?;
        sqlx::query("UPDATE instruments SET present=0 WHERE venue=? AND environment='public' AND market_type='spot'").bind(venue).execute(&mut *tx).await?;
        for batch in rows.chunks(100) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "INSERT INTO instruments(venue,environment,market_type,symbol,base,quote,status,filters,present) ",
            );
            query.push_values(batch, |mut b, r| {
                let i = &r.instrument;
                b.push_bind(venue)
                    .push_bind("public")
                    .push_bind("spot")
                    .push_bind(&i.symbol)
                    .push_bind(&i.base)
                    .push_bind(&i.quote)
                    .push_bind(&r.status)
                    .push_bind(
                        serde_json::json!({"order_types":r.order_types,"rules":r.rules})
                            .to_string(),
                    )
                    .push_bind(1);
            });
            query.push(" ON CONFLICT(venue,environment,market_type,symbol) DO UPDATE SET status=excluded.status,filters=excluded.filters,present=1 WHERE instruments.base=excluded.base AND instruments.quote=excluded.quote");
            if query.build().execute(&mut *tx).await?.rows_affected() != batch.len() as u64 {
                return Err(sqlx::Error::Protocol("instrument identity changed".into()));
            }
        }
        sqlx::query("INSERT INTO catalog_snapshots VALUES(?,'public','spot',?,?) ON CONFLICT DO UPDATE SET synced_ms=excluded.synced_ms,count=excluded.count")
.bind(venue).bind(now).bind(rows.len() as i64).execute(&mut *tx).await?;
        tx.commit().await
    }
    pub async fn snapshot(&self, venue: &str) -> sqlx::Result<Option<Snapshot>> {
        sqlx::query_as("SELECT synced_ms,count FROM catalog_snapshots WHERE venue=? AND environment='public' AND market_type='spot'").bind(venue).fetch_optional(&self.market.read).await
    }
    pub async fn instruments(
        &self,
        venue: &str,
        search: &str,
        after: &str,
        limit: i64,
    ) -> sqlx::Result<Vec<Entry>> {
        sqlx::query_as("SELECT symbol,base,quote,status,filters FROM instruments WHERE venue=? AND environment='public' AND market_type='spot' AND present=1 AND symbol>? AND instr(symbol,?)>0 ORDER BY symbol LIMIT ?")
.bind(venue).bind(after).bind(search).bind(limit.clamp(1,501)).fetch_all(&self.market.read).await
    }
}
