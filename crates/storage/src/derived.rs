use crate::Storage;
use domain::{Candle, Window};
use indicators::{Config, Profile, VERSION, Values};
use sqlx::{SqliteConnection, types::Json};

fn push(state: &mut Profile, row: &Candle) -> sqlx::Result<Values> {
    state
        .push(row)
        .ok_or_else(|| sqlx::Error::Protocol("invalid indicator input".into()))
}

async fn warmed(
    conn: &mut SqliteConnection,
    id: i64,
    frame: &str,
    before: i64,
    config: Config,
) -> sqlx::Result<Profile> {
    let rows:Vec<Json<Candle>>=sqlx::query_scalar("SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms<? ORDER BY open_ms DESC LIMIT ?")
.bind(id).bind(frame).bind(before).bind((config.period-1) as i64).fetch_all(&mut *conn).await?;
    let mut state =
        Profile::new(config).ok_or_else(|| sqlx::Error::Protocol("invalid profile".into()))?;
    for row in rows.iter().rev() {
        push(&mut state, row)?;
    }
    Ok(state)
}

/// Checkpoint and raw bars share one transaction. Rebuild the tail when repairing older gaps.
pub(super) async fn checkpoint(
    conn: &mut SqliteConnection,
    id: i64,
    frame: &str,
    rows: &[Candle],
) -> sqlx::Result<Values> {
    let config = crate::profiles::active(conn).await?;
    let last = rows.last().ok_or(sqlx::Error::RowNotFound)?;
    let mut state = warmed(conn, id, frame, last.open_ms, config).await?;
    let current = push(&mut state, last)?;
    let latest:Json<Candle>=sqlx::query_scalar("SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? ORDER BY open_ms DESC LIMIT 1").bind(id).bind(frame).fetch_one(&mut *conn).await?;
    let tail = if latest.open_ms == current.open_ms {
        current.clone()
    } else {
        let mut tail = warmed(conn, id, frame, latest.open_ms, config).await?;
        push(&mut tail, &latest)?
    };
    sqlx::query("INSERT INTO indicator_checkpoints VALUES(?,?,?,?,?,?) ON CONFLICT DO UPDATE SET profile_revision=excluded.profile_revision, open_ms=excluded.open_ms,payload=excluded.payload")
.bind(id).bind(frame).bind(VERSION).bind(tail.open_ms).bind(Json(&tail)).bind(config.revision).execute(&mut *conn).await?;
    Ok(current)
}
impl Storage {
    pub async fn series(&self, id: i64, w: &Window) -> sqlx::Result<(Vec<Candle>, Vec<Values>)> {
        let (bars, points, _) = self.configured_series(id, w).await?;
        Ok((bars, points))
    }
    pub async fn configured_series(
        &self,
        id: i64,
        w: &Window,
    ) -> sqlx::Result<(Vec<Candle>, Vec<Values>, Config)> {
        let mut tx = self.market.read.begin().await?;
        let config = crate::profiles::active(&mut tx).await?;
        let mut profile = warmed(&mut tx, id, &w.timeframe, w.from_ms, config).await?;
        let rows:Vec<Json<Candle>>=sqlx::query_scalar("SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms>=? AND open_ms<? ORDER BY open_ms LIMIT 500").bind(id).bind(&w.timeframe).bind(w.from_ms).bind(w.to_ms).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let mut bars = Vec::with_capacity(rows.len());
        let mut outputs = Vec::with_capacity(rows.len());
        for row in rows {
            outputs.push(push(&mut profile, &row)?);
            bars.push(row.0)
        }
        Ok((bars, outputs, config))
    }
    pub async fn latest_indicators(
        &self,
        id: i64,
        frame: &str,
    ) -> sqlx::Result<Option<serde_json::Value>> {
        Ok(self.indicator_tail(id, frame).await?.1)
    }
}
