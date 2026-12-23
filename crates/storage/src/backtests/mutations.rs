use super::*;
use uuid::Uuid;
pub struct Command {
    pub actor: String,
    pub operation: String,
    pub key: String,
    pub digest: String,
    pub now: i64,
}
pub enum Action<'a> {
    Save {
        existing: Option<(&'a str, i64)>,
        hash: &'a str,
        snapshot: &'a Value,
        summary: &'a Value,
        name: Option<&'a str>,
    },
    Launch {
        plan_id: &'a str,
        hash: &'a str,
        replay: Option<&'a str>,
    },
    Control {
        id: &'a str,
        action: &'a str,
    },
}
async fn cached(conn: &mut sqlx::SqliteConnection, c: &Command) -> Result<Option<Value>> {
    let row:Option<(String,Value)>=sqlx::query_as("SELECT digest,result FROM backtest_requests WHERE actor=? AND operation=? AND request_key=?")
 .bind(&c.actor).bind(&c.operation).bind(&c.key).fetch_optional(conn).await?;
    match row {
        Some((d, _)) if d != c.digest => Err(Failure::Conflict),
        Some((_, value)) => Ok(Some(value)),
        None => Ok(None),
    }
}
const CAPACITY: &str = "SELECT COUNT(*)>=2 OR (?1!='operator' AND COUNT(*) FILTER(WHERE actor=?1)>0) FROM runs WHERE status IN ('RUNNING','PAUSED')";
impl Storage {
    pub async fn backtest_capacity(&self, actor: &str) -> Result<()> {
        if sqlx::query_scalar::<_, bool>(CAPACITY)
            .bind(actor)
            .fetch_one(&self.app.read)
            .await?
        {
            return Err(Failure::Busy);
        }
        Ok(())
    }
    pub async fn repeated(&self, c: &Command) -> Result<Option<Value>> {
        let mut conn = self.app.read.acquire().await?;
        cached(&mut conn, c).await
    }
    /// A successful launch returns true exactly once, even for concurrent retries.
    pub async fn backtest_command(&self, c: &Command, action: Action<'_>) -> Result<(Value, bool)> {
        let mut conn = self.app.write().await?;
        let mut tx = conn.begin().await?;
        if let Some(v) = cached(&mut tx, c).await? {
            return Ok((v, false));
        }
        let fresh = Uuid::new_v4().to_string();
        let mut launch = false;
        let value = match action {
            Action::Save {
                existing,
                hash,
                snapshot,
                summary,
                name,
            } => {
                sqlx::query("INSERT INTO backtest_datasets(hash,version_id,snapshot,summary,created_ms) VALUES(?,?,?,?,?) ON CONFLICT(hash) DO NOTHING")
 .bind(hash).bind(snapshot["plan"]["version_id"].as_str()).bind(snapshot).bind(summary).bind(c.now).execute(&mut *tx).await?;
                let (id, revision) = if let Some((id, old)) = existing {
                    let n=sqlx::query("UPDATE plans SET revision=revision+1,snapshot_hash=?1,updated_ms=?2,name=coalesce(?3,name) WHERE id=?4 AND revision=?5 AND (?6='operator' OR actor=?6)")
 .bind(hash).bind(c.now).bind(name).bind(id).bind(old).bind(&c.actor).execute(&mut *tx).await?.rows_affected();
                    if n == 0 {
                        return Err(Failure::Stale);
                    }
                    (id, old + 1)
                } else {
                    sqlx::query("INSERT INTO plans(id,actor,revision,mode,snapshot_hash,updated_ms,name) VALUES(?,?,1,'BACKTEST',?,?,?)")
                        .bind(&fresh)
                        .bind(&c.actor)
                        .bind(hash)
                        .bind(c.now)
                        .bind(name.unwrap_or(""))
                        .execute(&mut *tx)
                        .await?;
                    (fresh.as_str(), 1)
                };
                let saved_name: String = sqlx::query_scalar("SELECT name FROM plans WHERE id=?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
                json!({"id":id,"name":saved_name,"snapshot_hash":hash,"revision":revision,"mode":"BACKTEST"})
            }
            Action::Launch {
                plan_id,
                hash,
                replay,
            } => {
                let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM plans WHERE id=?1 AND snapshot_hash=?2 AND (?3='operator' OR actor=?3) AND ?4 IS NULL UNION ALL SELECT 1 FROM runs WHERE plan_id=?1 AND snapshot_hash=?2 AND (?3='operator' OR actor=?3) AND id=?4)")
 .bind(plan_id).bind(hash).bind(&c.actor).bind(replay).fetch_one(&mut *tx).await?;
                if !valid {
                    return Err(Failure::Stale);
                }
                let (total,enabled):(i64,bool)=sqlx::query_as("SELECT json_extract(summary,'$.total'),EXISTS(SELECT 1 FROM exchange_settings WHERE venue_id=json_extract(summary,'$.plan.venue') AND state='ENABLED') FROM backtest_datasets WHERE hash=?").bind(hash).fetch_one(&mut *tx).await?;
                if !enabled {
                    return Err(Failure::Disabled);
                }
                let busy: bool = sqlx::query_scalar(CAPACITY)
                    .bind(&c.actor)
                    .fetch_one(&mut *tx)
                    .await?;
                if busy {
                    return Err(Failure::Busy);
                }
                sqlx::query("INSERT INTO runs(id,actor,plan_id,snapshot_hash,mode,status,total,created_ms,replay_of) VALUES(?,?,?,?,'BACKTEST','RUNNING',?,?,?)")
 .bind(&fresh).bind(&c.actor).bind(plan_id).bind(hash).bind(total).bind(c.now).bind(replay).execute(&mut *tx).await?;
                launch = true;
                json!({"id":fresh,"status":"RUNNING","mode":"BACKTEST","snapshot_hash":hash})
            }
            Action::Control { id, action } => {
                let old: String = sqlx::query_scalar(
                    "SELECT status FROM runs WHERE id=?1 AND (?2='operator' OR actor=?2)",
                )
                .bind(id)
                .bind(&c.actor)
                .fetch_one(&mut *tx)
                .await?;
                let status = match (action, old.as_str()) {
                    ("PAUSE", "RUNNING") => "PAUSED",
                    ("RESUME", "PAUSED") => "RUNNING",
                    ("CANCEL", "RUNNING" | "PAUSED" | "CANCELLED") => "CANCELLED",
                    _ => return Err(Failure::Transition),
                };
                sqlx::query(
                    "UPDATE runs SET status=?,finished_ms=coalesce(finished_ms,?) WHERE id=?",
                )
                .bind(status)
                .bind((status == "CANCELLED").then_some(c.now))
                .bind(id)
                .execute(&mut *tx)
                .await?;
                json!({"id":id,"status":status})
            }
        };
        sqlx::query("INSERT INTO backtest_requests VALUES(?,?,?,?,?,?)")
            .bind(&c.actor)
            .bind(&c.operation)
            .bind(&c.key)
            .bind(&c.digest)
            .bind(&value)
            .bind(c.now)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok((value, launch))
    }
}
