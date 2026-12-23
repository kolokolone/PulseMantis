use super::*;
use axum::{
    Extension,
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use tokio::time::{Duration, timeout};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscribe {
    stream: String,
    venue: String,
    symbol: String,
    timeframe: String,
}

pub async fn upgrade(State(s): State<App>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    if headers.get("origin").and_then(|v| v.to_str().ok()) != Some(s.origin.as_str()) {
        return security::error(403, "ORIGIN_REQUIRED", &Uuid::new_v4().to_string());
    }
    let Ok(permit) = s.sockets.clone().try_acquire_owned() else {
        return security::error(429, "SOCKET_LIMIT", &Uuid::new_v4().to_string());
    };
    ws.max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            serve(socket, s, None).await;
        })
        .into_response()
}
pub(crate) async fn agent_upgrade(
    State(s): State<App>,
    Extension(access): Extension<agent_api::Access>,
    Extension(identity): Extension<agent_api::Identity>,
    ws: WebSocketUpgrade,
) -> Response {
    if !access.0 {
        return security::error(403, "SCOPE_DENIED", &Uuid::new_v4().to_string());
    }
    let Ok(permit) = s.agent_sockets.clone().try_acquire_owned() else {
        return security::error(429, "SOCKET_LIMIT", &Uuid::new_v4().to_string());
    };
    ws.max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| async move {
            let _permit = permit;
            serve(socket, s, Some(identity)).await;
        })
        .into_response()
}
async fn serve(mut socket: WebSocket, s: App, identity: Option<agent_api::Identity>) {
    let Ok(Some(Ok(Message::Text(raw)))) = timeout(Duration::from_secs(5), socket.recv()).await
    else {
        return;
    };
    if let Ok(q) = serde_json::from_str::<PaperSubscription>(&raw)
        && q.stream == "paper"
        && q.after >= 0
    {
        paper_stream(socket, s, identity, q).await;
        return;
    }
    let Ok(q) = serde_json::from_str::<Subscribe>(&raw) else {
        return;
    };
    if q.stream != "market" {
        return;
    }
    let stream = format!("{}:public:spot:{}:{}", q.venue, q.symbol, q.timeframe);
    let mut rx = match s
        .feeds
        .subscribe(s.db.clone(), &s.registry, q.venue, q.symbol, q.timeframe)
        .await
    {
        Ok(rx) => rx,
        Err(reason) => {
            let _ = send(&mut socket, &stream, 1, "error", json!({"status":reason})).await;
            return;
        }
    };
    let mut seq = 0_u64;
    let mut checked = std::time::Instant::now();
    loop {
        let (kind, payload) = tokio::select! {
        _ = socket.recv()=>return,
        update=timeout(Duration::from_secs(5),rx.recv())=>match update{
        Ok(Ok(u))=>{
            if let Some(id) = &identity
                && checked.elapsed() >= Duration::from_secs(5)
            {
                if !valid(&s, id).await {
                    return;
                }
                checked = std::time::Instant::now();
            }
            ("market",json!(u))
        },
        Ok(Err(_))=>return,
        Err(_)=>{
            if let Some(id) = &identity {
                if !valid(&s, id).await {
                    return;
                }
                checked = std::time::Instant::now();
            }
            ("heartbeat",json!({}))
        }
        }};
        seq += 1;
        if !send(&mut socket, &stream, seq, kind, payload).await {
            return;
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaperSubscription {
    stream: String,
    run_id: String,
    #[serde(default)]
    after: i64,
}
async fn paper_stream(
    mut socket: WebSocket,
    s: App,
    identity: Option<agent_api::Identity>,
    mut q: PaperSubscription,
) {
    let scope = if let Some(id) = &identity {
        let Ok((1..=7, w)) = s.db.paper_access(&id.client).await else {
            return;
        };
        w
    } else {
        String::new()
    };
    if s.db.paper_record("runs", &q.run_id, &scope).await.is_err() {
        return;
    }
    let stream = format!("paper:{}", q.run_id);
    let mut beat = Instant::now();
    loop {
        if let Some(id) = &identity
            && !valid(&s, id).await
        {
            return;
        }
        let Ok(events) = s.db.paper_events(&q.run_id, "events", q.after, 100).await else {
            return;
        };
        let full = events.len() == 100;
        for e in events {
            q.after = e["seq"].as_i64().unwrap();
            if !send(&mut socket, &stream, q.after as u64, "paper", e).await {
                return;
            }
            beat = Instant::now();
        }
        if beat.elapsed() >= Duration::from_secs(5) {
            if !send(&mut socket, &stream, q.after as u64, "heartbeat", json!({})).await {
                return;
            }
            beat = Instant::now();
        }
        tokio::select! {_=socket.recv()=>return,_=tokio::time::sleep(Duration::from_millis(if full{50}else{750}))=>{}}
    }
}
async fn valid(s: &App, identity: &agent_api::Identity) -> bool {
    matches!(s.db.identify(&identity.fingerprint, now()).await, Ok(Some((client, _, _, _, _, _))) if client == identity.client)
}
async fn send(socket: &mut WebSocket, stream: &str, seq: u64, kind: &str, payload: Value) -> bool {
    let body = json!({"schema_version":1,"type":kind,"stream_id":stream,"seq":seq,"timestamp_ms":now(),"payload":payload});
    matches!(
        timeout(
            Duration::from_secs(3),
            socket.send(Message::Text(body.to_string().into()))
        )
        .await,
        Ok(Ok(()))
    )
}
