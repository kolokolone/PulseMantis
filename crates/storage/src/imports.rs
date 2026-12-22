use crate::{Decision, Storage};
use domain::Window;
use serde::Serialize;
use sqlx::Connection;
#[derive(sqlx::FromRow, Debug, Serialize)]
pub struct Import {
    pub id: String,
    pub created_ms: i64,
    pub status: String,
    pub expected: i64,
    pub received: i64,
    pub error: Option<String>,
    pub retry_ms: i64,
    #[sqlx(json)]
    pub request: Window,
}
impl Storage {
    pub async fn import(&self, id: &str) -> sqlx::Result<Option<Import>> {
        sqlx::query_as("SELECT * FROM imports WHERE id=?")
            .bind(id)
            .fetch_optional(&self.app.read)
            .await
    }
    pub async fn recover_imports(&self) -> sqlx::Result<Vec<Import>> {
        sqlx::query("UPDATE imports SET status='CANCELLED' WHERE status='CANCELLING'")
            .execute(&mut *self.app.write().await?)
            .await?;
        sqlx::query_as("SELECT * FROM imports WHERE status='RUNNING'")
            .fetch_all(&self.app.read)
            .await
    }
    pub async fn start_import(
        &self,
        id: &str,
        w: &Window,
        now: i64,
        expected: i64,
    ) -> sqlx::Result<Decision> {
        let mut writer = self.app.write().await?;
        let mut tx = writer.begin().await?;
        if let Some(row) = sqlx::query_as::<_, Import>("SELECT * FROM imports WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
        {
            return Ok(if row.request == *w {
                Decision::Repeated
            } else {
                Decision::Conflict
            });
        }
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM catalog_commands WHERE id=?1 UNION ALL SELECT 1 FROM watch_commands WHERE id=?1)")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
        {
            return Ok(Decision::Conflict);
        }
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM exchange_settings WHERE venue_id=? AND state='ENABLED')",
        )
        .bind(&w.venue)
        .fetch_one(&mut *tx)
        .await?
        {
            return Ok(Decision::Disabled);
        }
        if sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM imports WHERE venue=? AND status IN ('RUNNING','CANCELLING') UNION ALL SELECT 1 FROM catalog_commands WHERE venue=? AND status='RUNNING')").bind(&w.venue).bind(&w.venue).fetch_one(&mut *tx).await?{return Ok(Decision::Busy)}
        let retry: i64 = sqlx::query_scalar(
            "SELECT coalesce(max(retry_ms),0) FROM public_cooldowns WHERE venue=?",
        )
        .bind(&w.venue)
        .fetch_one(&mut *tx)
        .await?;
        if retry > now {
            return Ok(Decision::Cooldown(retry));
        }
        sqlx::query("INSERT INTO imports(id,venue,request,created_ms,status,expected) VALUES(?,?,?,?,'RUNNING',?)").bind(id).bind(&w.venue).bind(sqlx::types::Json(w)).bind(now).bind(expected).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Decision::Accepted)
    }
    pub async fn cancel_import(&self, id: &str) -> sqlx::Result<()> {
        sqlx::query("UPDATE imports SET status='CANCELLING' WHERE id=? AND status='RUNNING'")
            .bind(id)
            .execute(&mut *self.app.write().await?)
            .await?;
        Ok(())
    }
    pub async fn progress(&self, id: &str, count: i64) -> sqlx::Result<bool> {
        Ok(
            sqlx::query("UPDATE imports SET received=? WHERE id=? AND status='RUNNING'")
                .bind(count)
                .bind(id)
                .execute(&mut *self.app.write().await?)
                .await?
                .rows_affected()
                == 1,
        )
    }
    pub async fn finish_import(
        &self,
        id: &str,
        error: Option<&str>,
        retry: i64,
    ) -> sqlx::Result<()> {
        sqlx::query("UPDATE imports SET status=CASE WHEN status='CANCELLING' THEN 'CANCELLED' WHEN ? IS NOT NULL THEN 'ERROR' WHEN received=expected THEN 'DONE' ELSE 'INCOMPLETE' END,error=?,retry_ms=? WHERE id=? AND status IN ('RUNNING','CANCELLING')").bind(error).bind(error).bind(retry).bind(id).execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
}
