use super::*;
use axum::{
    extract::{DefaultBodyLimit, Path, Query},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use storage::Decision;

pub(super) type Agent = Option<axum::Extension<agent_api::Access>>;
pub fn read_router() -> Router<App> {
    Router::new()
        .merge(history::read_router())
        .route(agent_api::VENUES, get(venues))
        .route(agent_api::INSTRUMENTS, get(instruments))
}
pub fn router() -> Router<App> {
    read_router()
        .merge(history::commands())
        .merge(watches::router())
        .merge(venues::router())
        .route("/api/v1/exchanges/{venue}/commands", post(command))
        .route("/api/v1/jobs/{id}", get(job))
        .layer(DefaultBodyLimit::max(1024))
}
pub(super) fn fail(status: u16, code: &str) -> Response {
    security::error(status, code, &Uuid::new_v4().to_string())
}
pub(super) fn unavailable() -> Response {
    fail(503, "STORAGE_UNAVAILABLE")
}

async fn venues(State(s): State<App>, agent: Agent) -> Response {
    let mut list = Vec::new();
    for d in s.registry.catalog() {
        let venue = &d.venue_id.0;
        if agent.is_none() {
            let Ok(mut body) = venues::summary(&s, venue).await else {
                return unavailable();
            };
            body["descriptor"] = json!(d);
            list.push(body);
            continue;
        }
        let Ok((state, _)) = s.db.venue_status(venue).await else {
            return unavailable();
        };
        let Ok(snapshot) = s.db.snapshot(venue).await else {
            return unavailable();
        };
        if state == "ENABLED" {
            list.push(json!({"descriptor":d,"state":state,"snapshot":snapshot}))
        }
    }
    Json(list).into_response()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    action: String,
}
async fn command(
    State(s): State<App>,
    Path(venue): Path<String>,
    headers: HeaderMap,
    Json(input): Json<Action>,
) -> Response {
    let Some(key) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return fail(400, "IDEMPOTENCY_KEY_REQUIRED");
    };
    let id = key.to_string();
    if !matches!(input.action.as_str(), "ENABLE" | "DISABLE" | "REFRESH") {
        return fail(400, "INVALID_ACTION");
    }
    let Ok(provider) = s.registry.public_catalog(&venue) else {
        return fail(404, "CATALOG_UNAVAILABLE");
    };
    let Ok(decision) = s.db.start_command(&venue, &id, &input.action, now()).await else {
        return unavailable();
    };
    match decision {
        Decision::Accepted if input.action == "REFRESH" => {
            tokio::spawn(sync(
                s.db.clone(),
                venue,
                id.clone(),
                provider,
                s.registry.clone(),
            ));
        }
        Decision::Accepted if input.action == "DISABLE" => watches::refresh(&s).await,
        Decision::Repeated | Decision::Accepted => {}
        Decision::Busy => return fail(409, "SYNC_IN_PROGRESS"),
        Decision::Disabled => return fail(409, "VENUE_DISABLED"),
        Decision::Conflict => return fail(409, "IDEMPOTENCY_CONFLICT"),
        Decision::Cooldown(until) => {
            let mut r = fail(429, "REFRESH_LIMIT");
            let seconds = (until - now()).max(0) / 1000 + 1;
            r.headers_mut().insert("retry-after", seconds.into());
            return r;
        }
    }
    job(State(s), Path(id)).await
}

async fn sync(
    db: Storage,
    venue: String,
    id: String,
    provider: Box<dyn exchanges::InstrumentCatalog>,
    registry: Arc<exchanges::ExchangeRegistry>,
) {
    let mut retry = 0;
    let response = match venues::measure_clock(&db, &venue, &registry).await {
        Ok(()) => provider.instruments().await,
        Err(e) => Err(e),
    };
    let error = match response {
        Ok(rows) => db
            .save_catalog(&venue, &rows, now())
            .await
            .err()
            .map(|_| "CATALOG_WRITE_FAILED"),
        Err(exchanges::Error::RateLimited(seconds)) => {
            retry = now().saturating_add(
                i64::try_from(seconds)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1000),
            );
            Some("RATE_LIMITED")
        }
        Err(exchanges::Error::InvalidResponse) => Some("INVALID_CATALOG"),
        Err(_) => Some("PROVIDER_UNAVAILABLE"),
    };
    if db.finish_command(&id, error, retry).await.is_err() {
        tracing::error!(%id,%venue,"failed to persist catalog job")
    }
}
async fn job(State(s): State<App>, Path(id): Path<String>) -> Response {
    match s.db.command(&id).await {
        Ok(Some(row)) => {
            let code = if row.status == "RUNNING" {
                StatusCode::ACCEPTED
            } else {
                StatusCode::OK
            };
            (code, Json(row)).into_response()
        }
        Ok(None) => history::job(&s, &id).await,
        Err(_) => unavailable(),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    venue: String,
    #[serde(default)]
    search: String,
    #[serde(default)]
    after: String,
    limit: Option<i64>,
    revision: Option<i64>,
}
async fn instruments(State(s): State<App>, agent: Agent, Query(q): Query<Search>) -> Response {
    let limit = q.limit.unwrap_or(100);
    if !(1..=500).contains(&limit)
        || q.search.len() > 80
        || q.after.len() > 100
        || (!q.after.is_empty() && q.revision.is_none())
    {
        return fail(400, "INVALID_PAGE");
    }
    let Ok((state, _)) = s.db.venue_status(&q.venue).await else {
        return unavailable();
    };
    if agent.is_some() && state != "ENABLED" {
        return fail(403, "VENUE_DISABLED");
    }
    let Ok(snapshot) = s.db.snapshot(&q.venue).await else {
        return unavailable();
    };
    let Some(snapshot) = snapshot else {
        return fail(404, "CATALOG_UNAVAILABLE");
    };
    if q.revision.is_some_and(|r| r != snapshot.synced_ms) {
        return fail(409, "STALE_REVISION");
    }
    let Ok(mut rows) =
        s.db.instruments(&q.venue, &q.search.to_uppercase(), &q.after, limit + 1)
            .await
    else {
        return unavailable();
    };
    match s.db.snapshot(&q.venue).await {
        Ok(Some(latest)) if latest.synced_ms == snapshot.synced_ms => {}
        Ok(_) => return fail(409, "STALE_REVISION"),
        Err(_) => return unavailable(),
    }
    let next = if rows.len() > limit as usize {
        rows.pop();
        rows.last().map(|r| &r.symbol)
    } else {
        None
    };
    Json(json!({"venue":q.venue,"environment":"public","market":"spot","state":state,"snapshot":snapshot,"items":rows,"next":next,"age_ms":now()-snapshot.synced_ms})).into_response()
}
