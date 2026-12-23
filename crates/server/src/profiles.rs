use super::*;
use crate::market::{Agent, fail, unavailable};
use axum::{
    extract::{Path, Query},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use indicators::Config;
use serde::Deserialize;
use storage::{ProfileChange, STANDARD, valid_profile_id};
use tokio::time::{Duration, sleep};

pub fn commands() -> Router<App> {
    Router::new()
        .route("/api/v1/indicators/profiles", get(list))
        .route(
            "/api/v1/indicators/profiles/{id}",
            get(current).patch(update),
        )
}
fn requested(value: Option<String>) -> Result<String, Response> {
    let id = value.unwrap_or_else(|| STANDARD.into());
    if valid_profile_id(&id) {
        Ok(id)
    } else {
        Err(fail(400, "INVALID_PROFILE"))
    }
}
async fn load(s: &App, id: &str) -> Result<Config, Response> {
    match s.db.indicator_config(id).await {
        Ok(Some(config)) => Ok(config),
        Ok(None) => Err(fail(404, "UNKNOWN_PROFILE")),
        Err(_) => Err(unavailable()),
    }
}
async fn list(State(s): State<App>) -> Response {
    match s.db.indicator_profiles().await {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(_) => unavailable(),
    }
}
async fn current(State(s): State<App>, Path(id): Path<String>) -> Response {
    if !valid_profile_id(&id) {
        return fail(400, "INVALID_PROFILE");
    }
    match load(&s, &id).await {
        Ok(config) => Json(config).into_response(),
        Err(response) => response,
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogQuery {
    profile: Option<String>,
}
pub async fn catalog(State(s): State<App>, Query(q): Query<CatalogQuery>) -> Response {
    let id = match requested(q.profile) {
        Ok(id) => id,
        Err(response) => return response,
    };
    match load(&s, &id).await {
        Ok(config) => {
            let mut body = config.catalog();
            body["profile_id"] = json!(id);
            Json(body).into_response()
        }
        Err(response) => response,
    }
}
async fn update(
    State(s): State<App>,
    Path(profile): Path<String>,
    headers: HeaderMap,
    Json(q): Json<Config>,
) -> Response {
    if !valid_profile_id(&profile) {
        return fail(400, "INVALID_PROFILE");
    }
    let Some(id) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
    else {
        return fail(400, "IDEMPOTENCY_KEY_REQUIRED");
    };
    match s
        .db
        .configure_indicators(&id.to_string(), &profile, q, now())
        .await
    {
        Ok(ProfileChange::Applied(config)) => {
            s.rebuild.notify_one();
            Json(config).into_response()
        }
        Ok(ProfileChange::Conflict) => fail(409, "IDEMPOTENCY_CONFLICT"),
        Ok(ProfileChange::Stale) => fail(409, "STALE_REVISION"),
        Ok(ProfileChange::Invalid) => fail(400, "INVALID_PROFILE"),
        Err(_) => unavailable(),
    }
}
pub async fn rebuild(
    db: Storage,
    signal: Arc<tokio::sync::Notify>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    // Resume interrupted work at startup. Release the writer between instruments.
    loop {
        let result = tokio::select! {
            _ = wait_stop(&mut stop) => break,
            result = db.refresh_indicator_tail() => result,
        };
        let wait = match result {
            Ok(true) => Duration::from_millis(50),
            Ok(false) => {
                tokio::select! {
                    _ = wait_stop(&mut stop) => break,
                    _ = signal.notified() => {}
                }
                continue;
            }
            Err(_) => {
                tracing::warn!("indicator refresh postponed");
                Duration::from_secs(5)
            }
        };
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            _ = sleep(wait) => {}
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Series {
    venue: String,
    symbol: String,
    timeframe: String,
    profile: Option<String>,
}
pub async fn status(State(s): State<App>, agent: Agent, Query(q): Query<Series>) -> Response {
    let Some(step) = domain::interval_ms(&q.timeframe) else {
        return fail(400, "INVALID_TIMEFRAME");
    };
    let profile_name = match requested(q.profile) {
        Ok(profile) => profile,
        Err(response) => return response,
    };
    let w = domain::Window {
        venue: q.venue,
        symbol: q.symbol,
        timeframe: q.timeframe,
        from_ms: 0,
        to_ms: step,
    };
    if !s.registry.known(&w.venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    let Ok((state, _)) = s.db.venue_status(&w.venue).await else {
        return unavailable();
    };
    if agent.is_some() && state != "ENABLED" {
        return fail(403, "VENUE_DISABLED");
    }
    if !s.registry.supports_interval(&w.venue, &w.timeframe) {
        return fail(400, "UNSUPPORTED_INTERVAL");
    }
    if let Err(response) = load(&s, &profile_name).await {
        return response;
    }
    let id = match s.db.instrument(&w, agent.is_some()).await {
        Ok(Some((id, _))) => id,
        Ok(None) => return fail(404, "INSTRUMENT_UNAVAILABLE"),
        Err(_) => return unavailable(),
    };
    let Ok((profile, point, pending)) = s.db.indicator_tail(id, &w.timeframe, &profile_name).await
    else {
        return unavailable();
    };
    let Ok(cursor) = s.db.watch_cursor(&w).await else {
        return unavailable();
    };
    let timestamp = now();
    let latest = point
        .as_ref()
        .and_then(|p| p["open_ms"].as_i64())
        .map(|open| open + step - 1);
    let age = latest.map(|close| timestamp - close);
    let status = if pending {
        "REBUILDING"
    } else if point.is_none() {
        "UNAVAILABLE"
    } else if state != "ENABLED" || age.is_some_and(|age| age > step + 10000) {
        "STALE"
    } else {
        point
            .as_ref()
            .and_then(|p| p["status"].as_str())
            .unwrap_or("ERROR")
    };
    Json(json!({"venue":w.venue,"symbol":w.symbol,"timeframe":w.timeframe,"profile_id":profile_name,"profile":profile,"warmup":profile.warmup(),"environment":"public","market":"spot","algorithm_version":indicators::VERSION,"timestamp_ms":timestamp,"latest_close_ms":latest,"age_ms":age,"watched":cursor.is_some(),"status":status,"latest":point})).into_response()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn rebuild_stops_when_shutdown_requested() {
        let dir = tempfile::tempdir().unwrap();
        let db = Storage::open(dir.path()).await.unwrap();
        let signal = Arc::new(tokio::sync::Notify::new());
        let (stop, rx) = tokio::sync::watch::channel(false);
        let handle = tokio::spawn(rebuild(db, signal, rx));
        stop.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("rebuild stopped")
            .unwrap();
    }
}
