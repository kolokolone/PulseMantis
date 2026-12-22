use crate::Storage;
use serde::Serialize;

#[derive(sqlx::FromRow, Serialize)]
pub struct Inventory {
    pub timeframe: String,
    pub first_ms: i64,
    pub last_ms: i64,
    pub imported_ms: i64,
    pub rows_count: i64,
    pub payload_bytes: i64,
    pub revision: i64,
}
impl Storage {
    pub async fn inventory(&self, id: i64) -> sqlx::Result<Vec<Inventory>> {
        sqlx::query_as(
            "SELECT * FROM candle_inventory WHERE instrument_id=? ORDER BY timeframe LIMIT 100",
        )
        .bind(id)
        .fetch_all(&self.market.read)
        .await
    }
}
