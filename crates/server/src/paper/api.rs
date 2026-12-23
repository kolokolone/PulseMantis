use super::*;
use axum::{
    Extension,
    extract::{MatchedPath, Path, Query},
    http::{HeaderMap, Method},
    response::Response,
};
use std::collections::HashMap;
type Who = Option<Extension<agent_api::Identity>>;
type Params = HashMap<String, String>;
fn output(v: Result<Value>) -> Response {
    use axum::response::IntoResponse;
    match v {
        Ok(data) => Json(data).into_response(),
        Err(Failure(code)) => market::fail(
            match code {
                "SCOPE_DENIED" | "MODE_NOT_ALLOWED" => 403,
                "NOT_FOUND" => 404,
                "STORAGE_UNAVAILABLE" | "ISOLATED_RUNTIME_UNAVAILABLE" => 503,
                "QUOTA_EXCEEDED" => 429,
                "INVALID_TRANSITION"
                | "STALE_REVISION"
                | "INSUFFICIENT_FUNDS"
                | "CONFLICT"
                | "IDEMPOTENCY_CONFLICT"
                | "PAPER_BLOCKED"
                | "CHECKPOINT_INTEGRITY"
                | "LEDGER_MISMATCH" => 409,
                _ => 400,
            },
            code,
        ),
    }
}
pub async fn scope(s: &App, who: Option<&agent_api::Identity>) -> Result<String> {
    if let Some(id) = who {
        let (rights, w) = s.db.paper_access(&id.client).await?;
        if rights == 0 || w.is_empty() {
            return Err(Failure("SCOPE_DENIED"));
        }
        return Ok(w);
    }
    Ok(String::new())
}
async fn view(s: &App, r: &Record, watches: &[storage::Watch]) -> Value {
    let mut result = r.view();
    if r.kind == "runs" && r.body["status"] != "STOPPED" {
        let config = &r.body["config"];
        let mut feeds = vec![];
        if let Some(markets) = r.body["model"]["markets"].as_object() {
            for (pair, m) in markets {
                let found = watches.iter().find(|row| {
                    config["venue"] == row.venue
                        && config["timeframe"] == row.timeframe
                        && m["symbol"] == row.symbol
                });
                let mut state = match found {
                    Some(w) => json!(s.tracking.state(&w.id).await),
                    None => json!({"status":"WATCH_REQUIRED","event_ms":null}),
                };
                state["pair"] = json!(pair);
                feeds.push(state);
            }
        }
        result["feeds"] = json!(feeds);
    }
    result
}

pub async fn read(
    State(s): State<App>,
    who: Who,
    path: MatchedPath,
    Path(params): Path<Params>,
    Query(query): Query<Params>,
) -> Response {
    output(read_page(&s, who, path, params, query).await)
}

async fn read_page(
    s: &App,
    who: Who,
    path: MatchedPath,
    params: Params,
    query: Params,
) -> Result<Value> {
    let scope = scope(s, who.as_deref()).await?;
    let parts: Vec<_> = path
        .as_str()
        .trim_start_matches("/api/v1/paper/")
        .split('/')
        .collect();
    let kind = parts[0];
    if let Some(order) = query.get("order_id") {
        if query.len() != 1 || parts.last() != Some(&"events") {
            return Err(Failure("INVALID_QUERY"));
        }
        let order = order
            .parse::<i64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or(Failure("INVALID_QUERY"))?;
        let r = s.db.paper_record(kind, &params["id"], &scope).await?;
        let items = s.db.paper_trace(&r.id, order).await?;
        return Ok(
            json!({"mode":"PAPER","run_id":r.id,"wallet":r.wallet,"items":items,"next":null}),
        );
    }
    if query
        .keys()
        .any(|k| !matches!(k.as_str(), "after" | "limit"))
    {
        return Err(Failure("INVALID_QUERY"));
    }
    let after = query.get("after").map(String::as_str).unwrap_or("");
    if kind == "wallets" {
        let mut items = vec![];
        for w in s.db.paper_wallets(&scope).await? {
            items.push(reports::summary(s, w).await?);
        }
        return Ok(json!({"items":items,"next":null}));
    }
    if kind == "catalog" {
        return Ok(
            json!({"datasets":reports::KINDS,"max_page":500,"fields":["seq","run_id","type","timestamp_ms","revision","payload"],"checks":["duplicates","gaps","ledger","chain","reference","wallet_reconciled","fifo"],"health":s.db.health().await}),
        );
    }
    let watches = if kind == "runs" && parts.len() <= 2 {
        s.db.watches().await?
    } else {
        vec![]
    };
    if let Some(id) = params.get("id") {
        let r = s.db.paper_record(kind, id, &scope).await?;
        if parts.len() == 2 {
            return Ok(view(s, &r, &watches).await);
        }
        let limit = query
            .get("limit")
            .map_or(Ok(100), |v| v.parse())
            .map_err(|_| Failure("INVALID_QUERY"))?;
        let cursor = if after.is_empty() {
            0
        } else {
            after.parse().map_err(|_| Failure("INVALID_QUERY"))?
        };
        if parts[2] == "export" {
            let mut report = reports::page(s, &r, "events", cursor, limit).await?;
            report["run"] = r.view();
            report["conventions"] = json!({"fees":r.body["config"]["currency"],"inventory":"FIFO","time":"UTC ms","execution":"OHLCV-1, next bar, no partial fills","ratios":"fraction"});
            return Ok(report);
        }
        return reports::page(s, &r, parts[2], cursor, limit).await;
    }
    let mut rows = s.db.paper_list(kind, &scope, after, false).await?;
    let next = (rows.len() > 50).then(|| rows[49].id.clone());
    rows.truncate(50);
    let mut items = vec![];
    for row in rows {
        items.push(view(s, &row, &watches).await);
    }
    Ok(json!({"items":items,"next":next}))
}
pub async fn write(
    State(s): State<App>,
    who: Who,
    method: Method,
    path: MatchedPath,
    Path(params): Path<Params>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    output(dispatch(s, who, method, path, params, headers, body).await)
}
async fn dispatch(
    s: App,
    who: Who,
    method: Method,
    path: MatchedPath,
    params: Params,
    headers: HeaderMap,
    body: Value,
) -> Result<Value> {
    let scope = scope(&s, who.as_deref()).await?;
    let id = params.get("id").map(String::as_str).unwrap_or("");
    let action = if method == Method::PATCH {
        "plans"
    } else {
        path.as_str().rsplit('/').next().unwrap()
    };
    if body.get("mode").is_some_and(|m| m != "PAPER") {
        return Err(Failure("MODE_NOT_ALLOWED"));
    }
    if action == "query" {
        return reports::query(&s, &body, &scope).await;
    }
    if action == "preflight" {
        let w = wallet(&s, string(&body, "wallet")?, &scope).await?;
        let (snap, frame, feed) = validate(&s, &body["config"], &w).await?;
        if w.halted || snap.plan.risk.capital > w.free {
            return Err(Failure("PAPER_BLOCKED"));
        }
        return Ok(
            json!({"ready":true,"feed_ms":feed,"cursor_ms":frame.time,"snapshot":snap.summary(),"warnings":backtests::preflight::WARNINGS}),
        );
    }
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|k| Uuid::parse_str(k).ok())
        .ok_or(Failure("INVALID_KEY"))?;
    let mut q = Request {
        actor: who.as_ref().map_or("operator", |w| &w.client).into(),
        fingerprint: who.as_ref().map(|w| w.fingerprint),
        time: now(),
        action: action.into(),
        key: key.to_string(),
        digest: digest(&json!([method.as_str(), path.as_str(), id, body])),
    };
    if let Some(v) = s.db.paper_cached(&q).await? {
        return Ok(v);
    }
    let c = commands::apply(&s, action, id, &body, &scope, &q).await?;
    q.time = now();
    s.db.paper_commit(&q, c).await
}
