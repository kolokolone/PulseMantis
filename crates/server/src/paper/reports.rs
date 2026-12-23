use super::*;
use std::collections::BTreeMap;
pub const KINDS: &[&str] = &[
    "events", "bars", "signals", "risk", "orders", "fills", "trades", "ledger", "equity", "status",
    "skipped",
];
pub async fn summary(s: &App, w: Wallet) -> Result<Value> {
    let mut after = String::new();
    let mut allocated = D::ZERO;
    let mut pnl = D::ZERO;
    let mut realized = D::ZERO;
    let mut fees = D::ZERO;
    let mut reserved = D::ZERO;
    let mut cash = w.free;
    let mut assets = BTreeMap::<String, D>::new();
    let mut oldest = None;
    let mut count = 0;
    let mut expected = w.capital;
    loop {
        let rows = s.db.paper_list("runs", &w.id, &after, false).await?;
        for r in rows.iter().take(50) {
            if !r.intact() {
                return Err(Failure("CHECKPOINT_INTEGRITY"));
            }
            let m = &r.body["account"];
            let capital: D = decode(&m["capital"])?;
            let liquid: D = decode(&m["cash"])?;
            let positions: Prices = decode(&m["positions"])?;
            expected -= capital;
            if r.body["status"] == "STOPPED" {
                expected += liquid;
            } else {
                cash += liquid;
                allocated += capital;
                reserved += decode::<D>(&m["reserved"])?;
                count += 1;
            }
            for (pair, quantity) in positions {
                if quantity > D::ZERO {
                    *assets.entry(pair).or_default() += quantity;
                    let t = r.body["cursor_ms"].as_i64().unwrap_or_default();
                    oldest = Some(oldest.unwrap_or(t).min(t));
                }
            }
            pnl += decode::<D>(&m["pnl"])?;
            realized += decode::<D>(&m["realized"])?;
            fees += decode::<D>(&m["fees"])?;
            after = r.id.clone();
        }
        if rows.len() <= 50 {
            break;
        }
    }
    let latest = wallet(s, &w.id, &w.id).await?;
    if latest.revision != w.revision {
        return Err(Failure("STALE_REVISION"));
    }
    Ok(
        json!({"mode":"PAPER","wallet":w,"timestamp_ms":now(),"active":count,"allocated":allocated,"cash":cash,"order_reserved":reserved,"available":cash-reserved,"positions":assets,"oldest_mark_ms":oldest,"equity":w.capital+pnl,"pnl":pnl,"return":pnl/w.capital,"realized":realized,"unrealized":pnl-realized,"fees":fees,"reconciled":expected==w.free,"valuation":"FIFO / last confirmed close per run, stopped inventory frozen"}),
    )
}
pub async fn page(s: &App, r: &Record, kind: &str, after: i64, limit: i64) -> Result<Value> {
    if !KINDS.contains(&kind) || after < 0 || !(1..=500).contains(&limit) {
        return Err(Failure("INVALID_QUERY"));
    }
    let mut items = s.db.paper_events(&r.id, kind, after, limit + 1).await?;
    let next = if items.len() > limit as usize {
        items.pop();
        items.last().map(|e| e["seq"].clone())
    } else {
        None
    };
    Ok(json!({"run_id":r.id,"items":items,"next":next,"mode":"PAPER","wallet":r.wallet}))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    run_id: String,
    dataset: String,
    after: Option<i64>,
    limit: Option<i64>,
    fields: Option<Vec<String>>,
}
pub async fn query(s: &App, body: &Value, scope: &str) -> Result<Value> {
    let q: Query = decode(body)?;
    let r = s.db.paper_record("runs", &q.run_id, scope).await?;
    let mut v = page(
        s,
        &r,
        &q.dataset,
        q.after.unwrap_or(0),
        q.limit.unwrap_or(100),
    )
    .await?;
    if let Some(fields) = q.fields {
        if fields.is_empty()
            || fields.iter().any(|k| {
                ![
                    "seq",
                    "timestamp_ms",
                    "type",
                    "payload",
                    "run_id",
                    "revision",
                ]
                .contains(&k.as_str())
            })
        {
            return Err(Failure("INVALID_QUERY"));
        }
        for item in v["items"].as_array_mut().unwrap() {
            item.as_object_mut()
                .unwrap()
                .retain(|k, _| fields.contains(k));
        }
    }
    Ok(v)
}
pub async fn check(s: &App, v: &Value, scope: &str, q: &Request) -> Result<Change> {
    if v.as_object().map(|o| o.len()) != Some(1) {
        return Err(Failure("INVALID_REQUEST"));
    }
    let r =
        s.db.paper_record("runs", string(v, "run_id")?, scope)
            .await?;
    let mut report = s.db.paper_integrity(&r).await?;
    let version =
        s.db.strategy_version(
            string(&r.body["config"], "strategy_id")?,
            string(&r.body["config"], "version_id")?,
        )
        .await;
    let reference = version.is_ok_and(|v| v["hash"] == r.body["model"]["version_hash"]);
    let w = wallet(s, &r.wallet, scope).await?;
    let reconciled = summary(s, w).await.is_ok_and(|v| v["reconciled"] == true);
    let valid = checked(&r).is_ok();
    if !valid || !reference || !reconciled {
        report["status"] = json!("FAIL");
    }
    report["reference"] = json!(reference);
    report["wallet_reconciled"] = json!(reconciled);
    report["fifo"] = json!(valid);
    report["run_id"] = json!(r.id);
    report["actor"] = json!(q.actor);
    report["revision"] = json!(r.revision);
    Ok(Change {
        guard: Some((r.id, r.revision)),
        ..Change::save(Record::new("checks", &r.wallet, report))
    })
}
