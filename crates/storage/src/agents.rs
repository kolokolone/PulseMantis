use crate::Storage;
use serde::Serialize;
use sqlx::Connection;
pub enum Issuance {
    System,
    WithMarket,
    WithIndicators,
    Strategies(u8),
    Research,
    Paper(String, u8),
    Rotate,
}

#[derive(sqlx::FromRow, Serialize)]
pub struct Client {
    id: String,
    scope: String,
    market_read: bool,
    indicators_read: bool,
    strategy_rights: u8,
    backtest_rights: u8,
    paper_rights: u8,
    paper_wallet: Option<String>,
    prefix: String,
    expires_ms: i64,
    revoked: bool,
    last_seen_ms: Option<i64>,
}
#[derive(sqlx::FromRow, Serialize)]
pub struct Event {
    pub timestamp_ms: i64,
    pub request_id: String,
    pub actor: Option<String>,
    pub operation: String,
    pub status: i64,
    pub reason: Option<String>,
    pub correlation: Option<String>,
}

impl Storage {
    pub async fn audit(&self, e: Event) -> sqlx::Result<()> {
        sqlx::query("INSERT INTO audit_events(timestamp_ms,request_id,actor,operation,status,reason,correlation) VALUES(?,?,?,?,?,?,?)")
.bind(e.timestamp_ms).bind(e.request_id).bind(e.actor).bind(e.operation).bind(e.status).bind(e.reason).bind(e.correlation).execute(&mut *self.app.write().await?).await?;
        Ok(())
    }
    pub async fn events(&self) -> sqlx::Result<Vec<Event>> {
        sqlx::query_as("SELECT * FROM audit_events ORDER BY id DESC LIMIT 50")
            .fetch_all(&self.app.read)
            .await
    }
    pub async fn clients(&self) -> sqlx::Result<Vec<Client>> {
        sqlx::query_as("SELECT id,scope,market_read,indicators_read,strategy_rights,backtest_rights,coalesce((SELECT rights FROM paper_grants WHERE client=id_client.id),0) paper_rights,(SELECT wallet FROM paper_grants WHERE client=id_client.id) paper_wallet,prefix,expires_ms,revoked,(SELECT MAX(timestamp_ms) FROM audit_events WHERE actor=id_client.id) last_seen_ms FROM agent_clients id_client JOIN agent_credentials ON client_id=id ORDER BY revoked,id LIMIT 100").fetch_all(&self.app.read).await
    }
    pub async fn identify(
        &self,
        hash: &[u8],
        now: i64,
    ) -> sqlx::Result<Option<(String, String, bool, bool, u8, u8)>> {
        sqlx::query_as("SELECT id,scope,market_read,indicators_read,strategy_rights,backtest_rights FROM agent_clients JOIN agent_credentials ON id=client_id WHERE revoked=0 AND expires_ms>? AND fingerprint=?").bind(now).bind(hash).fetch_optional(&self.app.read).await
    }
    pub async fn issue(
        &self,
        id: &str,
        hash: &[u8],
        prefix: &str,
        expires: i64,
        issuance: Issuance,
    ) -> sqlx::Result<bool> {
        let mut connection = self.app.write().await?;
        let mut tx = connection.begin().await?;
        if !matches!(issuance, Issuance::Rotate) {
            sqlx::query("INSERT INTO agent_clients(id,scope,market_read,indicators_read,strategy_rights,backtest_rights) SELECT ?,'system:read',?,?,?,? WHERE (SELECT COUNT(*) FROM agent_clients WHERE revoked=0)<100")
                .bind(id).bind(matches!(issuance,Issuance::WithMarket|Issuance::WithIndicators|Issuance::Research|Issuance::Paper(..))).bind(matches!(issuance,Issuance::WithIndicators|Issuance::Research|Issuance::Paper(..))).bind(match issuance{Issuance::Strategies(n)=>n,Issuance::Research|Issuance::Paper(_,3|7)=>7,Issuance::Paper(..)=>1,_=>0}).bind(if matches!(issuance,Issuance::Research|Issuance::Paper(_,3|7)){3}else{0})
                .execute(&mut *tx)
                .await?;
        }
        if let Issuance::Paper(wallet, rights) = issuance
            && sqlx::query("INSERT INTO paper_grants SELECT id,?,? FROM agent_clients WHERE id=?")
                .bind(wallet)
                .bind(rights)
                .bind(id)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                != 1
        {
            return Ok(false);
        }
        let n=sqlx::query("INSERT INTO agent_credentials(client_id,fingerprint,prefix,expires_ms) SELECT id,?,?,? FROM agent_clients WHERE id=? AND revoked=0 ON CONFLICT(client_id) DO UPDATE SET fingerprint=excluded.fingerprint,prefix=excluded.prefix,expires_ms=excluded.expires_ms")
.bind(hash).bind(prefix).bind(expires).bind(id).execute(&mut *tx).await?.rows_affected();
        tx.commit().await?;
        Ok(n == 1)
    }
    pub async fn revoke(&self, id: &str) -> sqlx::Result<bool> {
        Ok(sqlx::query("UPDATE agent_clients SET revoked=1 WHERE id=?")
            .bind(id)
            .execute(&mut *self.app.write().await?)
            .await?
            .rows_affected()
            == 1)
    }
}
