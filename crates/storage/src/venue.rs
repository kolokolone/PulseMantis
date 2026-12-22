use crate::{Decision, Storage};
use serde::Serialize;
use sqlx::Connection;

#[derive(sqlx::FromRow, Serialize)]
pub struct ClockReading {
    pub measured_ms: i64,
    pub offset_ms: i64,
    pub roundtrip_ms: i64,
}

impl Storage {
    pub async fn save_clock(&self, venue: &str, reading: ClockReading) -> sqlx::Result<()> {
        sqlx::query("INSERT INTO market_clocks VALUES(?,?,?,?) ON CONFLICT(venue) DO UPDATE SET measured_ms=excluded.measured_ms,offset_ms=excluded.offset_ms,roundtrip_ms=excluded.roundtrip_ms")
 .bind(venue).bind(reading.measured_ms).bind(reading.offset_ms).bind(reading.roundtrip_ms)
 .execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
    pub async fn clock_reading(&self, venue: &str) -> sqlx::Result<Option<ClockReading>> {
        sqlx::query_as("SELECT * FROM market_clocks WHERE venue=?")
            .bind(venue)
            .fetch_optional(&self.app.read)
            .await
    }
    pub async fn stream_interval(&self, venue: &str) -> sqlx::Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT json_extract(config,'$.stream_interval') FROM exchange_settings WHERE venue_id=?")
 .bind(venue).fetch_optional(&self.app.read).await?.flatten())
    }
    pub async fn set_stream_interval(
        &self,
        venue: &str,
        frame: &str,
        id: &str,
        now: i64,
    ) -> sqlx::Result<Decision> {
        let mut writer = self.app.write().await?;
        let mut tx = writer.begin().await?;
        let action = format!("STREAM_INTERVAL/{venue}/{frame}");
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT operation FROM audit_events WHERE request_id=? AND actor='operator' LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(old) = existing {
            return Ok(if old == action {
                Decision::Repeated
            } else {
                Decision::Conflict
            });
        }
        let result=sqlx::query("UPDATE exchange_settings SET config=json_set(config,'$.stream_interval',?) WHERE venue_id=? AND state='ENABLED'")
 .bind(frame).bind(venue).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Ok(Decision::Disabled);
        }
        sqlx::query("INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status) VALUES(?,?,'operator',?,200)")
 .bind(now).bind(id).bind(action).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Decision::Accepted)
    }
}
