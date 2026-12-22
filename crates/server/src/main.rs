mod agent_api;
#[cfg(test)]
mod contract;
mod history;
mod market;
mod operator;
mod profiles;
mod security;
mod venues;
mod watches;
mod ws;
use anyhow::{Result, ensure};
use axum::{Json, Router, extract::State, middleware, routing::get};
use serde_json::{Value, json};
use std::{
    env,
    net::SocketAddr,
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use storage::Storage;
use tokio::net::TcpListener;
use uuid::Uuid;

#[derive(Clone)]
struct App {
    db: Storage,
    started: Instant,
    registry: Arc<exchanges::ExchangeRegistry>,
    csrf: String,
    origin: String,
    agent: Option<SocketAddr>,
    quota: Arc<security::Quota>,
    admission: Arc<security::Admission>,
    feeds: Arc<market_data::Feeds>,
    tracking: Arc<market_data::Tracking>,
    rebuild: Arc<tokio::sync::Notify>,
    sockets: Arc<tokio::sync::Semaphore>,
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("UTC")
        .as_millis() as i64
}
fn setting(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.into())
}
fn version() -> Value {
    json!({"version":env!("CARGO_PKG_VERSION"),"api":"v1"})
}
async fn health(State(s): State<App>) -> Json<Value> {
    let (app, market) = s.db.health().await;
    Json(
        json!({"alive":true,"ready":app&&market,"app":app,"market":market,"uptime_s":s.started.elapsed().as_secs(),"timestamp_ms":now(),"execution":false,"live":false}),
    )
}
fn common() -> Router<App> {
    Router::new()
        .route("/api/v1/version", get(async || Json(version())))
        .route("/api/v1/health", get(health))
}
async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM");
        tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}
#[tokio::main]
async fn main() -> Result<()> {
    serve(
        exchanges::ExchangeRegistry::default(),
        std::path::Path::new(&setting("DATA_DIR", "data")),
    )
    .await
}
async fn serve(mut registry: exchanges::ExchangeRegistry, root: &std::path::Path) -> Result<()> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(setting("RUST_LOG", "info"))
        .init();
    ensure!(
        !setting("MCP_ENABLED", "false").parse::<bool>()?,
        "MCP unavailable"
    );
    let bind: SocketAddr = setting("UI_BIND", "127.0.0.1:8080").parse()?;
    let origin = setting("UI_ORIGIN", "http://127.0.0.1:8080");
    let origin = origin.trim_end_matches('/').to_owned();
    let uri: axum::http::Uri = origin.parse()?;
    ensure!(
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.authority().is_some()
            && uri.path() == "/"
            && uri.query().is_none(),
        "invalid UI_ORIGIN"
    );
    let agent = if setting("AGENT_API_ENABLED", "false").parse()? {
        let addr: SocketAddr = setting("AGENT_API_BIND", "127.0.0.1:8090").parse()?;
        ensure!(
            addr.ip().is_loopback() && addr.port() != bind.port() && addr.port() != 0,
            "agent requires separate loopback port"
        );
        Some(addr)
    } else {
        None
    };
    ensure!(
        std::path::Path::new("frontend/dist/index.html").is_file(),
        "SPA missing: build frontend before starting the server"
    );
    let db = Storage::open(root).await?;
    db.recover_catalog().await?;
    let binance = exchanges::binance::Binance::new()
        .map_err(|_| anyhow::anyhow!("public client initialization failed"))?;
    registry
        .register(Box::new(binance))
        .map_err(|_| anyhow::anyhow!("duplicate venue"))?;
    let s = App {
        db,
        started: Instant::now(),
        registry: Arc::new(registry),
        csrf: Uuid::new_v4().to_string(),
        origin,
        agent,
        quota: Arc::default(),
        admission: Arc::default(),
        feeds: Arc::default(),
        tracking: Arc::default(),
        rebuild: Arc::default(),
        sockets: Arc::new(tokio::sync::Semaphore::new(32)),
    };
    for import in s.db.recover_imports().await? {
        market_data::launch(s.db.clone(), s.registry.clone(), import.id, import.request);
    }
    let ui = operator::router()
        .layer(middleware::from_fn_with_state(s.clone(), security::ui))
        .with_state(s.clone());
    let listener = TcpListener::bind(bind).await?;
    tokio::spawn(watches::supervise(s.clone()));
    tokio::spawn(profiles::rebuild(s.db.clone(), s.rebuild.clone()));
    tracing::info!(%bind,?agent,"PulseMantis");
    let server = axum::serve(listener, ui).with_graceful_shutdown(shutdown());
    if let Some(addr) = agent {
        let private = agent_api::router()
            .layer(middleware::from_fn_with_state(s.clone(), security::agent))
            .with_state(s);
        tokio::try_join!(
            server,
            axum::serve(TcpListener::bind(addr).await?, private).with_graceful_shutdown(shutdown())
        )?;
    } else {
        server.await?
    }
    Ok(())
}
