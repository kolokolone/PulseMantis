use super::*;
use axum::{
    extract::Request,
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::Semaphore;

pub struct Admission {
    ui: Semaphore,
    agent: Semaphore,
}
impl Default for Admission {
    fn default() -> Self {
        Self {
            ui: Semaphore::new(32),
            agent: Semaphore::new(8),
        }
    }
}
fn unexpected_input(req: &Request, allow_query: bool) -> bool {
    (!allow_query && req.uri().query().is_some())
        || req.headers().contains_key("transfer-encoding")
        || header(req, "content-length").is_some_and(|v| v != "0")
}

#[derive(Default)]
pub struct Quota(Mutex<HashMap<String, (i64, u32)>>);
impl Quota {
    fn accept(&self, key: &str) -> bool {
        let second = now() / 1000;
        let mut map = self.0.lock().unwrap();
        map.retain(|_, (t, _)| *t == second);
        let count = &mut map.entry(key.into()).or_insert((second, 0)).1;
        *count += 1;
        *count <= 20
    }
}
pub fn error(status: u16, code: &str, id: &str) -> Response {
    (StatusCode::from_u16(status).unwrap(),Json(json!({"code":code,"message":code.replace('_'," "),"details":{},"request_id":id,"retryable":status==429||status==503}))).into_response()
}
fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    let mut values = req.headers().get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}
fn protect(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert("cache-control", "no-store".parse().unwrap());
    h.insert("content-security-policy","default-src 'self'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'".parse().unwrap());
    h.insert("x-content-type-options", "nosniff".parse().unwrap());
    h.insert("referrer-policy", "no-referrer".parse().unwrap());
    r
}
pub async fn ui(State(s): State<App>, req: Request, next: Next) -> Response {
    let id = Uuid::new_v4().to_string();
    let Ok(_permit) = s.admission.ui.try_acquire() else {
        return protect(error(503, "UI_BUSY", &id));
    };
    let host = s.origin.split_once("://").unwrap().1;
    let origin = header(&req, "origin");
    let write = !matches!(*req.method(), Method::GET | Method::HEAD);
    if header(&req, "host") != Some(host)
        || req.headers().contains_key("authorization")
        || (req.headers().contains_key("origin") && origin != Some(&s.origin))
        || write && (origin != Some(&s.origin) || header(&req, "x-csrf-token") != Some(&s.csrf))
    {
        return protect(error(403, "UI_ACCESS_DENIED", &id));
    }
    if write && req.uri().path().starts_with("/api/v1/agents") && unexpected_input(&req, false) {
        return protect(error(400, "INVALID_REQUEST", &id));
    }
    let editor = req.uri().path().starts_with("/strategies/") && req.method() == Method::GET;
    let r = next.run(req).await;
    if editor && r.status().is_success() {
        let Ok(bytes) = axum::body::to_bytes(r.into_body(), 1024 * 1024).await else {
            return protect(error(503, "SPA_UNAVAILABLE", &id));
        };
        let html = String::from_utf8_lossy(&bytes).replacen(
            "<head>",
            &format!(r#"<head><meta name="editor-nonce" content="{id}">"#),
            1,
        );
        let mut response = protect(axum::response::Html(html).into_response());
        let policy = format!(
            "default-src 'self'; style-src 'self' 'nonce-{id}'; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'"
        );
        response
            .headers_mut()
            .insert("content-security-policy", policy.parse().unwrap());
        return response;
    }
    if r.headers()
        .get("content-type")
        .is_some_and(|v| v == "application/json")
    {
        return protect(r);
    }
    let status = r.status().as_u16();
    let code = match status {
        400 => "BAD_REQUEST",
        404 => "NOT_FOUND",
        405 => "METHOD_DENIED",
        413 => "PAYLOAD_TOO_LARGE",
        415 => "UNSUPPORTED_MEDIA_TYPE",
        422 => "UNPROCESSABLE_ENTITY",
        _ => return protect(r),
    };
    protect(error(status, code, &id))
}
fn agent_error_code(status: u16) -> &'static str {
    match status {
        400 => "INVALID_REQUEST",
        403 => "VENUE_DISABLED",
        404 => "CATALOG_UNAVAILABLE",
        409 => "STALE_REVISION",
        429 => "RATE_LIMITED",
        _ => "STORAGE_UNAVAILABLE",
    }
}
async fn agent_error(response: Response, id: &str) -> (Response, String) {
    let status = response.status().as_u16();
    let json = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap_or_default();
    let code = if json {
        serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|body| body.get("code").and_then(Value::as_str).map(str::to_owned))
    } else {
        None
    }
    .unwrap_or_else(|| agent_error_code(status).to_owned());
    if code == "DATA_GAP"
        && let Ok(mut report) = serde_json::from_slice::<Value>(&body)
    {
        report["request_id"] = json!(id);
        return (
            (StatusCode::BAD_REQUEST, Json(report)).into_response(),
            code,
        );
    }
    (error(status, &code, id), code)
}
pub async fn agent(State(s): State<App>, mut req: Request, next: Next) -> Response {
    let id = Uuid::new_v4().to_string();
    let Ok(_permit) = s.admission.agent.try_acquire() else {
        tracing::warn!(request_id=%id,"AGENT_BUSY");
        return protect(error(503, "AGENT_BUSY", &id));
    };
    let correlation = header(&req, "x-request-id")
        .and_then(|v| Uuid::parse_str(v).ok())
        .map(|v| v.to_string());
    let operation = agent_api::operation(req.uri().path());
    let strategy = req
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .filter(|p| {
            p.starts_with("/api/v1/strategies")
                || backtests::known(p)
                || p.starts_with("/api/v1/paper/")
        });
    let action = strategy
        .as_ref()
        .map(|_| format!("{} {}", req.method(), req.uri().path()));
    let mut actor = None;
    let mut reason = None;
    let addr = s.agent.unwrap().to_string();
    let denial = if header(&req, "host") != Some(&addr) || req.headers().contains_key("origin") {
        Some((403, "NETWORK_DENIED"))
    } else if let Some(token) =
        header(&req, "authorization").and_then(|v| v.strip_prefix("Bearer "))
    {
        let digest = Sha256::digest(token);
        let mut fingerprint = [0u8; 32];
        fingerprint.copy_from_slice(&digest);
        match s.db.identify(&digest, now()).await {
            Err(_) => Some((503, "STORAGE_UNAVAILABLE")),
            Ok(None) => Some((401, "INVALID_TOKEN")),
            Ok(Some((client, scope, market, indicators, rights, bt))) => {
                let paper_rights = s.db.paper_access(&client).await.unwrap_or_default().0;
                let access = agent_api::Access(market, indicators, rights, bt, paper_rights);
                req.extensions_mut().insert(access);
                req.extensions_mut().insert(agent_api::Identity {
                    client: client.clone(),
                    fingerprint,
                });
                let allowed = s.quota.accept(&client);
                actor = Some(client);
                if !allowed {
                    Some((429, "QUOTA_EXCEEDED"))
                } else if let Some(path) = strategy.as_ref() {
                    if scope != "system:read"
                        || !(strategies::allowed(rights, path, req.method().as_str())
                            || backtests::allowed(bt, path, req.method().as_str())
                            || paper::allowed(paper_rights, path, req.method().as_str()))
                    {
                        Some((403, "SCOPE_DENIED"))
                    } else if (req.method() == Method::GET && unexpected_input(&req, true))
                        || (req.method() != Method::GET && req.uri().query().is_some())
                    {
                        Some((400, "INVALID_REQUEST"))
                    } else {
                        None
                    }
                } else if scope != "system:read"
                    || !access.paths().contains(&operation.unwrap_or(""))
                    || req.method() != Method::GET
                {
                    Some((403, "SCOPE_DENIED"))
                } else if unexpected_input(
                    &req,
                    matches!(
                        operation,
                        Some(
                            agent_api::INSTRUMENTS
                                | agent_api::CANDLES
                                | agent_api::COVERAGE
                                | agent_api::INDICATORS
                                | agent_api::STATUS
                                | agent_api::CATALOG
                        )
                    ),
                ) {
                    Some((400, "INVALID_REQUEST"))
                } else {
                    None
                }
            }
        }
    } else {
        Some((401, "TOKEN_REQUIRED"))
    };
    let mut response = if let Some((status, code)) = denial {
        reason = Some(code.to_string());
        error(status, code, &id)
    } else {
        next.run(req).await
    };
    if denial.is_none() && !response.status().is_success() {
        let (next, code) = agent_error(response, &id).await;
        response = next;
        reason = Some(code);
    }
    let event = storage::Event {
        timestamp_ms: now(),
        request_id: id.clone(),
        actor,
        operation: action.unwrap_or_else(|| operation.unwrap_or("denied").into()),
        status: response.status().as_u16().into(),
        reason,
        correlation,
    };
    if s.db.audit(event).await.is_err() {
        return protect(error(503, "AUDIT_UNAVAILABLE", &id));
    }
    response
        .headers_mut()
        .insert("x-request-id", id.parse().unwrap());
    protect(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_admission() {
        let a = Admission::default();
        let busy = a.agent.try_acquire_many(8).unwrap();
        assert!(a.agent.try_acquire().is_err());
        assert!(a.ui.try_acquire().is_ok());
        drop(busy);
        assert!(a.agent.try_acquire().is_ok());
    }
    #[test]
    fn quota_per_identity() {
        let quota = Quota::default();
        let mut rejected = false;
        for _ in 0..100 {
            if !quota.accept("a") {
                rejected = true;
                break;
            }
        }
        assert!(rejected);
        assert!(quota.accept("b"));
    }
}
