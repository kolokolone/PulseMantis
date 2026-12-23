mod agent_api;
mod backtests;
#[cfg(test)]
mod contract;
mod history;
mod market;
mod operator;
mod paper;
mod profiles;
mod security;
mod strategies;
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
    agent_sockets: Arc<tokio::sync::Semaphore>,
    imports: Arc<tokio::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>>,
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
    let active = s.db.active_backtests().await.ok();
    let counters = s.db.backtest_counters().await.ok();
    let runtime_available = strategies::session::available();
    Json(
        json!({"alive":true,"ready":app&&market,"app":app,"market":market,"uptime_s":s.started.elapsed().as_secs(),"timestamp_ms":now(),"execution":false,"live":false,"runtime":{"available":runtime_available,"isolated":cfg!(unix),"python":engine::PYTHON},"backtests":{"active":active,"capacity":2,"risk_rejections":counters.map(|c| c.0),"timeouts":counters.map(|c| c.1)}}),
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
async fn wait_stop(stop: &mut tokio::sync::watch::Receiver<bool>) {
    if *stop.borrow() {
        return;
    }
    while stop.changed().await.is_ok() {
        if *stop.borrow() {
            return;
        }
    }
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
    let (orphaned, broken) = db.recover_strategies().await?;
    if orphaned + broken > 0 {
        tracing::warn!(orphaned, broken, "strategy integrity");
    }
    db.recover_catalog().await?;
    db.recover_backtests(now())
        .await
        .map_err(|_| anyhow::anyhow!("backtest recovery"))?;
    let binance = exchanges::binance::Binance::new()
        .map_err(|_| anyhow::anyhow!("public client initialization failed"))?;
    registry
        .register(Box::new(binance))
        .map_err(|_| anyhow::anyhow!("duplicate venue"))?;
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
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
        agent_sockets: Arc::new(tokio::sync::Semaphore::new(8)),
        imports: Arc::default(),
    };
    let listener = TcpListener::bind(bind).await?;
    let agent_listener = match agent {
        Some(addr) => Some(TcpListener::bind(addr).await?),
        None => None,
    };
    let imports = s.imports.clone();
    let recovered = s.db.recover_imports().await?;
    let handles: Vec<_> = recovered
        .into_iter()
        .map(|import| {
            market_data::launch(s.db.clone(), s.registry.clone(), import.id, import.request)
        })
        .collect();
    s.imports.lock().await.extend(handles);
    let ui = operator::router()
        .layer(middleware::from_fn_with_state(s.clone(), security::ui))
        .with_state(s.clone());
    let agent_router = agent_listener.as_ref().map(|_| {
        agent_api::router()
            .layer(middleware::from_fn_with_state(s.clone(), security::agent))
            .with_state(s.clone())
    });
    let mut background = tokio::task::JoinSet::new();
    if setting("AGENT_TLS_ENABLED", "false").parse()? {
        ensure!(
            agent == Some("127.0.0.1:8090".parse()?),
            "TLS requires agent listener"
        );
        let mut proxy = tokio::process::Command::new("/usr/local/bin/caddy")
            .args(["run", "--config", "/etc/pulsemantis/Caddyfile"])
            .env_clear()
            .env("HOME", "/tmp")
            .kill_on_drop(true)
            .spawn()?;
        let mut stop = stop_rx.clone();
        let tx = stop_tx.clone();
        background.spawn(async move {
            tokio::select! {
                _=wait_stop(&mut stop)=>{let _=proxy.kill().await;}
                _=proxy.wait()=>{tracing::error!("TLS proxy stopped");let _=tx.send(true);}
            }
        });
    }
    paper::recover(&s)
        .await
        .map_err(|e| anyhow::anyhow!("{}", e.0))?;
    background.spawn(paper::supervise(s.clone(), stop_rx.clone()));
    background.spawn(watches::supervise(s.clone(), stop_rx.clone()));
    background.spawn(profiles::rebuild(
        s.db.clone(),
        s.rebuild.clone(),
        stop_rx.clone(),
    ));
    drop(s);
    tracing::info!(%bind,?agent,"PulseMantis");
    let mut ui_stop = stop_rx.clone();
    let ui_server = axum::serve(listener, ui)
        .with_graceful_shutdown(async move { wait_stop(&mut ui_stop).await });
    let agent_server = match (agent_listener, agent_router) {
        (Some(listener), Some(router)) => {
            let mut agent_stop = stop_rx.clone();
            Some(
                axum::serve(listener, router)
                    .with_graceful_shutdown(async move { wait_stop(&mut agent_stop).await }),
            )
        }
        _ => None,
    };
    let signal_tx = stop_tx.clone();
    let signal_task = tokio::spawn(async move {
        let mut stop = signal_tx.subscribe();
        tokio::select! {_=shutdown()=>{},_=wait_stop(&mut stop)=>{}}

        let _ = signal_tx.send(true);
    });
    let result = match agent_server {
        Some(agent_server) => tokio::try_join!(ui_server, agent_server)
            .map(|_| ())
            .map_err(anyhow::Error::from),
        None => ui_server.await.map_err(anyhow::Error::from),
    };
    signal_task.abort();
    let _ = signal_task.await;
    let _ = stop_tx.send(true);
    let mut imports = imports.lock().await;
    for handle in imports.drain(..) {
        handle.abort();
        let _ = handle.await;
    }
    drop(imports);
    let wait = async { while background.join_next().await.is_some() {} };
    if tokio::time::timeout(std::time::Duration::from_secs(5), wait)
        .await
        .is_err()
    {
        background.abort_all();
        while background.join_next().await.is_some() {}
    }
    result
}
