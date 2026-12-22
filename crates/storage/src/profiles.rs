use crate::Storage;
use domain::Candle;
use indicators::{Config, VERSION};
use sqlx::{Connection, SqliteConnection, types::Json};

pub enum ProfileChange {
    Applied(Config),
    Stale,
    Conflict,
    Invalid,
}
pub(super) async fn active(conn: &mut SqliteConnection) -> sqlx::Result<Config> {
    let (revision, period, deviations): (i64, i64, f64) = sqlx::query_as(
        "SELECT revision,period,deviations FROM indicator_profiles ORDER BY revision DESC LIMIT 1",
    )
    .fetch_one(conn)
    .await?;
    let config = Config {
        revision,
        period: period as usize,
        deviations,
    };
    if !config.valid() {
        return Err(sqlx::Error::Protocol("invalid indicator profile".into()));
    }
    Ok(config)
}
impl Storage {
    pub async fn indicator_config(&self) -> sqlx::Result<Config> {
        active(&mut *self.market.read.acquire().await?).await
    }
    pub async fn configure_indicators(
        &self,
        id: &str,
        q: Config,
        now: i64,
    ) -> sqlx::Result<ProfileChange> {
        if !q.valid() {
            return Ok(ProfileChange::Invalid);
        }
        let mut writer = self.market.write().await?;
        let mut tx = writer.begin().await?;
        let existing:Option<(i64,i64,i64,f64)>=sqlx::query_as(
 "SELECT revision,base_revision,period,deviations FROM indicator_profiles WHERE request_id=?")
 .bind(id).fetch_optional(&mut *tx).await?;
        if let Some((revision, base, period, deviations)) = existing {
            return Ok(
                if base == q.revision && period == q.period as i64 && deviations == q.deviations {
                    ProfileChange::Applied(Config { revision, ..q })
                } else {
                    ProfileChange::Conflict
                },
            );
        }
        let old = active(&mut tx).await?;
        if old.revision != q.revision {
            return Ok(ProfileChange::Stale);
        }
        let revision=sqlx::query(
 "INSERT INTO indicator_profiles(period,deviations,created_ms,request_id,base_revision) VALUES(?,?,?,?,?)")
 .bind(q.period as i64).bind(q.deviations).bind(now).bind(id).bind(q.revision)
 .execute(&mut *tx).await?.last_insert_rowid();
        tx.commit().await?;
        Ok(ProfileChange::Applied(Config { revision, ..q }))
    }

    /// Refresh one stale checkpoint under the same writer lock as live closures.
    pub async fn refresh_indicator_tail(&self) -> sqlx::Result<bool> {
        let mut writer = self.market.write().await?;
        let mut tx = writer.begin().await?;
        let config = active(&mut tx).await?;
        let row:Option<(i64,String,Json<Candle>)>=sqlx::query_as(
 "SELECT p.instrument_id,p.timeframe,c.payload FROM indicator_checkpoints p
 JOIN candles c ON c.instrument_id=p.instrument_id AND c.timeframe=p.timeframe AND c.open_ms=p.open_ms
 WHERE p.algorithm_version=? AND p.profile_revision<? LIMIT 1")
 .bind(VERSION).bind(config.revision).fetch_optional(&mut *tx).await?;
        if let Some((id, frame, bar)) = row {
            crate::derived::checkpoint(&mut tx, id, &frame, &[bar.0]).await?;
            tx.commit().await?;
            return Ok(true);
        }
        Ok(false)
    }
    pub async fn indicator_tail(
        &self,
        id: i64,
        frame: &str,
    ) -> sqlx::Result<(Config, Option<serde_json::Value>, bool)> {
        let mut tx = self.market.read.begin().await?;
        let config = active(&mut tx).await?;
        let row:Option<(i64,Json<serde_json::Value>)>=sqlx::query_as(
 "SELECT profile_revision,payload FROM indicator_checkpoints WHERE instrument_id=? AND timeframe=? AND algorithm_version=?")
 .bind(id).bind(frame).bind(VERSION).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        let pending = row.as_ref().is_some_and(|r| r.0 != config.revision);
        Ok((config, row.filter(|_| !pending).map(|(_, r)| r.0), pending))
    }
}
