use crate::Storage;
use serde::Serialize;
use sqlx::Connection;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Command {
    pub id: String,
    pub venue: String,
    pub action: String,
    pub created_ms: i64,
    pub status: String,
    pub error: Option<String>,
    pub retry_ms: Option<i64>,
}
#[derive(Debug, PartialEq)]
pub enum Decision {
    Accepted,
    Repeated,
    Conflict,
    Busy,
    Disabled,
    PaperActive,
    Cooldown(i64),
}
impl Storage {
    pub async fn cooldown(&self, venue: &str) -> sqlx::Result<i64> {
        sqlx::query_scalar("SELECT coalesce(max(retry_ms),0) FROM public_cooldowns WHERE venue=?")
            .bind(venue)
            .fetch_one(&self.app.read)
            .await
    }
    pub async fn defer_stream(&self, venue: &str, until: i64) -> sqlx::Result<()> {
        sqlx::query("INSERT INTO stream_cooldowns(venue,retry_ms) VALUES(?,?) ON CONFLICT(venue) DO UPDATE SET retry_ms=max(retry_ms,excluded.retry_ms)")
            .bind(venue).bind(until).execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
    pub async fn recover_catalog(&self) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE catalog_commands SET status='ERROR',error='INTERRUPTED' WHERE status='RUNNING'",
        )
        .execute(&mut *self.app.write().await?)
        .await?;
        Ok(())
    }
    pub async fn venue_status(&self, venue: &str) -> sqlx::Result<(String, Option<Command>)> {
        let mut tx = self.app.read.begin().await?;
        let state = sqlx::query_scalar("SELECT state FROM exchange_settings WHERE venue_id=?")
            .bind(venue)
            .fetch_optional(&mut *tx)
            .await?
            .unwrap_or_else(|| "DISABLED".into());
        let command = sqlx::query_as(
            "SELECT * FROM catalog_commands WHERE venue=? ORDER BY rowid DESC LIMIT 1",
        )
        .bind(venue)
        .fetch_optional(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((state, command))
    }
    pub async fn command(&self, id: &str) -> sqlx::Result<Option<Command>> {
        sqlx::query_as("SELECT * FROM catalog_commands WHERE id=?")
            .bind(id)
            .fetch_optional(&self.app.read)
            .await
    }
    pub async fn start_command(
        &self,
        venue: &str,
        id: &str,
        action: &str,
        now: i64,
    ) -> sqlx::Result<Decision> {
        let mut writer = self.app.write().await?;
        let mut tx = writer.begin().await?;
        if let Some(existing) =
            sqlx::query_as::<_, Command>("SELECT * FROM catalog_commands WHERE id=?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
        {
            return Ok(if existing.venue == venue && existing.action == action {
                Decision::Repeated
            } else {
                Decision::Conflict
            });
        }
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM imports WHERE id=?1 UNION ALL SELECT 1 FROM watch_commands WHERE id=?1)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
        {
            return Ok(Decision::Conflict);
        }
        let running: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM catalog_commands WHERE venue=?1 AND status='RUNNING' UNION ALL SELECT 1 FROM imports WHERE venue=?1 AND status IN ('RUNNING','CANCELLING'))",
        )
        .bind(venue)
        .fetch_one(&mut *tx)
        .await?;
        if running {
            return Ok(Decision::Busy);
        }
        if action=="DISABLE" && sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM paper_records WHERE kind='runs' AND json_extract(body,'$.config.venue')=? AND json_extract(body,'$.status')!='STOPPED')").bind(venue).fetch_one(&mut *tx).await? {return Ok(Decision::PaperActive);}
        if action == "REFRESH" {
            let enabled:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM exchange_settings WHERE venue_id=? AND state='ENABLED')").bind(venue).fetch_one(&mut *tx).await?;
            if !enabled {
                return Ok(Decision::Disabled);
            }
            let retry: i64 = sqlx::query_scalar(
                "SELECT MAX(COALESCE(MAX(retry_ms),0),coalesce((SELECT max(retry_ms) FROM public_cooldowns WHERE venue=?1),0)) FROM catalog_commands WHERE venue=?1",
            )
            .bind(venue)
            .fetch_one(&mut *tx)
            .await?;
            if retry > now {
                return Ok(Decision::Cooldown(retry));
            }
        } else {
            let state = match action {
                "ENABLE" => "ENABLED",
                "DISABLE" => "DISABLED",
                _ => return Ok(Decision::Conflict),
            };
            sqlx::query("INSERT INTO exchange_settings VALUES(?,?,'{}') ON CONFLICT(venue_id) DO UPDATE SET state=excluded.state").bind(venue).bind(state).execute(&mut *tx).await?;
        }
        let sync = action == "REFRESH";
        sqlx::query("INSERT INTO catalog_commands(id,venue,action,created_ms,status,retry_ms) VALUES(?,?,?,?,?,?)")
.bind(id).bind(venue).bind(action).bind(now).bind(if sync{"RUNNING"}else{"DONE"}).bind(sync.then_some(now+60000)).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Decision::Accepted)
    }
    pub async fn finish_command(
        &self,
        id: &str,
        error: Option<&str>,
        retry_ms: i64,
    ) -> sqlx::Result<()> {
        sqlx::query("UPDATE catalog_commands SET status=?,error=?,retry_ms=max(retry_ms,?) WHERE id=? AND status='RUNNING'").bind(if error.is_some(){"ERROR"}else{"DONE"}).bind(error).bind(retry_ms).bind(id).execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
}
