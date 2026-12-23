mod reconcile;
mod write;
use crate::Storage;
use domain::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Connection;
pub use write::{Change, Request};

#[derive(Debug)]
pub struct Failure(pub &'static str);
pub type Result<T> = std::result::Result<T, Failure>;
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::RowNotFound) {
            Self("NOT_FOUND")
        } else if e
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation())
        {
            Self("CONFLICT")
        } else {
            tracing::error!(error=%e,"paper storage");
            Self("STORAGE_UNAVAILABLE")
        }
    }
}
pub fn digest(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string()))
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Wallet {
    pub id: String,
    pub venue: String,
    pub currency: String,
    pub capital: Decimal,
    pub free: Decimal,
    pub halted: bool,
    pub revision: i64,
}
#[derive(Clone, sqlx::FromRow, Serialize)]
pub struct Record {
    pub id: String,
    pub wallet: String,
    pub kind: String,
    pub revision: i64,
    pub updated_ms: i64,
    pub body: Value,
    #[serde(skip)]
    pub digest: String,
}
impl Record {
    pub fn new(kind: &str, wallet: &str, body: Value) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            wallet: wallet.into(),
            kind: kind.into(),
            revision: 0,
            updated_ms: 0,
            body,
            digest: String::new(),
        }
    }
    pub fn intact(&self) -> bool {
        self.digest == digest(&self.body)
    }
    pub fn view(&self) -> Value {
        let mut v = json!(self);
        for key in ["book", "state", "chain"] {
            v["body"].as_object_mut().unwrap().remove(key);
        }
        v["integrity"] = json!(self.intact());
        v
    }
}
pub fn chain(current: &Value, events: &[Value]) -> Value {
    let mut value = current.clone();
    for event in events {
        value = json!(digest(&json!([
            value,
            event["type"],
            event["timestamp_ms"],
            event["payload"]
        ])));
    }
    value
}
impl Storage {
    pub async fn paper_access(&self, client: &str) -> Result<(u8, String)> {
        Ok(
            sqlx::query_as("SELECT rights,wallet FROM paper_grants WHERE client=?")
                .bind(client)
                .fetch_optional(&self.app.read)
                .await?
                .unwrap_or_default(),
        )
    }
    pub async fn paper_wallets(&self, scope: &str) -> Result<Vec<Wallet>> {
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT
                 json_object('id',id,'venue',venue,'currency',currency,
                 'capital',capital,'free',free,'revision',revision,
                 'halted',json(iif(halted,'true','false')))
                 FROM paper_wallets WHERE ?1='' OR id=?1 ORDER BY id LIMIT 100",
        )
        .bind(scope)
        .fetch_all(&self.app.read)
        .await?;
        rows.into_iter()
            .map(|r| serde_json::from_value(r).map_err(|_| Failure("WALLET_MISMATCH")))
            .collect()
    }
    pub async fn paper_record(&self, kind: &str, id: &str, scope: &str) -> Result<Record> {
        Ok(sqlx::query_as(
            "SELECT * FROM paper_records WHERE kind=?1 AND id=?2 AND (?3='' OR wallet=?3)",
        )
        .bind(kind)
        .bind(id)
        .bind(scope)
        .fetch_one(&self.app.read)
        .await?)
    }
    pub async fn paper_list(
        &self,
        kind: &str,
        scope: &str,
        after: &str,
        active: bool,
    ) -> Result<Vec<Record>> {
        Ok(sqlx::query_as(
            "SELECT * FROM paper_records WHERE kind=?1 AND (?2='' OR wallet=?2) AND
                 (?3='' OR rowid<(SELECT rowid FROM paper_records WHERE id=?3 AND kind=?1 AND
                 (?2='' OR wallet=?2))) AND (?4=0 OR
                 json_extract(body,'$.status')!='STOPPED') ORDER BY rowid DESC LIMIT 51",
        )
        .bind(kind)
        .bind(scope)
        .bind(after)
        .bind(active)
        .fetch_all(&self.app.read)
        .await?)
    }
    pub async fn paper_events(
        &self,
        id: &str,
        kind: &str,
        after: i64,
        limit: i64,
    ) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar(
            "SELECT
                 json_object('seq',seq,'run_id',run_id,'revision',revision,'type',kind,
                 'timestamp_ms',at_ms,'payload',json(payload))
                 FROM paper_events WHERE run_id=?1 AND seq>?2 AND (?3='events' OR kind=?3)
                 ORDER BY seq LIMIT ?4",
        )
        .bind(id)
        .bind(after)
        .bind(kind)
        .bind(limit.clamp(1, 501))
        .fetch_all(&self.app.read)
        .await?)
    }
    /// One decision per id, one terminal order and at most one fill in OHLCV-1.
    pub async fn paper_trace(&self, id: &str, order_id: i64) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar(
            "SELECT json_object('seq',seq,'run_id',run_id,'revision',revision,
                'type',kind,'timestamp_ms',at_ms,'payload',json(payload))
             FROM paper_events WHERE run_id=?1
               AND coalesce(json_extract(payload,'$.order_id'),json_extract(payload,'$.id'))=?2
             ORDER BY seq LIMIT 16",
        )
        .bind(id)
        .bind(order_id)
        .fetch_all(&self.app.read)
        .await?)
    }
    pub async fn paper_integrity(&self, r: &Record) -> Result<Value> {
        self.paper_scan(r, true).await
    }
    pub async fn paper_scan(&self, r: &Record, bounded: bool) -> Result<Value> {
        let mut journal = reconcile::Journal::new(r);
        let mut consistent = true;
        let mut cursor = 0;
        let mut hash = Value::Null;
        let mut count = 0;
        let mut ledger = 0;
        let mut fills = 0;
        let mut gaps = 0;
        let mut last = None;
        let step =
            domain::interval_ms(r.body["config"]["timeframe"].as_str().unwrap_or("")).unwrap_or(0);
        loop {
            let events = self.paper_events(&r.id, "events", cursor, 500).await?;
            for e in &events {
                cursor = e["seq"].as_i64().ok_or(Failure("LEDGER_MISMATCH"))?;
                consistent &= journal.accept(e).is_some();
                match e["type"].as_str() {
                    Some("ledger") => ledger += 1,
                    Some("fills") => fills += 1,
                    Some("equity") => {
                        let time = e["timestamp_ms"].as_i64().unwrap_or_default();
                        if last.is_some_and(|t: i64| t.checked_add(step) != Some(time)) {
                            gaps += 1;
                        }
                        last = Some(time);
                    }
                    _ => {}
                }
            }
            count += events.len();
            hash = chain(&hash, &events);
            if events.len() < 500 {
                break;
            }
            tokio::task::yield_now().await;
            if bounded && count >= 50000 {
                return Ok(json!({"status":"INCONCLUSIVE","events":count,"reason":"CHECK_LIMIT"}));
            }
        }
        let duplicates: i64 = sqlx::query_scalar(
            "SELECT count(*)-count(DISTINCT json_extract(payload,'$.order_id')) FROM
                 paper_events WHERE run_id=? AND kind='fills'",
        )
        .bind(&r.id)
        .fetch_one(&self.app.read)
        .await?;
        consistent &= journal.matches(r);
        let valid = consistent
            && r.intact()
            && hash == r.body["chain"]
            && ledger == fills
            && gaps == 0
            && duplicates == 0;
        Ok(
            json!({"status":if valid{"PASS"}else{"FAIL"},"events":count,"fills":fills,"ledger":ledger,"replayed":consistent,"duplicates":duplicates,"gaps":gaps,"chain":hash==r.body["chain"],"checkpoint":r.intact()}),
        )
    }
}
