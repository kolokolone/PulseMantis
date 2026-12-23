use super::*;
pub struct Request {
    pub actor: String,
    pub key: String,
    pub action: String,
    pub digest: String,
    pub time: i64,
    pub fingerprint: Option<[u8; 32]>,
}
#[derive(Default)]
pub struct Change {
    pub wallet: Option<Wallet>,
    pub records: Vec<Record>,
    pub events: Vec<Value>,
    pub guard: Option<(String, i64)>,
    pub admission: bool,
}
impl Change {
    pub fn save(r: Record) -> Self {
        Self {
            records: vec![r],
            ..Default::default()
        }
    }
}
async fn cached(conn: &mut sqlx::SqliteConnection, q: &Request) -> Result<Option<Value>> {
    let row: Option<(String, Value)> =
        sqlx::query_as("SELECT digest,result FROM paper_requests WHERE actor=? AND request_key=?")
            .bind(&q.actor)
            .bind(&q.key)
            .fetch_optional(conn)
            .await?;
    match row {
        Some((d, _)) if d != q.digest => Err(Failure("IDEMPOTENCY_CONFLICT")),
        Some((_, v)) => Ok(Some(v)),
        None => Ok(None),
    }
}
impl Storage {
    pub async fn paper_cached(&self, q: &Request) -> Result<Option<Value>> {
        let mut conn = self.app.read.acquire().await?;
        cached(&mut conn, q).await
    }
    pub async fn paper_commit(&self, q: &Request, mut c: Change) -> Result<Value> {
        let mut conn = self.app.write().await?;
        let mut tx = conn.begin().await?;
        if let Some(fp) = q.fingerprint {
            let ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM agent_clients JOIN agent_credentials ON
                 client_id=id WHERE id=? AND fingerprint=? AND revoked=0 AND expires_ms>?)",
            )
            .bind(&q.actor)
            .bind(fp.as_slice())
            .bind(q.time)
            .fetch_one(&mut *tx)
            .await?;
            if !ok {
                return Err(Failure("SCOPE_DENIED"));
            }
        }
        let internal = q.actor == "engine";
        if !internal && let Some(v) = cached(&mut tx, q).await? {
            return Ok(v);
        }
        if let Some((id, rev)) = c.guard {
            let ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM paper_records WHERE id=? AND revision=?)",
            )
            .bind(id)
            .bind(rev)
            .fetch_one(&mut *tx)
            .await?;
            if !ok {
                return Err(Failure("STALE_REVISION"));
            }
        }
        if c.admission {
            let wallet = &c.records[0].wallet;
            let enabled: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM paper_wallets w JOIN exchange_settings e ON
                 e.venue_id=w.venue WHERE w.id=? AND e.state='ENABLED' AND w.halted=0)",
            )
            .bind(wallet)
            .fetch_one(&mut *tx)
            .await?;
            let body = &c.records[0].body;
            let missing: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM json_each(?,'$.model.markets') m WHERE NOT
                 EXISTS(SELECT 1 FROM watches WHERE venue=? AND timeframe=? AND
                 symbol=json_extract(m.value,'$.symbol')))",
            )
            .bind(body)
            .bind(body["config"]["venue"].as_str())
            .bind(body["config"]["timeframe"].as_str())
            .fetch_one(&mut *tx)
            .await?;
            if !enabled || missing {
                return Err(Failure("PAPER_BLOCKED"));
            }
            if c.records[0].revision == 0 {
                let n: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM paper_records WHERE kind='runs' AND
                 json_extract(body,'$.status')!='STOPPED'",
                )
                .fetch_one(&mut *tx)
                .await?;
                if n >= 10 {
                    return Err(Failure("QUOTA_EXCEEDED"));
                }
            }
        }
        let mut result = Value::Null;
        if let Some(w) = c.wallet {
            if w.free < Decimal::ZERO {
                return Err(Failure("INSUFFICIENT_FUNDS"));
            }
            if w.revision == 0 {
                sqlx::query(
                    "INSERT INTO paper_wallets(id,venue,currency,capital,free) VALUES(?,?,?,?,?)",
                )
                .bind(&w.id)
                .bind(&w.venue)
                .bind(&w.currency)
                .bind(w.capital.to_string())
                .bind(w.free.to_string())
                .execute(&mut *tx)
                .await?;
            } else if sqlx::query(
                "UPDATE paper_wallets SET free=?,halted=?,revision=revision+1 WHERE id=? AND
                 revision=?",
            )
            .bind(w.free.to_string())
            .bind(w.halted)
            .bind(&w.id)
            .bind(w.revision)
            .execute(&mut *tx)
            .await?
            .rows_affected()
                != 1
            {
                return Err(Failure("STALE_REVISION"));
            }
            result = json!({"id":w.id,"revision":w.revision+1,"halted":w.halted,"mode":"PAPER"});
        }
        for r in &mut c.records {
            if r.kind == "runs" {
                let h = chain(&r.body["chain"], &c.events);
                r.body["chain"] = h;
            }
            let d = digest(&r.body);
            if r.revision == 0 {
                sqlx::query("INSERT INTO paper_records VALUES(?,?,?,1,?,?,?)")
                    .bind(&r.id)
                    .bind(&r.wallet)
                    .bind(&r.kind)
                    .bind(&r.body)
                    .bind(d)
                    .bind(q.time)
                    .execute(&mut *tx)
                    .await?;
            } else if sqlx::query(
                "UPDATE paper_records SET body=?,digest=?,updated_ms=?,revision=revision+1
                 WHERE id=? AND revision=? AND wallet=? AND kind=?",
            )
            .bind(&r.body)
            .bind(d)
            .bind(q.time)
            .bind(&r.id)
            .bind(r.revision)
            .bind(&r.wallet)
            .bind(&r.kind)
            .execute(&mut *tx)
            .await?
            .rows_affected()
                != 1
            {
                return Err(Failure("STALE_REVISION"));
            }
            if r.kind == "runs" && !c.events.is_empty() {
                sqlx::query(
                    "INSERT INTO paper_events(run_id,revision,kind,at_ms,payload) SELECT
                 ?,?,json_extract(value,'$.type'),json_extract(value,'$.timestamp_ms'),
                 json_extract(value,'$.payload')
                 FROM json_each(?) ORDER BY key",
                )
                .bind(&r.id)
                .bind(r.revision + 1)
                .bind(json!(c.events))
                .execute(&mut *tx)
                .await?;
            }
            result = json!({"id":r.id,"wallet":r.wallet,"revision":r.revision+1,"status":r.body["status"],"mode":"PAPER"});
        }
        if !internal {
            sqlx::query("INSERT INTO paper_requests VALUES(?,?,?,?)")
                .bind(&q.actor)
                .bind(&q.key)
                .bind(&q.digest)
                .bind(&result)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO paper_audit(actor,action,at_ms,record_id,revision,request_key)
                 VALUES(?,?,?,?,?,?)",
            )
            .bind(&q.actor)
            .bind(&q.action)
            .bind(q.time)
            .bind(result["id"].as_str())
            .bind(result["revision"].as_i64())
            .bind(&q.key)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(result)
    }
}
