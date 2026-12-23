use crate::Storage;
use domain::Candle;
use indicators::{Config, VERSION};
use serde::Serialize;
use sqlx::{Connection, SqliteConnection, types::Json};

pub const STANDARD: &str = "standard";

type ExistingRow = (String, i64, Option<i64>, i64, i64, i64, f64);
type ProfileRow = (String, i64, i64, i64, i64, f64);
type StaleRow = (String, i64, String, Json<Candle>, i64, i64, i64, i64, f64);

pub fn valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[derive(Serialize)]
pub struct NamedProfile {
    pub id: String,
    #[serde(flatten)]
    pub config: Config,
}

pub enum ProfileChange {
    Applied(Config),
    Stale,
    Conflict,
    Invalid,
}

fn stored(
    profile: &str,
    revision: i64,
    sma: i64,
    volume: i64,
    bollinger: i64,
    deviations: f64,
) -> sqlx::Result<Config> {
    let invalid = || sqlx::Error::Protocol("invalid indicator profile".into());
    let config = Config {
        revision,
        sma_period: usize::try_from(sma).map_err(|_| invalid())?,
        volume_period: usize::try_from(volume).map_err(|_| invalid())?,
        bollinger_period: usize::try_from(bollinger).map_err(|_| invalid())?,
        bollinger_deviations: deviations,
    };
    if !valid_profile_id(profile) || !config.stored() {
        return Err(invalid());
    }
    Ok(config)
}

pub(super) async fn current(
    conn: &mut SqliteConnection,
    profile: &str,
) -> sqlx::Result<Option<Config>> {
    let row: Option<(i64, i64, i64, i64, f64)> = sqlx::query_as(
        "SELECT revision,sma_period,volume_period,bollinger_period,bollinger_deviations FROM indicator_profiles WHERE profile_id=? ORDER BY revision DESC LIMIT 1",
    )
    .bind(profile)
    .fetch_optional(conn)
    .await?;
    row.map(|(revision, sma, volume, bollinger, deviations)| {
        stored(profile, revision, sma, volume, bollinger, deviations)
    })
    .transpose()
}

pub(super) async fn latest_all(conn: &mut SqliteConnection) -> sqlx::Result<Vec<(String, Config)>> {
    let rows: Vec<ProfileRow> = sqlx::query_as(
        "SELECT p.profile_id,p.revision,p.sma_period,p.volume_period,p.bollinger_period,p.bollinger_deviations
         FROM indicator_profiles p
         WHERE p.revision=(SELECT max(x.revision) FROM indicator_profiles x WHERE x.profile_id=p.profile_id)
         ORDER BY p.profile_id",
    )
    .fetch_all(conn)
    .await?;
    let mut profiles = Vec::with_capacity(rows.len());
    for (profile, revision, sma, volume, bollinger, deviations) in rows {
        profiles.push((
            profile.clone(),
            stored(&profile, revision, sma, volume, bollinger, deviations)?,
        ));
    }
    Ok(profiles)
}

impl Storage {
    pub async fn indicator_config(&self, profile: &str) -> sqlx::Result<Option<Config>> {
        let mut conn = self.market.read.acquire().await?;
        current(&mut conn, profile).await
    }
    pub async fn indicator_profiles(&self) -> sqlx::Result<Vec<NamedProfile>> {
        let mut conn = self.market.read.acquire().await?;
        Ok(latest_all(&mut conn)
            .await?
            .into_iter()
            .map(|(id, config)| NamedProfile { id, config })
            .collect())
    }
    pub async fn configure_indicators(
        &self,
        id: &str,
        profile: &str,
        q: Config,
        now: i64,
    ) -> sqlx::Result<ProfileChange> {
        if !valid_profile_id(profile) || !q.valid() {
            return Ok(ProfileChange::Invalid);
        }
        let mut writer = self.market.write().await?;
        let mut tx = writer.begin().await?;
        let existing: Option<ExistingRow> = sqlx::query_as(
            "SELECT profile_id,revision,base_revision,sma_period,volume_period,bollinger_period,bollinger_deviations FROM indicator_profiles WHERE request_id=?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let expected_base = (q.revision > 0).then_some(q.revision);
        if let Some((stored_profile, revision, base, sma, volume, bollinger, deviations)) = existing
        {
            let same = stored_profile == profile
                && base == expected_base
                && sma == q.sma_period as i64
                && volume == q.volume_period as i64
                && bollinger == q.bollinger_period as i64
                && deviations == q.bollinger_deviations;
            return Ok(if same {
                ProfileChange::Applied(Config { revision, ..q })
            } else {
                ProfileChange::Conflict
            });
        }
        let revision = match current(&mut tx, profile).await? {
            None if q.revision == 0 => 1,
            None => return Ok(ProfileChange::Stale),
            Some(old) if old.revision == q.revision => old.revision + 1,
            Some(_) => return Ok(ProfileChange::Stale),
        };
        let base = (revision > 1).then_some(q.revision);
        sqlx::query(
            "INSERT INTO indicator_profiles(profile_id,revision,sma_period,volume_period,bollinger_period,bollinger_deviations,created_ms,request_id,base_revision) VALUES(?,?,?,?,?,?,?,?,?)",
        )
        .bind(profile)
        .bind(revision)
        .bind(q.sma_period as i64)
        .bind(q.volume_period as i64)
        .bind(q.bollinger_period as i64)
        .bind(q.bollinger_deviations)
        .bind(now)
        .bind(id)
        .bind(base)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(ProfileChange::Applied(Config { revision, ..q }))
    }

    /// Refresh one missing or stale checkpoint under the same writer lock as live closures.
    pub async fn refresh_indicator_tail(&self) -> sqlx::Result<bool> {
        let mut writer = self.market.write().await?;
        let mut tx = writer.begin().await?;
        let row: Option<StaleRow> = sqlx::query_as(
                "SELECT ip.profile_id,c.instrument_id,c.timeframe,c.payload,
                        ip.revision,ip.sma_period,ip.volume_period,ip.bollinger_period,ip.bollinger_deviations
                 FROM indicator_profiles ip
                 JOIN (SELECT instrument_id,timeframe,max(open_ms) AS open_ms FROM candles GROUP BY instrument_id,timeframe) latest
                 JOIN candles c ON c.instrument_id=latest.instrument_id AND c.timeframe=latest.timeframe AND c.open_ms=latest.open_ms
                 LEFT JOIN indicator_checkpoints ic
                   ON ic.profile_id=ip.profile_id AND ic.instrument_id=c.instrument_id
                  AND ic.timeframe=c.timeframe AND ic.algorithm_version=?
                 WHERE ip.revision=(SELECT max(x.revision) FROM indicator_profiles x WHERE x.profile_id=ip.profile_id)
                   AND (ic.profile_id IS NULL OR ic.profile_revision < ip.revision OR json_type(ic.payload,'$.ema') IS NULL)
                 ORDER BY ip.profile_id,c.instrument_id,c.timeframe
                 LIMIT 1",
            )
            .bind(VERSION)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((profile, id, frame, bar, revision, sma, volume, bollinger, deviations)) = row
        else {
            return Ok(false);
        };
        let config = stored(&profile, revision, sma, volume, bollinger, deviations)?;
        crate::derived::checkpoint_profile(&mut tx, &profile, config, id, &frame, &[bar.0]).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn indicator_tail(
        &self,
        id: i64,
        frame: &str,
        profile: &str,
    ) -> sqlx::Result<(Config, Option<serde_json::Value>, bool)> {
        let mut tx = self.market.read.begin().await?;
        let config = current(&mut tx, profile)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;
        let row: Option<(i64, Json<serde_json::Value>)> = sqlx::query_as(
            "SELECT profile_revision,payload FROM indicator_checkpoints WHERE profile_id=? AND instrument_id=? AND timeframe=? AND algorithm_version=?",
        )
        .bind(profile)
        .bind(id)
        .bind(frame)
        .bind(VERSION)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        let pending = row
            .as_ref()
            .is_some_and(|r| r.0 != config.revision || r.1.get("ema").is_none());
        Ok((config, row.filter(|_| !pending).map(|(_, r)| r.0), pending))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_id_rules() {
        for id in ["standard", "short-1", "A_b"] {
            assert!(super::valid_profile_id(id))
        }
        for id in ["", "a b", "a/b", "../x"] {
            assert!(!super::valid_profile_id(id))
        }
    }
}
