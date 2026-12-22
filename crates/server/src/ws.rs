use super::*;
use axum::{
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
            serve(socket, s).await;
        })
        .into_response()
}
async fn serve(mut socket: WebSocket, s: App) {
    let Ok(Some(Ok(Message::Text(raw)))) = timeout(Duration::from_secs(5), socket.recv()).await
    else {
        return;
    };
    let Ok(q) = serde_json::from_str::<Subscribe>(&raw) else {
        return;
    };
    if q.stream != "market" {
        return;
    }
    let stream = format!("{}:public:spot:{}:{}", q.venue, q.symbol, q.timeframe);
    let mut rx = match s
        .feeds
        .subscribe(s.db, &s.registry, q.venue, q.symbol, q.timeframe)
        .await
    {
        Ok(rx) => rx,
        Err(reason) => {
            let _ = send(&mut socket, &stream, 1, "error", json!({"status":reason})).await;
            return;
        }
    };
    let mut seq = 0_u64;
    loop {
        let (kind, payload) = tokio::select! {
        _ = socket.recv()=>return,
        update=timeout(Duration::from_secs(5),rx.recv())=>match update{
        Ok(Ok(u))=>("market",json!(u)),
        Ok(Err(_))=>return,
        Err(_)=>("heartbeat",json!({}))
        }};
        seq += 1;
        if !send(&mut socket, &stream, seq, kind, payload).await {
            return;
        }
    }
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
