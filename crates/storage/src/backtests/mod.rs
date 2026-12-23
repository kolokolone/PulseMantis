mod market;
mod mutations;
use crate::Storage;
pub use market::Input;
pub use mutations::{Action, Command};
use serde_json::{Value, json};
use sqlx::{Connection, QueryBuilder, Sqlite};

#[derive(Debug)]
pub enum Failure {
    Missing,
    Storage,
    Conflict,
    Stale,
    Busy,
    Transition,
    InvalidInstrument,
    Disabled,
}
type Result<T, E = Failure> = std::result::Result<T, E>;
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::RowNotFound) {
            Self::Missing
        } else {
            Self::Storage
        }
    }
}
#[derive(Default, Clone)]
pub struct ListFilter {
    pub after: String,
    pub limit: i64,
    pub actor: String,
    pub status: String,
    pub mode: String,
    pub venue: String,
    pub strategy_id: String,
    pub version_id: String,
    pub instrument: String,
    pub id: String,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
}
const RUN:&str="SELECT json_object('id',r.id,'actor',r.actor,'mode',r.mode,'plan_id',r.plan_id,
 'snapshot_hash',r.snapshot_hash,'status',r.status,'created_ms',r.created_ms,'finished_ms',r.finished_ms,
 'processed',r.processed,'total',r.total,'error',r.error,'result_hash',r.result_hash,'replay_of',r.replay_of,
 'error_details',json(r.error_details),'timing',json(r.timing),'metrics',json(r.metrics),'snapshot',json(s.summary))
 FROM runs r JOIN backtest_datasets s ON r.snapshot_hash=s.hash";
const PLAN: &str =
    "SELECT json_object('id',r.id,'actor',r.actor,'mode',r.mode,'revision',r.revision,
 'name',r.name,'updated_ms',r.updated_ms,'snapshot_hash',r.snapshot_hash,'snapshot',json(s.summary))
 FROM plans r JOIN backtest_datasets s ON r.snapshot_hash=s.hash";
impl Storage {
    pub async fn backtests(
        &self,
        actor: &str,
        plans: bool,
        id: Option<&str>,
        after: &str,
    ) -> Result<Value> {
        let (select, table) = if plans {
            (PLAN, "plans")
        } else {
            (RUN, "runs")
        };
        if let Some(id) = id {
            return Ok(sqlx::query_scalar(&format!(
                "{select} WHERE r.id=?1 AND (?2='operator' OR r.actor=?2)"
            ))
            .bind(id)
            .bind(actor)
            .fetch_one(&self.app.read)
            .await?);
        }
        let mut items:Vec<Value>=sqlx::query_scalar(&format!("{select} WHERE (?1='operator' OR r.actor=?1) AND (?2='' OR r.rowid<(SELECT rowid FROM {table} WHERE id=?2 AND (?1='operator' OR actor=?1))) ORDER BY r.rowid DESC LIMIT 51")).bind(actor).bind(after).fetch_all(&self.app.read).await?;
        let next = (items.len() > 50).then(|| items[49]["id"].clone());
        items.truncate(50);
        Ok(json!({"items":items,"next":next}))
    }
    pub async fn backtest_list(
        &self,
        caller: &str,
        plans: bool,
        filter: &ListFilter,
    ) -> Result<Value> {
        let (select, table) = if plans {
            (PLAN, "plans")
        } else {
            (RUN, "runs")
        };
        let limit = filter.limit.clamp(1, 500);
        let mut qb = QueryBuilder::<Sqlite>::new(select);
        qb.push(" WHERE (")
            .push_bind(caller)
            .push(" = 'operator' OR r.actor = ")
            .push_bind(caller)
            .push(")");
        if !filter.actor.is_empty() {
            qb.push(" AND r.actor = ").push_bind(filter.actor.clone());
        }
        if !plans && !filter.status.is_empty() {
            qb.push(" AND r.status = ").push_bind(filter.status.clone());
        }
        if !filter.mode.is_empty() {
            qb.push(" AND r.mode = ").push_bind(filter.mode.clone());
        }
        if !filter.venue.is_empty() {
            qb.push(" AND json_extract(s.summary, '$.plan.venue') = ")
                .push_bind(filter.venue.clone());
        }
        if !filter.strategy_id.is_empty() {
            qb.push(" AND json_extract(s.summary, '$.plan.strategy_id') = ")
                .push_bind(filter.strategy_id.clone());
        }
        if !filter.version_id.is_empty() {
            qb.push(" AND json_extract(s.summary, '$.plan.version_id') = ")
                .push_bind(filter.version_id.clone());
        }
        if !filter.instrument.is_empty() {
            qb.push(" AND EXISTS (SELECT 1 FROM json_each(json_extract(s.summary, '$.markets')) WHERE json_each.key = ")
                .push_bind(filter.instrument.clone())
                .push(")");
        }
        if !filter.id.is_empty() {
            qb.push(" AND r.id = ").push_bind(filter.id.clone());
        }
        if !filter.after.is_empty() {
            qb.push(" AND r.rowid < (SELECT rowid FROM ")
                .push(table)
                .push(" WHERE id = ")
                .push_bind(filter.after.clone())
                .push(")");
        }
        if let Some(from_ms) = filter.from_ms {
            qb.push(" AND json_extract(s.summary, '$.plan.to_ms') > ")
                .push_bind(from_ms);
        }
        if let Some(to_ms) = filter.to_ms {
            qb.push(" AND json_extract(s.summary, '$.plan.from_ms') < ")
                .push_bind(to_ms);
        }
        qb.push(" ORDER BY r.rowid DESC LIMIT ")
            .push_bind(limit + 1);
        let mut items: Vec<Value> = qb
            .build_query_scalar()
            .fetch_all(&self.app.read)
            .await
            .map_err(|error| {
                tracing::error!(%error, "backtest list query failed");
                Failure::from(error)
            })?;
        let next = (items.len() > limit as usize).then(|| items[limit as usize - 1]["id"].clone());
        items.truncate(limit as usize);
        Ok(json!({"items": items, "next": next}))
    }
    pub async fn active_backtests(&self) -> sqlx::Result<i64> {
        sqlx::query_scalar("SELECT COUNT(*) FROM runs WHERE status IN ('RUNNING','PAUSED')")
            .fetch_one(&self.app.read)
            .await
    }
    pub async fn backtest_counters(&self) -> sqlx::Result<(i64, i64)> {
        let rejected: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM run_events WHERE kind='risk' AND json_extract(payload, '$.payload.accepted') = 0",
        )
        .fetch_one(&self.app.read)
        .await?;
        let timeouts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM runs WHERE error='WORKER_TIMEOUT' OR json_extract(error_details, '$.category') = 'TIMEOUT'",
        )
        .fetch_one(&self.app.read)
        .await?;
        Ok((rejected, timeouts))
    }
    pub async fn frozen(&self, hash: &str) -> Result<Value> {
        Ok(
            sqlx::query_scalar("SELECT snapshot FROM backtest_datasets WHERE hash=?")
                .bind(hash)
                .fetch_one(&self.app.read)
                .await?,
        )
    }
    pub async fn timeline(
        &self,
        id: &str,
        kind: &str,
        after: i64,
        limit: i64,
    ) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar("SELECT payload FROM run_events WHERE run_id=?1 AND seq>?2 AND (?3='events' OR kind=?3) ORDER BY seq LIMIT ?4")
 .bind(id).bind(after).bind(kind).bind(limit.clamp(1,40001)).fetch_all(&self.app.read).await?)
    }
    pub async fn recover_backtests(&self, now: i64) -> Result<()> {
        sqlx::query("UPDATE runs SET status='ERROR',error='INTERRUPTED',finished_ms=? WHERE status IN ('RUNNING','PAUSED')").bind(now).execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
    pub async fn replay_progress(&self, id: &str, done: usize) -> Result<String> {
        Ok(sqlx::query_scalar("UPDATE runs SET processed=CASE WHEN status='RUNNING' THEN ? ELSE processed END WHERE id=? RETURNING status").bind(done as i64).bind(id).fetch_one(&mut *self.app.write().await?).await?)
    }
    pub async fn fail_run(
        &self,
        id: &str,
        reason: &str,
        details: Option<&Value>,
        now: i64,
    ) -> Result<()> {
        sqlx::query("UPDATE runs SET status='ERROR',error=?,error_details=?,finished_ms=? WHERE id=? AND status IN ('RUNNING','PAUSED')")
            .bind(reason)
            .bind(details)
            .bind(now)
            .bind(id)
            .execute(&mut *self.app.write().await?)
            .await?;
        Ok(())
    }
    pub async fn finish_run(
        &self,
        id: &str,
        result: &Value,
        hash: &str,
        timing: &Value,
        now: i64,
    ) -> Result<bool> {
        let mut conn = self.app.write().await?;
        let mut tx = conn.begin().await?;
        let changed=sqlx::query("UPDATE runs SET status='COMPLETED',processed=?,metrics=?,result_hash=?,timing=?,finished_ms=? WHERE id=? AND status='RUNNING'")
 .bind(result["metrics"]["processed"].as_i64()).bind(&result["metrics"]).bind(hash).bind(timing).bind(now).bind(id).execute(&mut *tx).await?.rows_affected();
        if changed == 0 {
            return Ok(false);
        }
        sqlx::query("INSERT INTO run_events SELECT ?,json_extract(value,'$.seq'),json_extract(value,'$.type'),value FROM json_each(?)")
 .bind(id).bind(&result["events"]).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(true)
    }
}
