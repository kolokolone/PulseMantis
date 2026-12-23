use super::*;
use axum::{
    extract::Path,
    response::{IntoResponse, Response},
    routing::post,
};
use security::error;
use sha2::{Digest, Sha256};
use storage::Issuance;
use tower_http::services::{ServeDir, ServeFile};
pub fn router() -> Router<App> {
    let mut router = common()
        .route("/api/v1/settings", get(settings))
        .merge(market::router())
        .merge(backtests::router())
        .merge(paper::router(true))
        .route("/api/v1/agents/paper/{level}/{wallet}", post(create_paper))
        .route(
            "/api/v1/agents/research",
            post(async |State(s): State<App>| issue(s, Uuid::new_v4(), Issuance::Research).await),
        )
        .merge(strategies::router(true))
        .route("/api/v1/agents/strategies/{level}", post(create_strategies))
        .route("/api/v1/ws", get(ws::upgrade))
        .route("/api/v1/agents", post(create))
        .route("/api/v1/agents/indicators", post(create_indicators))
        .route("/api/v1/agents/market", post(create_market))
        .route("/api/v1/agents/{id}/rotate", post(rotate))
        .route("/api/v1/agents/{id}/revoke", post(revoke))
        .nest_service("/assets", ServeDir::new("frontend/dist/assets"));
    for path in [
        "/",
        "/live",
        "/live/{id}",
        "/strategies",
        "/strategies/{id}",
        "/backtest",
        "/backtest/{id}",
        "/wallet",
        "/wallet/{id}",
        "/data",
        "/settings",
    ] {
        router = router.route_service(path, ServeFile::new("frontend/dist/index.html"));
    }
    router
}
async fn settings(State(s): State<App>) -> Response {
    match (s.db.clients().await, s.db.events().await) {
        (Ok(clients), Ok(events)) => Json(
            json!({"csrf":s.csrf,"agent":s.agent,"clients":clients,"events":events,"mcp":false}),
        )
        .into_response(),
        _ => error(503, "STORAGE_UNAVAILABLE", &Uuid::new_v4().to_string()),
    }
}
async fn create(State(s): State<App>) -> Response {
    issue(s, Uuid::new_v4(), Issuance::System).await
}
async fn create_indicators(State(s): State<App>) -> Response {
    issue(s, Uuid::new_v4(), Issuance::WithIndicators).await
}
async fn create_strategies(State(s): State<App>, Path(level): Path<String>) -> Response {
    let rights = match level.as_str() {
        "read" => 1,
        "edit" => 3,
        "validate" => 5,
        "research" => 7,
        _ => return error(400, "INVALID_SCOPE", &Uuid::new_v4().to_string()),
    };
    issue(s, Uuid::new_v4(), Issuance::Strategies(rights)).await
}
async fn create_paper(
    State(s): State<App>,
    Path((level, wallet)): Path<(String, Uuid)>,
) -> Response {
    let rights = match level.as_str() {
        "observe" => 1,
        "propose" => 3,
        "control" => 7,
        _ => return error(400, "INVALID_SCOPE", &Uuid::new_v4().to_string()),
    };
    issue(
        s,
        Uuid::new_v4(),
        Issuance::Paper(wallet.to_string(), rights),
    )
    .await
}
async fn create_market(State(s): State<App>) -> Response {
    issue(s, Uuid::new_v4(), Issuance::WithMarket).await
}
async fn rotate(State(s): State<App>, Path(id): Path<Uuid>) -> Response {
    issue(s, id, Issuance::Rotate).await
}
async fn issue(s: App, id: Uuid, issuance: Issuance) -> Response {
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    match s
        .db
        .issue(
            &id.to_string(),
            &Sha256::digest(&token),
            &token[..8],
            now() + 30 * 86400000,
            issuance,
        )
        .await
    {
        Ok(true) => Json(json!({"id":id,"token":token})).into_response(),
        Ok(false) => error(404, "CLIENT_UNAVAILABLE", &Uuid::new_v4().to_string()),
        Err(_) => error(503, "STORAGE_UNAVAILABLE", &Uuid::new_v4().to_string()),
    }
}
async fn revoke(State(s): State<App>, Path(id): Path<Uuid>) -> Response {
    match s.db.revoke(&id.to_string()).await {
        Ok(true) => Json(json!({"revoked":true})).into_response(),
        Ok(false) => error(404, "CLIENT_UNAVAILABLE", &Uuid::new_v4().to_string()),
        Err(_) => error(503, "STORAGE_UNAVAILABLE", &Uuid::new_v4().to_string()),
    }
}
