mod contract;
mod preflight;
mod task;
use super::*;
use axum::{
    Extension,
    extract::{MatchedPath, Path, Query},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
pub use contract::{allowed, extend, known, router};
use std::collections::HashMap;
use storage::backtests::{Action, Command, Failure};

const PREFLIGHT: &str = "/api/v1/backtests/preflight";
const COMPARE: &str = "/api/v1/backtests/compare";
const PLANS: &str = "/api/v1/plans";
const PLAN: &str = "/api/v1/plans/{id}";
const START: &str = "/api/v1/plans/{id}/runs";
const RUNS: &str = "/api/v1/runs";
const RUN: &str = "/api/v1/runs/{id}";
const CONTROL: &str = "/api/v1/runs/{id}/commands";
const REPLAY: &str = "/api/v1/runs/{id}/replay";
type Identity = Option<Extension<agent_api::Identity>>;
type Params = HashMap<String, String>;
enum Error {
    Code(&'static str),
    Gap(Value),
}
type Result<T> = std::result::Result<T, Error>;
impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        Self::Code(match f {
            Failure::Missing => "NOT_FOUND",
            Failure::Storage => "STORAGE_UNAVAILABLE",
            Failure::Busy => "QUOTA_EXCEEDED",
            Failure::Transition => "INVALID_TRANSITION",
            Failure::InvalidInstrument => "INVALID_INSTRUMENT",
            Failure::Stale => "STALE_REVISION",
            Failure::Conflict => "IDEMPOTENCY_CONFLICT",
            Failure::Disabled => "VENUE_DISABLED",
        })
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let code=match self{
            Self::Gap(details)=>return (StatusCode::BAD_REQUEST,Json(json!({"code":"DATA_GAP","message":"Historique incomplet","details":details,"request_id":Uuid::new_v4(),"retryable":false}))).into_response(),
            Self::Code(code)=>code
        };
        let status = match code {
            "NOT_FOUND" | "VERSION_UNAVAILABLE" => 404,
            "SCOPE_DENIED" | "MODE_NOT_ALLOWED" | "VENUE_DISABLED" => 403,
            "QUOTA_EXCEEDED" => 429,
            "ISOLATED_RUNTIME_UNAVAILABLE" | "STORAGE_UNAVAILABLE" => 503,
            "INVALID_TRANSITION"
            | "STALE_REVISION"
            | "IDEMPOTENCY_CONFLICT"
            | "SOURCE_INTEGRITY"
            | "SNAPSHOT_INTEGRITY"
            | "INCOMPATIBLE_VERSION"
            | "NOT_COMPLETED" => 409,
            _ => 400,
        };
        market::fail(status, code)
    }
}
fn actor(who: &Identity) -> &str {
    who.as_ref().map_or("operator", |i| i.client.as_str())
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or(Error::Code("INVALID_REQUEST"))
}

async fn read(
    State(s): State<App>,
    who: Identity,
    path: MatchedPath,
    Path(params): Path<Params>,
    Query(query): Query<Params>,
) -> Result<Json<Value>> {
    let route = path.as_str();
    let id = params.get("id").map(String::as_str);
    let plans = matches!(route, PLANS | PLAN);
    if query.keys().any(|k| k != "after" && k != "limit") {
        return Err(Error::Code("INVALID_REQUEST"));
    }
    let after = query.get("after").map(String::as_str).unwrap_or_default();
    let row = s.db.backtests(actor(&who), plans, id, after).await?;
    if plans || matches!(route, RUN | RUNS) {
        return Ok(Json(row));
    }
    let id = id.ok_or(Error::Code("NOT_FOUND"))?;
    let kind = route.rsplit('/').next().unwrap_or_default();
    let snapshot = || async {
        let hash = string(&row, "snapshot_hash")?;
        let data = s.db.frozen(hash).await?;
        if engine::hash(&data) != hash {
            return Err(Error::Code("SNAPSHOT_INTEGRITY"));
        }
        Ok(data)
    };
    if kind == "snapshot" {
        return Ok(Json(snapshot().await?));
    }
    if row["status"] != "COMPLETED" {
        return Err(Error::Code("NOT_COMPLETED"));
    }
    if kind == "metrics" {
        return Ok(Json(row["metrics"].clone()));
    }
    if kind == "export" {
        let events = s.db.timeline(id, "events", 0, 40001).await?;
        let result = json!({"metrics":row["metrics"],"events":events});
        if engine::hash(&result) != row["result_hash"] {
            return Err(Error::Code("RESULT_INTEGRITY"));
        }
        return Ok(Json(
            json!({"schema_version":1,"run":row,"snapshot":snapshot().await?,"result":result,"warnings":preflight::WARNINGS,"units":{"time":"UTC ms","ratios":"fraction","costs":"bps","money":row["metrics"]["currency"]}}),
        ));
    }
    let cursor = if after.is_empty() {
        0
    } else {
        after
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or(Error::Code("INVALID_CURSOR"))?
    };
    let limit = query
        .get("limit")
        .map_or(Some(100), |v| v.parse::<i64>().ok())
        .filter(|v| (1..=500).contains(v))
        .ok_or(Error::Code("INVALID_LIMIT"))?;
    let mut items = s.db.timeline(id, kind, cursor, limit + 1).await?;
    let next = if items.len() > limit as usize {
        items.pop();
        items.last().map(|v| v["seq"].clone())
    } else {
        None
    };
    Ok(Json(json!({"run_id":id,"items":items,"next":next})))
}

async fn compare(db: &Storage, actor: &str, body: &Value) -> Result<Value> {
    let ids = body["run_ids"]
        .as_array()
        .filter(|ids| (2..=8).contains(&ids.len()))
        .ok_or(Error::Code("INVALID_REQUEST"))?;
    let mut runs = vec![];
    for id in ids {
        let run = db
            .backtests(
                actor,
                false,
                Some(id.as_str().ok_or(Error::Code("INVALID_REQUEST"))?),
                "",
            )
            .await?;
        if run["status"] != "COMPLETED" {
            return Err(Error::Code("NOT_COMPLETED"));
        }
        runs.push(run)
    }
    let mut differences = vec![];
    for field in [
        "dataset_hash",
        "connector",
        "engine",
        "model",
        "sdk",
        "runtime",
        "indicator_version",
        "dependencies",
        "profiles",
        "history",
        "source_hash",
        "version_hash",
        "plan/venue",
        "plan/from_ms",
        "plan/to_ms",
        "plan/timeframe",
        "plan/currency",
        "plan/seed",
        "plan/parameters",
        "plan/benchmark",
        "plan/warmup",
        "plan/risk",
    ] {
        let key = format!("/snapshot/{field}");
        if runs
            .iter()
            .skip(1)
            .any(|r| r.pointer(&key) != runs[0].pointer(&key))
        {
            differences.push(field)
        }
    }
    let comparable = differences
        .iter()
        .all(|d| matches!(*d, "source_hash" | "version_hash" | "plan/parameters"));
    Ok(json!({"runs":runs,"differences":differences,"comparable":comparable}))
}
async fn verify(s: &App, who: &Identity, path: &str, method: &Method) -> Result<()> {
    if let Some(Extension(identity)) = who {
        let active =
            s.db.identify(&identity.fingerprint, now())
                .await
                .map_err(|_| Error::Code("STORAGE_UNAVAILABLE"))?;
        if !matches!(active,Some((client,_,_,_,_,rights)) if client==identity.client && allowed(rights,path,method.as_str()))
        {
            return Err(Error::Code("SCOPE_DENIED"));
        }
    }
    Ok(())
}

async fn write(
    State(s): State<App>,
    who: Identity,
    method: Method,
    path: MatchedPath,
    Path(params): Path<Params>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Result<Response> {
    let actor = actor(&who);
    let route = path.as_str();
    let id = params.get("id").map(String::as_str).unwrap_or_default();
    if body.get("mode").is_some_and(|m| m != "BACKTEST") {
        return Err(Error::Code("MODE_NOT_ALLOWED"));
    }
    if route == COMPARE {
        if body.as_object().map(|m| m.len()) != Some(1) {
            return Err(Error::Code("INVALID_REQUEST"));
        }
        return Ok(Json(compare(&s.db, actor, &body).await?).into_response());
    }
    let before = Instant::now();
    if route == PREFLIGHT {
        s.db.backtest_capacity(actor).await?;
        let snap = preflight::capture(&s, body).await?;
        return Ok(Json(json!({"ready":true,"snapshot":snap.summary(),"snapshot_hash":engine::hash(&json!(snap)),"warnings":preflight::WARNINGS,"preflight_us":before.elapsed().as_micros()})).into_response());
    }
    let key = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .ok_or(Error::Code("INVALID_KEY"))?;
    let c = Command {
        actor: actor.into(),
        operation: format!("{method} {route}"),
        key: key.to_string(),
        digest: engine::hash(&json!([id, body])),
        now: now(),
    };
    let status = if matches!(route, START | REPLAY) {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    if let Some(value) = s.db.repeated(&c).await? {
        return Ok((status, Json(value)).into_response());
    }
    let result = match route {
        PLANS | PLAN => {
            let existing = if route == PLAN {
                let rev = body
                    .as_object_mut()
                    .and_then(|m| m.remove("expected_revision"))
                    .and_then(|v| v.as_i64())
                    .ok_or(Error::Code("INVALID_REQUEST"))?;
                Some((id, rev))
            } else {
                None
            };
            let expected = body
                .as_object_mut()
                .and_then(|m| m.remove("expected_snapshot_hash"));
            let snap = preflight::capture(&s, body).await?;
            let snapshot = json!(snap);
            let hash = engine::hash(&snapshot);
            if expected.is_some_and(|v| v != hash) {
                return Err(Error::Code("STALE_REVISION"));
            }
            verify(&s, &who, route, &method).await?;
            s.db.backtest_command(
                &c,
                Action::Save {
                    existing,
                    hash: &hash,
                    snapshot: &snapshot,
                    summary: &snap.summary(),
                },
            )
            .await?
            .0
        }
        START | REPLAY => {
            if body.as_object().map(|m| m.len()) != Some(1) {
                return Err(Error::Code("INVALID_REQUEST"));
            }
            let row = s.db.backtests(actor, route == START, Some(id), "").await?;
            let hash = string(&body, "snapshot_hash")?;
            if row["snapshot_hash"] != hash {
                return Err(Error::Code("STALE_REVISION"));
            }
            s.db.backtest_capacity(actor).await?;
            let (snapshot, source) = preflight::restore(&s, hash).await?;
            let read_us = before.elapsed().as_micros();
            strategies::session::probe().await.map_err(Error::Code)?;
            verify(&s, &who, route, &method).await?;
            let plan_id = if route == START {
                id
            } else {
                string(&row, "plan_id")?
            };
            let (result, launch) =
                s.db.backtest_command(
                    &c,
                    Action::Launch {
                        plan_id,
                        hash,
                        replay: (route == REPLAY).then_some(id),
                    },
                )
                .await?;
            if launch {
                task::launch(
                    &s,
                    string(&result, "id")?.into(),
                    snapshot,
                    source,
                    read_us,
                    row["result_hash"].clone(),
                )
                .await;
            }
            result
        }
        CONTROL => {
            if body.as_object().map(|m| m.len()) != Some(1) {
                return Err(Error::Code("INVALID_REQUEST"));
            }
            verify(&s, &who, route, &method).await?;
            s.db.backtest_command(
                &c,
                Action::Control {
                    id,
                    action: string(&body, "action")?,
                },
            )
            .await?
            .0
        }
        _ => return Err(Error::Code("INVALID_REQUEST")),
    };
    if who.is_none()
        && s.db
            .audit(storage::Event {
                timestamp_ms: now(),
                request_id: Uuid::new_v4().to_string(),
                actor: Some(actor.into()),
                operation: format!("{method} {}", route.replace("{id}", id)),
                status: status.as_u16().into(),
                reason: None,
                correlation: Some(c.key),
            })
            .await
            .is_err()
    {
        tracing::warn!("backtest operator audit unavailable")
    }
    Ok((status, Json(result)).into_response())
}
