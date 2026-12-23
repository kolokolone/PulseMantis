mod files;
#[cfg(test)]
mod tests;
use crate::Storage;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use uuid::Uuid;

pub fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}
#[derive(Debug)]
pub enum Failure {
    Missing,
    Storage,
    Stale,
    Conflict,
    Archived,
    Proof,
    Integrity,
}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::RowNotFound) {
            Self::Missing
        } else {
            Self::Storage
        }
    }
}
pub struct Request {
    pub actor: String,
    pub operation: String,
    pub key: String,
    pub digest: String,
    pub now: i64,
}
pub enum Change {
    Create {
        name: String,
        description: String,
        content: Value,
        parent_version: Option<String>,
    },
    Draft(Value),
    Validate(Value),
    Publish {
        validation_id: String,
        hash: String,
        comment: String,
    },
    Metadata {
        name: String,
        description: String,
        favorite: bool,
        active_version: Option<String>,
    },
    Archive,
}
const SUMMARY: &str = "SELECT json_object('id',s.id,'name',name,'author',s.author,'description',description,'favorite',favorite,'archived',archived,'updated_ms',updated_ms,'active_version',active_version,'parent_id',parent_id,'parent_version',parent_version,'revision',d.revision,'hash',d.hash,'draft_author',d.author,'versions',(SELECT count(*) FROM strategy_versions WHERE strategy_id=s.id),'validation',json((SELECT report FROM strategy_validations WHERE strategy_id=s.id AND revision=d.revision AND hash=d.hash ORDER BY rowid DESC LIMIT 1))) FROM strategies s JOIN strategy_drafts d ON s.id=d.strategy_id";
impl Storage {
    pub async fn strategies(&self, after: &str) -> sqlx::Result<Vec<Value>> {
        sqlx::query_scalar(&format!("{SUMMARY} WHERE s.id>? ORDER BY s.id LIMIT 101"))
            .bind(after)
            .fetch_all(&self.app.read)
            .await
    }
    pub async fn strategy(&self, id: &str) -> Result<Value, Failure> {
        let mut tx = self.app.read.begin().await?;
        let mut value: Value = sqlx::query_scalar(&format!("{SUMMARY} WHERE s.id=?"))
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        let draft: Value =
            sqlx::query_scalar("SELECT content FROM strategy_drafts WHERE strategy_id=?")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if value["hash"] != digest(&draft.to_string()) {
            return Err(Failure::Integrity);
        }
        value["draft"] = draft;
        tx.commit().await?;
        Ok(value)
    }
    pub async fn versions(&self, id: &str, after: &str) -> sqlx::Result<Vec<Value>> {
        sqlx::query_scalar("SELECT metadata FROM strategy_versions WHERE strategy_id=?1 AND (?2='' OR rowid<(SELECT rowid FROM strategy_versions WHERE id=?2 AND strategy_id=?1)) ORDER BY rowid DESC LIMIT 101").bind(id).bind(after).fetch_all(&self.app.read).await
    }
    pub async fn replay_strategy(&self, r: &Request) -> Result<Option<Value>, Failure> {
        let mut conn = self.app.read.acquire().await?;
        replay(&mut conn, r).await
    }
    pub async fn change_strategy(
        &self,
        r: &Request,
        id: &str,
        revision: i64,
        change: Change,
    ) -> Result<Value, Failure> {
        let mut writer = self.app.write().await?;
        let mut tx = writer.begin().await?;
        if let Some(result) = replay(&mut tx, r).await? {
            return Ok(result);
        }
        let mut target = id.to_owned();
        let mut current = Value::Null;
        let mut hash = String::new();
        if !id.is_empty() {
            let (rev,stored,content,archived):(i64,String,Value,bool)=sqlx::query_as("SELECT revision,hash,content,archived FROM strategy_drafts JOIN strategies ON id=strategy_id WHERE id=?").bind(id).fetch_one(&mut *tx).await?;
            if rev != revision {
                return Err(Failure::Stale);
            }
            if archived && !matches!(change, Change::Create { .. }) {
                return Err(Failure::Archived);
            }
            if digest(&content.to_string()) != stored {
                return Err(Failure::Integrity);
            }
            hash = stored;
            current = content;
        }
        let mut result = json!({"id":id,"revision":revision,"hash":hash});
        match change {
            Change::Create {
                name,
                description,
                content,
                parent_version,
            } => {
                target = Uuid::new_v4().to_string();
                sqlx::query("INSERT INTO strategies(id,name,description,author,parent_id,parent_version,updated_ms) VALUES(?,?,?,?,?,?,?)")
                .bind(&target).bind(name).bind(description).bind(&r.actor).bind((!id.is_empty()).then_some(id)).bind(parent_version).bind(r.now).execute(&mut *tx).await?;
                let hash = digest(&content.to_string());
                sqlx::query("INSERT INTO strategy_drafts VALUES(?,1,?,?,?)")
                    .bind(&target)
                    .bind(content)
                    .bind(&hash)
                    .bind(&r.actor)
                    .execute(&mut *tx)
                    .await?;
                result = json!({"id":target,"revision":1,"hash":hash});
            }
            Change::Draft(content) => {
                let hash = digest(&content.to_string());
                sqlx::query("UPDATE strategy_drafts SET revision=revision+1,content=?,hash=?,author=? WHERE strategy_id=?")
                .bind(content).bind(&hash).bind(&r.actor).bind(id).execute(&mut *tx).await?;
                result = json!({"id":id,"revision":revision+1,"hash":hash});
            }
            Change::Validate(report) => {
                if report["hash"] != hash || report["revision"] != revision {
                    return Err(Failure::Stale);
                }
                sqlx::query("INSERT INTO strategy_validations VALUES(?,?,?,?,?,?)")
                    .bind(report["validation_id"].as_str())
                    .bind(id)
                    .bind(revision)
                    .bind(hash)
                    .bind(report["valid"] == true)
                    .bind(&report)
                    .execute(&mut *tx)
                    .await?;
                result = report;
            }
            Change::Publish {
                validation_id,
                hash: expected,
                comment,
            } => {
                if hash != expected {
                    return Err(Failure::Proof);
                }
                let proof:Value=sqlx::query_scalar("SELECT report FROM strategy_validations WHERE id=? AND strategy_id=? AND revision=? AND hash=? AND valid=1 AND NOT EXISTS(SELECT 1 FROM strategy_versions WHERE validation_id=strategy_validations.id)")
            .bind(&validation_id).bind(id).bind(revision).bind(&hash).fetch_optional(&mut *tx).await?.ok_or(Failure::Proof)?;
                let version = Uuid::new_v4().to_string();
                let source = current["source"].as_str().ok_or(Failure::Integrity)?;
                let sha = digest(source);
                let draft_author: String =
                    sqlx::query_scalar("SELECT author FROM strategy_drafts WHERE strategy_id=?")
                        .bind(id)
                        .fetch_one(&mut *tx)
                        .await?;
                result = json!({"id":version,"strategy_id":id,"hash":hash,"source_hash":sha,"revision":revision,"author":r.actor,"draft_author":draft_author,"created_ms":r.now,"comment":comment,"validation":proof,"manifest":current["manifest"],"parameters":current["parameters"],"sdk":1,"runtime":proof["runtime"],"indicator_version":proof["indicator_version"],"dependencies":{"sdk":1,"runtime":proof["runtime"],"indicators":proof["indicator_version"]}});
                self.save_source(id, &version, source).await?;
                sqlx::query("INSERT INTO strategy_versions VALUES(?,?,?,?,?)")
                    .bind(version)
                    .bind(id)
                    .bind(validation_id)
                    .bind(sha)
                    .bind(&result)
                    .execute(&mut *tx)
                    .await?;
            }
            Change::Metadata {
                name,
                description,
                favorite,
                active_version,
            } => {
                if let Some(v) = &active_version {
                    self.strategy_version(id, v).await?;
                }
                sqlx::query("UPDATE strategies SET name=?,description=?,favorite=?,active_version=? WHERE id=?")
                .bind(name).bind(description).bind(favorite).bind(active_version).bind(id).execute(&mut *tx).await?;
            }
            Change::Archive => {
                sqlx::query("UPDATE strategies SET archived=1 WHERE id=?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        sqlx::query("UPDATE strategies SET updated_ms=? WHERE id=?")
            .bind(r.now)
            .bind(target)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO strategy_requests VALUES(?,?,?,?,?,?)")
            .bind(&r.actor)
            .bind(&r.operation)
            .bind(&r.key)
            .bind(&r.digest)
            .bind(&result)
            .bind(r.now)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result)
    }
}
async fn replay(conn: &mut sqlx::SqliteConnection, r: &Request) -> Result<Option<Value>, Failure> {
    let row:Option<(String,Value)>=sqlx::query_as("SELECT digest,result FROM strategy_requests WHERE actor=? AND operation=? AND request_key=?")
 .bind(&r.actor).bind(&r.operation).bind(&r.key).fetch_optional(conn).await?;
    match row {
        Some((d, _)) if d != r.digest => Err(Failure::Conflict),
        Some((_, value)) => Ok(Some(value)),
        None => Ok(None),
    }
}
