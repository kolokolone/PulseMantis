use crate::Storage;
use crate::cache::{Key, Series};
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
    let rows: Vec<Json<Candle>> = sqlx::query_scalar(
        "SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms<? ORDER BY open_ms DESC LIMIT ?",
    )
    .bind(id)
    .bind(frame)
    .bind(before)
    .bind((config.warmup() - 1) as i64)
    .fetch_all(&mut *conn)
    .await?;
    let mut state =
        Profile::new(config).ok_or_else(|| sqlx::Error::Protocol("invalid profile".into()))?;
    for row in rows.iter().rev() {
        push(&mut state, row)?;
    }
    Ok(state)
}

/// Checkpoint and raw bars share one transaction. Rebuild the tail when repairing older gaps.
pub(super) async fn checkpoint_profile(
    conn: &mut SqliteConnection,
    profile: &str,
    config: Config,
    id: i64,
    frame: &str,
    rows: &[Candle],
) -> sqlx::Result<Values> {
    let last = rows.last().ok_or(sqlx::Error::RowNotFound)?;
    let mut state = warmed(conn, id, frame, last.open_ms, config).await?;
    let current = push(&mut state, last)?;
    let latest: Json<Candle> = sqlx::query_scalar(
        "SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? ORDER BY open_ms DESC LIMIT 1",
    )
    .bind(id)
    .bind(frame)
    .fetch_one(&mut *conn)
    .await?;
    let tail = if latest.open_ms == current.open_ms {
        current.clone()
    } else {
        let mut tail = warmed(conn, id, frame, latest.open_ms, config).await?;
        push(&mut tail, &latest)?
    };
    sqlx::query(
        "INSERT INTO indicator_checkpoints(profile_id,instrument_id,timeframe,algorithm_version,open_ms,payload,profile_revision) VALUES(?,?,?,?,?,?,?) ON CONFLICT(profile_id,instrument_id,timeframe,algorithm_version) DO UPDATE SET profile_revision=excluded.profile_revision, open_ms=excluded.open_ms,payload=excluded.payload",
    )
    .bind(profile)
    .bind(id)
    .bind(frame)
    .bind(VERSION)
    .bind(tail.open_ms)
    .bind(Json(&tail))
    .bind(config.revision)
    .execute(&mut *conn)
    .await?;
    Ok(current)
}

/// Every profile is materialized for the closed bars; the standard profile feeds the live view.
pub(super) async fn checkpoint(
    conn: &mut SqliteConnection,
    id: i64,
    frame: &str,
    rows: &[Candle],
) -> sqlx::Result<Values> {
    let profiles = crate::profiles::latest_all(conn).await?;
    let mut standard = None;
    for (profile, config) in profiles {
        let values = checkpoint_profile(conn, &profile, config, id, frame, rows).await?;
        if profile == crate::profiles::STANDARD {
            standard = Some(values);
        }
    }
    standard.ok_or_else(|| sqlx::Error::Protocol("standard profile missing".into()))
}

impl Storage {
    pub async fn series(&self, id: i64, w: &Window) -> sqlx::Result<(Vec<Candle>, Vec<Values>)> {
        let (bars, points, _) = self
            .configured_series(id, w, crate::profiles::STANDARD)
            .await?;
        Ok((bars, points))
    }
    pub async fn configured_series(
        &self,
        id: i64,
        w: &Window,
        profile: &str,
    ) -> sqlx::Result<(Vec<Candle>, Vec<Values>, Config)> {
        let mut tx = self.market.read.begin().await?;
        let config = crate::profiles::current(&mut tx, profile)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        let key = Key {
            profile: profile.to_owned(),
            revision: config.revision,
            instrument: id,
            timeframe: w.timeframe.clone(),
            from_ms: w.from_ms,
            to_ms: w.to_ms,
        };
        let generation = self.series_cache.lock().unwrap().generation();
        let hit = self.series_cache.lock().unwrap().get(&key, generation);
        if let Some(series) = hit {
            tx.commit().await?;
            return Ok((series.bars, series.points, config));
        }
        let mut state = warmed(&mut tx, id, &w.timeframe, w.from_ms, config).await?;
        let rows: Vec<Json<Candle>> = sqlx::query_scalar(
            "SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms>=? AND open_ms<? ORDER BY open_ms LIMIT 500",
        )
        .bind(id)
        .bind(&w.timeframe)
        .bind(w.from_ms)
        .bind(w.to_ms)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut bars = Vec::with_capacity(rows.len());
        let mut outputs = Vec::with_capacity(rows.len());
        for row in rows {
            outputs.push(push(&mut state, &row)?);
            bars.push(row.0)
        }
        self.series_cache.lock().unwrap().insert(
            key,
            generation,
            Series {
                bars: bars.clone(),
                points: outputs.clone(),
            },
        );
        Ok((bars, outputs, config))
    }
    pub async fn raw_bars(&self, id: i64, w: &Window) -> sqlx::Result<Vec<Candle>> {
        let rows: Vec<Json<Candle>> = sqlx::query_scalar(
            "SELECT payload FROM candles WHERE instrument_id=? AND timeframe=? AND open_ms>=? AND open_ms<? ORDER BY open_ms LIMIT 500",
        )
        .bind(id)
        .bind(&w.timeframe)
        .bind(w.from_ms)
        .bind(w.to_ms)
        .fetch_all(&self.market.read)
        .await?;
        Ok(rows.into_iter().map(|row| row.0).collect())
    }
    pub async fn latest_indicators(
        &self,
        id: i64,
        frame: &str,
    ) -> sqlx::Result<Option<serde_json::Value>> {
        Ok(self
            .indicator_tail(id, frame, crate::profiles::STANDARD)
            .await?
            .1)
    }
}
