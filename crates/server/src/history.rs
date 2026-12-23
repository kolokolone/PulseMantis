use super::*;
use crate::market::{Agent, fail, unavailable};
use axum::{
    extract::{Path, Query},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use domain::Window;
use storage::Decision;

pub fn read_router() -> Router<App> {
    Router::new()
        .route(agent_api::INDICATORS, get(points))
        .route(agent_api::CATALOG, get(profiles::catalog))
        .route(agent_api::STATUS, get(profiles::status))
        .route(agent_api::CANDLES, get(candles))
        .route(agent_api::COVERAGE, get(coverage))
}
pub fn commands() -> Router<App> {
    Router::new()
        .route("/api/v1/data/catalog", get(inventory))
        .route("/api/v1/data/imports", post(start))
        .merge(profiles::commands())
        .route("/api/v1/jobs/{id}/cancel", post(cancel))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    venue: String,
    symbol: String,
}
async fn inventory(State(s): State<App>, Query(q): Query<Source>) -> Response {
    if !s.registry.known(&q.venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    let w = Window {
        venue: q.venue,
        symbol: q.symbol,
        timeframe: String::new(),
        from_ms: 0,
        to_ms: 0,
    };
    let id = match s.db.instrument(&w, false).await {
        Ok(Some((id, _))) => id,
        Ok(None) => return fail(404, "INSTRUMENT_UNAVAILABLE"),
        Err(_) => return unavailable(),
    };
    let Ok(rows) = s.db.inventory(id).await else {
        return unavailable();
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(step) = domain::interval_ms(&row.timeframe) else {
            return unavailable();
        };
        let mut item = json!(row);
        item["to_ms"] = json!(row.last_ms + step);
        item["missing"] = json!((row.last_ms - row.first_ms) / step + 1 - row.rows_count);
        items.push(item);
    }
    Json(json!({"venue":w.venue,"symbol":w.symbol,"environment":"public","market":"spot","items":items})).into_response()
}
async fn start(State(s): State<App>, headers: HeaderMap, Json(w): Json<Window>) -> Response {
    let Some(id) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
    else {
        return fail(400, "IDEMPOTENCY_KEY_REQUIRED");
    };
    let id = id.to_string();
    let Some(step) = w.step(now(), market_data::MAX_BARS) else {
        return fail(400, "INVALID_WINDOW");
    };
    if !s.registry.known(&w.venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    if !s.registry.supports_interval(&w.venue, &w.timeframe)
        || s.registry.public_history(&w.venue).is_err()
    {
        return fail(400, "HISTORY_UNAVAILABLE");
    }
    match s.db.instrument(&w, true).await {
        Err(_) => return unavailable(),
        Ok(None) => return fail(404, "INSTRUMENT_UNAVAILABLE"),
        Ok(Some(_)) => {}
    }
    match s
        .db
        .start_import(&id, &w, now(), (w.to_ms - w.from_ms) / step)
        .await
    {
        Ok(Decision::Accepted) => {
            let handle = market_data::launch(s.db.clone(), s.registry.clone(), id.clone(), w);
            let mut imports = s.imports.lock().await;
            imports.retain(|handle| !handle.is_finished());
            imports.push(handle);
        }
        Ok(Decision::Repeated) => {}
        Ok(Decision::PaperActive) => return fail(409, "PAPER_ACTIVE"),
        Ok(Decision::Busy) => return fail(409, "SYNC_IN_PROGRESS"),
        Ok(Decision::Conflict) => return fail(409, "IDEMPOTENCY_CONFLICT"),
        Ok(Decision::Disabled) => return fail(409, "VENUE_DISABLED"),
        Ok(Decision::Cooldown(until)) => {
            let mut r = fail(429, "RATE_LIMITED");
            r.headers_mut()
                .insert("retry-after", ((until - now()).max(0) / 1000 + 1).into());
            return r;
        }
        Err(_) => return unavailable(),
    }
    job(&s, &id).await
}
pub async fn job(s: &App, id: &str) -> Response {
    match s.db.import(id).await {
        Ok(Some(j)) => {
            let code = if matches!(j.status.as_str(), "RUNNING" | "CANCELLING") {
                StatusCode::ACCEPTED
            } else {
                StatusCode::OK
            };
            (code, Json(j)).into_response()
        }
        Ok(None) => fail(404, "JOB_NOT_FOUND"),
        Err(_) => unavailable(),
    }
}
async fn cancel(State(s): State<App>, Path(id): Path<String>) -> Response {
    if s.db.cancel_import(&id).await.is_err() {
        return unavailable();
    }
    job(&s, &id).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SeriesQuery {
    venue: String,
    symbol: String,
    timeframe: String,
    from_ms: i64,
    to_ms: i64,
    profile: Option<String>,
}
impl SeriesQuery {
    fn parts(self) -> (Window, Option<String>) {
        (
            Window {
                venue: self.venue,
                symbol: self.symbol,
                timeframe: self.timeframe,
                from_ms: self.from_ms,
                to_ms: self.to_ms,
            },
            self.profile,
        )
    }
}
enum View {
    Bars,
    Coverage,
    Points,
}
async fn points(State(s): State<App>, agent: Agent, Query(q): Query<SeriesQuery>) -> Response {
    let (w, profile) = q.parts();
    read(s, w, agent.is_some(), View::Points, profile).await
}
async fn candles(State(s): State<App>, agent: Agent, Query(q): Query<SeriesQuery>) -> Response {
    let (w, profile) = q.parts();
    read(s, w, agent.is_some(), View::Bars, profile).await
}
async fn coverage(State(s): State<App>, agent: Agent, Query(q): Query<SeriesQuery>) -> Response {
    let (w, _) = q.parts();
    read(s, w, agent.is_some(), View::Coverage, None).await
}
async fn read(s: App, w: Window, agent: bool, view: View, profile: Option<String>) -> Response {
    let with_bars = !matches!(view, View::Coverage);
    let timestamp = now();
    let Some(step) = w.step(
        timestamp,
        if with_bars {
            500
        } else {
            market_data::MAX_BARS
        },
    ) else {
        return fail(400, "INVALID_WINDOW");
    };
    if !s.registry.known(&w.venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    let Ok((state, _)) = s.db.venue_status(&w.venue).await else {
        return unavailable();
    };
    if agent && state != "ENABLED" {
        return fail(403, "VENUE_DISABLED");
    }
    if !s.registry.supports_interval(&w.venue, &w.timeframe) {
        return fail(400, "UNSUPPORTED_INTERVAL");
    }
    let id = match s.db.instrument(&w, agent).await {
        Ok(Some((id, _))) => id,
        Ok(None) => return fail(404, "INSTRUMENT_UNAVAILABLE"),
        Err(_) => return unavailable(),
    };
    let indicators_view = matches!(view, View::Points) || (matches!(view, View::Bars) && !agent);
    let profile_id = if indicators_view {
        let id = profile.unwrap_or_else(|| storage::STANDARD.into());
        if !storage::valid_profile_id(&id) {
            return fail(400, "INVALID_PROFILE");
        }
        match s.db.indicator_config(&id).await {
            Ok(Some(_)) => Some(id),
            Ok(None) => return fail(404, "UNKNOWN_PROFILE"),
            Err(_) => return unavailable(),
        }
    } else {
        None
    };
    let (mut coverage, bars, points, profile_config) = match view {
        View::Coverage => {
            let Ok(report) = s.db.coverage(id, &w, step).await else {
                return unavailable();
            };
            (report, None, None, None)
        }
        View::Bars if agent => {
            let Ok(bars) = s.db.raw_bars(id, &w).await else {
                return unavailable();
            };
            let times: Vec<i64> = bars.iter().map(|b| b.open_ms).collect();
            let Ok(report) = storage::Coverage::from_times(&w, step, &times) else {
                return unavailable();
            };
            (report, Some(bars), None, None)
        }
        View::Bars | View::Points => {
            let profile = profile_id.as_deref().unwrap_or(storage::STANDARD);
            let Ok((bars, points, config)) = s.db.configured_series(id, &w, profile).await else {
                return unavailable();
            };
            let times: Vec<i64> = bars.iter().map(|b| b.open_ms).collect();
            let Ok(report) = storage::Coverage::from_times(&w, step, &times) else {
                return unavailable();
            };
            if matches!(view, View::Bars) {
                (report, Some(bars), Some(points), Some(config))
            } else {
                (report, None, Some(points), Some(config))
            }
        }
    };
    let gap_count = coverage.gaps.len();
    coverage.gaps.truncate(500);
    let age = coverage.latest_close_ms.map(|t| timestamp - t);
    let freshness = match age {
        None => "UNAVAILABLE",
        Some(a) if state != "ENABLED" || a > step + 10000 => "STALE",
        _ => "FRESH",
    };
    let mut body = json!({"window":w,"state":state,"environment":"public","market":"spot","step_ms":step,"age_ms":age,"timestamp_ms":timestamp,"gap_count":gap_count,"coverage":coverage});
    body["freshness"] = json!(freshness);
    match view {
        View::Points => {
            if let Some(config) = profile_config {
                body["profile_id"] = json!(profile_id);
                body["profile"] = json!(config);
                body["warmup"] = json!(config.warmup());
            }
            body["items"] = json!(points);
            body["algorithm_version"] = json!(indicators::VERSION);
        }
        View::Bars => {
            body["items"] = json!(bars);
            if !agent && let Some(config) = profile_config {
                body["profile_id"] = json!(profile_id);
                body["profile"] = json!(config);
                body["indicators"] = json!(points);
            }
        }
        View::Coverage => body["items"] = Value::Null,
    }
    Json(body).into_response()
}
