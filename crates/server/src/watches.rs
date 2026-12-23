use super::*;
use crate::market::{fail, unavailable};
use axum::{
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use storage::{Decision, WatchRequest};

pub fn router() -> Router<App> {
    Router::new().route("/api/v1/data/watches", get(list).post(change))
}
pub async fn refresh(s: &App) {
    if let Err(code) = s.tracking.reload(&s.db, &s.registry, &s.feeds).await {
        tracing::error!(code, "watch reload failed");
    }
}
pub async fn supervise(s: App, mut stop: tokio::sync::watch::Receiver<bool>) {
    loop {
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            _ = refresh(&s) => {}
        }
        tokio::select! {
            _ = wait_stop(&mut stop) => break,
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
        }
    }
}
async fn list(State(s): State<App>) -> Response {
    let Ok(rows) = s.db.watches().await else {
        return unavailable();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let state = s.tracking.state(&row.id).await;
        out.push(json!({"watch":row,"feed":state}));
    }
    Json(json!({"items":out,"timestamp_ms":now(),"limit":storage::MAX_WATCHES})).into_response()
}
async fn change(State(s): State<App>, headers: HeaderMap, Json(q): Json<WatchRequest>) -> Response {
    let Some(id) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
    else {
        return fail(400, "IDEMPOTENCY_KEY_REQUIRED");
    };
    if !s.registry.known(&q.venue) {
        return fail(404, "UNKNOWN_VENUE");
    }
    let Some(w) = q.window() else {
        return fail(400, "INVALID_TIMEFRAME");
    };
    if q.enabled {
        if !s.registry.supports_interval(&q.venue, &q.timeframe) {
            return fail(400, "UNSUPPORTED_INTERVAL");
        }
        if s.registry.public_market(&q.venue).is_err()
            || s.registry.public_history(&q.venue).is_err()
        {
            return fail(400, "STREAM_UNAVAILABLE");
        }
        match s.db.instrument(&w, true).await {
            Err(_) => return unavailable(),
            Ok(None) => return fail(404, "INSTRUMENT_UNAVAILABLE"),
            Ok(Some(_)) => {}
        }
    }
    match s.db.change_watch(&id.to_string(), &q, now()).await {
        Ok(Decision::Accepted | Decision::Repeated) => {
            refresh(&s).await;
            Json(json!({"id":id.to_string(),"request":q})).into_response()
        }
        Ok(Decision::Disabled) => fail(409, "VENUE_DISABLED"),
        Ok(Decision::PaperActive) => fail(409, "PAPER_ACTIVE"),
        Ok(Decision::Busy) => fail(409, "WATCH_LIMIT"),
        Ok(Decision::Conflict) => fail(409, "IDEMPOTENCY_CONFLICT"),
        _ => unavailable(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn supervise_stops_when_shutdown_requested() {
        let dir = tempfile::tempdir().unwrap();
        let db = Storage::open(dir.path()).await.unwrap();
        let s = App {
            db,
            started: Instant::now(),
            registry: Arc::default(),
            csrf: String::new(),
            origin: "http://127.0.0.1".into(),
            agent: None,
            quota: Arc::default(),
            admission: Arc::default(),
            feeds: Arc::default(),
            tracking: Arc::default(),
            rebuild: Arc::default(),
            sockets: Arc::new(tokio::sync::Semaphore::new(1)),
            agent_sockets: Arc::new(tokio::sync::Semaphore::new(1)),
            imports: Arc::default(),
        };
        let (stop, rx) = tokio::sync::watch::channel(false);
        let handle = tokio::spawn(supervise(s, rx));
        stop.send(true).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), handle)
            .await
            .expect("supervise stopped")
            .unwrap();
    }
}
