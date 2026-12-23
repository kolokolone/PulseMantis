use super::*;
use crate::market::{Agent, fail, unavailable};
use axum::{
    extract::Path,
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::patch,
};
use serde::Deserialize;
use storage::Decision;

pub fn read_router() -> Router<App> {
    Router::new()
        .route(agent_api::VENUE, get(detail))
        .route(agent_api::VENUE_HEALTH, get(health))
}
pub fn router() -> Router<App> {
    read_router().route("/api/v1/exchanges/{venue}/preferences", patch(save))
}
pub async fn summary(s: &App, venue: &str) -> anyhow::Result<Value> {
    let (state, last) = s.db.venue_status(venue).await?;
    let snapshot = s.db.snapshot(venue).await?;
    let clock = s.db.clock_reading(venue).await?;
    let interval = s.db.stream_interval(venue).await?;
    let retry = s.db.cooldown(venue).await?;
    let timestamp = now();
    let diagnostic = if state != "ENABLED" {
        "DISABLED"
    } else if retry > timestamp {
        "RATE_LIMITED"
    } else if last.as_ref().is_some_and(|c| c.status == "ERROR") {
        "ERROR"
    } else if last.as_ref().is_some_and(|c| c.status == "RUNNING") {
        "SYNCING"
    } else if last
        .as_ref()
        .is_some_and(|c| c.action == "REFRESH" && c.status == "DONE")
    {
        "SYNCED"
    } else {
        "UNVERIFIED"
    };
    Ok(
        json!({"state":state,"last":last,"snapshot":snapshot,"clock":clock,"stream_interval":interval,"diagnostic":diagnostic,"timestamp_ms":timestamp,"retry_ms":(retry>timestamp).then_some(retry)}),
    )
}
async fn detail(State(s): State<App>, agent: Agent, Path(venue): Path<String>) -> Response {
    if !s.registry.known(&venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    if agent.is_some() {
        let Ok((state, _)) = s.db.venue_status(&venue).await else {
            return unavailable();
        };
        if state != "ENABLED" {
            return fail(403, "VENUE_DISABLED");
        }
    }
    let Ok(mut body) = summary(&s, &venue).await else {
        return unavailable();
    };
    if agent.is_some()
        && let Some(object) = body.as_object_mut()
    {
        object.remove("last");
        object.remove("stream_interval");
    }
    let descriptor = s
        .registry
        .catalog()
        .into_iter()
        .find(|d| d.venue_id.0 == venue);
    body["descriptor"] = json!(descriptor);
    Json(body).into_response()
}
async fn health(State(s): State<App>, agent: Agent, Path(venue): Path<String>) -> Response {
    if !s.registry.known(&venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    if agent.is_some() {
        let Ok((state, _)) = s.db.venue_status(&venue).await else {
            return unavailable();
        };
        if state != "ENABLED" {
            return fail(403, "VENUE_DISABLED");
        }
    }
    let Ok(mut body) = summary(&s, &venue).await else {
        return unavailable();
    };
    if agent.is_some() {
        if let Some(object) = body.as_object_mut() {
            object.remove("last");
            object.remove("stream_interval");
        }
        let descriptor = s
            .registry
            .catalog()
            .into_iter()
            .find(|d| d.venue_id.0 == venue);
        body["descriptor"] = json!(descriptor);
    }
    let Ok(rows) = s.db.watches().await else {
        return unavailable();
    };
    let mut streams = vec![];
    for row in rows.into_iter().filter(|w| w.venue == venue) {
        let state = s.tracking.state(&row.id).await;
        streams.push(json!({"symbol":row.symbol,"timeframe":row.timeframe,"feed":state}))
    }
    body["streams"] = json!(streams);
    body["venue_id"] = json!(venue);
    Json(body).into_response()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preference {
    stream_interval: String,
}
async fn save(
    State(s): State<App>,
    Path(venue): Path<String>,
    headers: HeaderMap,
    Json(q): Json<Preference>,
) -> Response {
    let Some(key) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return fail(400, "IDEMPOTENCY_KEY_REQUIRED");
    };
    if !s.registry.known(&venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    if !s.registry.supports_interval(&venue, &q.stream_interval)
        || s.registry.public_market(&venue).is_err()
    {
        return fail(400, "UNSUPPORTED_INTERVAL");
    }
    match s
        .db
        .set_stream_interval(&venue, &q.stream_interval, &key.to_string(), now())
        .await
    {
        Ok(Decision::Accepted | Decision::Repeated) => {
            Json(json!({"venue":venue,"stream_interval":q.stream_interval})).into_response()
        }
        Ok(Decision::Disabled) => fail(409, "VENUE_DISABLED"),
        Ok(Decision::Conflict) => fail(409, "IDEMPOTENCY_CONFLICT"),
        _ => unavailable(),
    }
}

pub async fn measure_clock(
    db: &Storage,
    venue: &str,
    registry: &exchanges::ExchangeRegistry,
) -> exchanges::Result<()> {
    let Ok(provider) = registry.public_history(venue) else {
        return Ok(());
    };
    let start = now();
    let timer = Instant::now();
    let server = provider.server_time_ms().await?;
    let elapsed = timer.elapsed().as_millis() as i64;
    let end = now();
    if server <= 0 || (end - start).abs_diff(elapsed) > 1000 {
        return Err(exchanges::Error::InvalidResponse);
    }
    let offset = server - (start + elapsed / 2);
    db.save_clock(
        venue,
        storage::ClockReading {
            offset_ms: offset,
            roundtrip_ms: elapsed,
            measured_ms: end,
        },
    )
    .await
    .map_err(|_| exchanges::Error::Unavailable)
}
