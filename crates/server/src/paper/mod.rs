mod api;
mod commands;
mod contract;
mod live;
mod reports;
use super::*;
pub use contract::{allowed, extend, router};
use domain::Decimal as D;
use engine::{Snapshot, paper::Frame};
use execution::{Book, Prices};
pub use live::{recover, supervise};
use serde::de::DeserializeOwned;
use storage::paper::{Change, Failure, Record, Request, Result, Wallet, digest};
use strategies::session::Session;
fn decode<T: DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| Failure("INVALID_REQUEST"))
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(Failure("INVALID_REQUEST"))
}
fn interval(config: &Value) -> Result<i64> {
    domain::interval_ms(string(config, "timeframe")?).ok_or(Failure("INVALID_TIMEFRAME"))
}
fn boundary(step: i64) -> i64 {
    let t = now();
    t - t % step
}
fn event(kind: &str, payload: Value) -> Value {
    json!({"type":kind,"timestamp_ms":now(),"payload":payload})
}
fn transition(r: &mut Record, events: &mut Vec<Value>, status: &str, reason: &str) {
    events.push(event(
        "status",
        json!({"from":r.body["status"],"to":status,"reason":reason}),
    ));
    r.body["status"] = json!(status);
    r.body["alert"] = if reason.is_empty() {
        Value::Null
    } else {
        json!(reason)
    };
}
async fn wallet(s: &App, id: &str, scope: &str) -> Result<Wallet> {
    if id.is_empty() || (!scope.is_empty() && scope != id) {
        return Err(Failure("NOT_FOUND"));
    }
    s.db.paper_wallets(id)
        .await?
        .pop()
        .ok_or(Failure("NOT_FOUND"))
}
async fn capture(s: &App, config: &Value, end: i64) -> Result<Snapshot> {
    if config["mode"] != "PAPER" {
        return Err(Failure("MODE_NOT_ALLOWED"));
    }
    let mut body = config.clone();
    body["to_ms"] = json!(end);
    body["from_ms"] = json!(end - interval(config)?);
    body["benchmark"] = json!(false);
    backtests::preflight::capture_market(s, body, true)
        .await
        .map_err(|e| match e {
            backtests::Error::Code(c) => Failure(c),
            backtests::Error::Gap(_) => Failure("DATA_GAP"),
        })
}
async fn fresh(s: &App, snap: &Snapshot) -> Result<i64> {
    let watches = s.db.watches().await?;
    let mut oldest = now();
    for market in snap.markets.values() {
        let row = watches
            .iter()
            .find(|w| {
                w.venue == snap.plan.venue
                    && w.symbol == market.symbol
                    && w.timeframe == snap.plan.timeframe
            })
            .ok_or(Failure("WATCH_REQUIRED"))?;
        let state = s.tracking.state(&row.id).await;
        if state.status != "READY" || row.next_ms < snap.plan.to_ms {
            return Err(Failure("STALE_FEED"));
        }
        oldest = oldest.min(state.event_ms.ok_or(Failure("STALE_FEED"))?);
    }
    Ok(oldest)
}
fn model(snap: &Snapshot) -> Value {
    let mut m = snap.summary();
    for k in ["catalog_ms", "dataset_hash", "total"] {
        m.as_object_mut().unwrap().remove(k);
    }
    for k in ["from_ms", "to_ms"] {
        m["plan"].as_object_mut().unwrap().remove(k);
    }
    m
}
async fn validate(s: &App, config: &Value, w: &Wallet) -> Result<(Snapshot, Frame, i64)> {
    if !config["risk"].as_object().is_some_and(|risk| {
        risk.iter()
            .all(|(k, v)| matches!(k.as_str(), "max_open" | "max_per_hour") || v.is_string())
    }) {
        return Err(Failure("INVALID_RISK"));
    }
    if config["venue"] != w.venue || config["currency"] != w.currency {
        return Err(Failure("WALLET_MISMATCH"));
    }
    if config.get("from_ms").is_some()
        || config.get("to_ms").is_some()
        || config.get("benchmark").is_some()
    {
        return Err(Failure("INVALID_REQUEST"));
    }
    let snap = capture(s, config, boundary(interval(config)?)).await?;
    let frame = Frame::new(&snap).map_err(Failure)?;
    if !frame.ready() {
        return Err(Failure("INDICATOR_UNAVAILABLE"));
    }
    let feed = fresh(s, &snap).await?;
    Session::start("probe".into(), json!({"probe":true}))
        .await
        .map_err(|e| Failure(e.0))?;
    Ok((snap, frame, feed))
}
fn checkpoint(r: &mut Record, book: &Book) {
    r.body["book"] = json!(book);
    r.body["account"] = book.account();
}
fn checked(r: &Record) -> Result<Book> {
    if !r.intact() {
        return Err(Failure("CHECKPOINT_INTEGRITY"));
    }
    let book: Book = decode(&r.body["book"])?;
    let prices: Prices = decode(&r.body["prices"])?;
    if book.positions().keys().any(|k| !prices.contains_key(k))
        || !book.check(&prices)
        || book.account() != r.body["account"]
    {
        return Err(Failure("LEDGER_MISMATCH"));
    }
    Ok(book)
}
