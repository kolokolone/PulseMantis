use crate::{Decision, Storage};
use domain::Window;
use serde::{Deserialize, Serialize};
use sqlx::Connection;

pub const MAX_WATCHES: i64 = 20;
#[derive(Clone, Debug, Deserialize, Serialize, sqlx::FromRow, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WatchRequest {
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub enabled: bool,
}
impl WatchRequest {
    pub fn window(&self) -> Option<Window> {
        let step = domain::interval_ms(&self.timeframe)?;
        Some(Window {
            venue: self.venue.clone(),
            symbol: self.symbol.clone(),
            timeframe: self.timeframe.clone(),
            from_ms: 0,
            to_ms: step,
        })
    }
}
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Watch {
    pub id: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub next_ms: i64,
}
impl Storage {
    pub async fn watches(&self) -> sqlx::Result<Vec<Watch>> {
        sqlx::query_as("SELECT * FROM watches ORDER BY venue,symbol,timeframe")
            .fetch_all(&self.app.read)
            .await
    }
    pub async fn watch_cursor(&self, w: &Window) -> sqlx::Result<Option<i64>> {
        sqlx::query_scalar("SELECT next_ms FROM watches WHERE venue=? AND symbol=? AND timeframe=?")
            .bind(&w.venue)
            .bind(&w.symbol)
            .bind(&w.timeframe)
            .fetch_optional(&self.app.read)
            .await
    }
    pub async fn advance_watch(&self, id: &str, next: i64) -> sqlx::Result<()> {
        sqlx::query("UPDATE watches SET next_ms=? WHERE id=? AND next_ms<?")
            .bind(next)
            .bind(id)
            .bind(next)
            .execute(&mut *self.app.write().await?)
            .await?;
        Ok(())
    }
    pub async fn change_watch(
        &self,
        id: &str,
        q: &WatchRequest,
        now: i64,
    ) -> sqlx::Result<Decision> {
        let Some(w) = q.window() else {
            return Ok(Decision::Conflict);
        };
        let mut writer = self.app.write().await?;
        let mut tx = writer.begin().await?;
        if let Some(old) =
            sqlx::query_as::<_, WatchRequest>("SELECT * FROM watch_commands WHERE id=?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
        {
            return Ok(if old == *q {
                Decision::Repeated
            } else {
                Decision::Conflict
            });
        }
        if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM imports WHERE id=?1 UNION ALL SELECT 1 FROM catalog_commands WHERE id=?1)").bind(id).fetch_one(&mut *tx).await?{
 return Ok(Decision::Conflict)
 }
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM exchange_settings WHERE venue_id=? AND state='ENABLED')",
        )
        .bind(&q.venue)
        .fetch_one(&mut *tx)
        .await?
        {
            return Ok(Decision::Disabled);
        }
        sqlx::query("INSERT INTO watch_commands VALUES(?,?,?,?,?,?)")
            .bind(id)
            .bind(&q.venue)
            .bind(&q.symbol)
            .bind(&q.timeframe)
            .bind(q.enabled)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        if q.enabled {
            sqlx::query("INSERT INTO watches VALUES(?,?,?,?,?) ON CONFLICT(venue,symbol,timeframe) DO NOTHING")
 .bind(&q.venue).bind(&q.symbol).bind(&q.timeframe).bind(id).bind(now-now%w.to_ms).execute(&mut *tx).await?;
            if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM watches")
                .fetch_one(&mut *tx)
                .await?
                > MAX_WATCHES
            {
                return Ok(Decision::Busy);
            }
        } else {
            if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM paper_records r,json_each(r.body,'$.model.markets') m WHERE r.kind='runs' AND json_extract(r.body,'$.status')!='STOPPED' AND json_extract(r.body,'$.config.venue')=? AND json_extract(r.body,'$.config.timeframe')=? AND json_extract(m.value,'$.symbol')=?)").bind(&q.venue).bind(&q.timeframe).bind(&q.symbol).fetch_one(&mut *tx).await?{return Ok(Decision::PaperActive);}
            sqlx::query("DELETE FROM watches WHERE venue=? AND symbol=? AND timeframe=?")
                .bind(&q.venue)
                .bind(&q.symbol)
                .bind(&q.timeframe)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(Decision::Accepted)
    }
}
