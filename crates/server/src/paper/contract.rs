use super::*;
use axum::{extract::DefaultBodyLimit, routing::post};
const LIST: &[&str] = &[
    "/api/v1/paper/wallets",
    "/api/v1/paper/plans",
    "/api/v1/paper/runs",
    "/api/v1/paper/proposals",
    "/api/v1/paper/checks",
    "/api/v1/paper/catalog",
];
const DETAIL: &[&str] = &[
    "/api/v1/paper/plans/{id}",
    "/api/v1/paper/runs/{id}",
    "/api/v1/paper/proposals/{id}",
    "/api/v1/paper/checks/{id}",
    "/api/v1/paper/runs/{id}/export",
];
const WRITE: &[(&str, u8)] = &[
    ("/api/v1/paper/preflight", 4),
    ("/api/v1/paper/plans", 4),
    ("/api/v1/paper/plans/{id}/start", 4),
    ("/api/v1/paper/runs/{id}/commands", 4),
    ("/api/v1/paper/query", 1),
    ("/api/v1/paper/checks", 1),
    ("/api/v1/paper/proposals", 2),
];
pub fn allowed(rights: u8, path: &str, method: &str) -> bool {
    if rights == 0 {
        return false;
    }
    match method {
        "GET" => {
            LIST.contains(&path)
                || DETAIL.contains(&path)
                || reports::KINDS
                    .iter()
                    .any(|k| path == format!("/api/v1/paper/runs/{{id}}/{k}"))
        }
        "POST" => WRITE
            .iter()
            .any(|(p, mask)| *p == path && rights & mask != 0),
        "PATCH" => path == DETAIL[0] && rights & 4 != 0,
        _ => false,
    }
}
pub fn router(operator: bool) -> Router<App> {
    let mut router = Router::new();
    for path in LIST.iter().chain(DETAIL) {
        router = router.route(path, get(api::read));
    }
    for k in reports::KINDS {
        router = router.route(&format!("/api/v1/paper/runs/{{id}}/{k}"), get(api::read));
    }
    for (path, _) in WRITE {
        router = router.route(path, post(api::write));
    }
    if operator {
        for path in [
            "/api/v1/paper/wallets",
            "/api/v1/paper/wallets/{id}/halt",
            "/api/v1/paper/proposals/{id}/decision",
        ] {
            router = router.route(path, post(api::write));
        }
    }
    router
        .route(DETAIL[0], axum::routing::patch(api::write))
        .layer(DefaultBodyLimit::max(16384))
}
fn schema(path: &str, method: &str) -> Value {
    let mut config = backtests::contract::plan_schema();
    for key in ["name", "from_ms", "to_ms", "benchmark"] {
        config["properties"].as_object_mut().unwrap().remove(key);
        config["required"]
            .as_array_mut()
            .unwrap()
            .retain(|v| v != key);
    }
    config["properties"]["mode"]["enum"] = json!(["PAPER"]);
    let revision = json!({"type":"integer","minimum":1});
    let uuid = json!({"type":"string","format":"uuid"});
    let (props, required) = match path.rsplit('/').next().unwrap() {
        "start" => (
            json!({"expected_revision":revision}),
            vec!["expected_revision"],
        ),
        "commands" => (
            json!({"expected_revision":revision,"action":{"type":"string","enum":["PAUSE","RESUME","STOP","CANCEL_ORDERS"]}}),
            vec!["expected_revision", "action"],
        ),
        "proposals" => (
            json!({"plan_id":uuid,"expected_revision":revision,"config":config,"reason":{"type":"string","maxLength":1000},"backtest_ids":{"type":"array","minItems":1,"maxItems":8,"items":uuid}}),
            vec![
                "plan_id",
                "expected_revision",
                "config",
                "reason",
                "backtest_ids",
            ],
        ),
        "query" => (
            json!({"run_id":uuid,"dataset":{"type":"string","enum":reports::KINDS},"fields":{"type":"array","items":{"type":"string","enum":["seq","timestamp_ms","type","payload","run_id","revision"]}},"limit":{"type":"integer","minimum":1,"maximum":500},"after":{"type":"integer","minimum":0}}),
            vec!["run_id", "dataset"],
        ),
        "checks" => (json!({"run_id":uuid}), vec!["run_id"]),
        _ if method == "PATCH" => (
            json!({"expected_revision":revision,"config":config,"name":{"type":"string"},"wallet":uuid,"archive":{"type":"boolean"}}),
            vec!["expected_revision"],
        ),
        _ => (
            json!({"config":config,"wallet":uuid,"name":{"type":"string","maxLength":96}}),
            if path.ends_with("preflight") {
                vec!["wallet", "config"]
            } else {
                vec!["name", "wallet", "config"]
            },
        ),
    };
    json!({"type":"object","properties":props,"additionalProperties":false,"required":required})
}
pub fn extend(paths: &mut serde_json::Map<String, Value>, rights: u8) {
    if rights == 0 {
        return;
    }
    let mut operation = |path: &str, method: &str| {
        if !allowed(rights, path, method) {
            return;
        }
        let mut args = vec![];
        if path.contains("{id}") {
            args.push(json!({"in":"path","name":"id","required":true,"schema":{"type":"string","format":"uuid"}}));
        }
        let mut op = json!({"description":"PAPER only. Wallet scoped. UTC ms and decimal strings.","responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"type":"object"}}}},"default":{"description":"Rejected"}}});
        if method != "GET" {
            if !path.ends_with("query") && !path.ends_with("preflight") {
                args.push(json!({"in":"header","name":"Idempotency-Key","required":true,"schema":{"type":"string","format":"uuid"}}));
            }
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":schema(path,method)}}});
        } else if path.contains("/runs/{id}/") {
            if path.ends_with("/events") {
                args.push(json!({"in":"query","name":"order_id","description":"Signal through settlement. Use without after or limit.","schema":{"type":"integer","minimum":1}}));
            }
            args.push(json!({"in":"query","name":"after","schema":{"type":"integer","minimum":0}}));
            args.push(json!({"in":"query","name":"limit","schema":{"type":"integer","minimum":1,"maximum":500}}));
        } else if !path.contains("{id}") && !path.ends_with("wallets") && !path.ends_with("catalog")
        {
            args.push(json!({"in":"query","name":"after","schema":{"type":"string"}}));
        }
        op["parameters"] = json!(args);
        paths.entry(path).or_insert(json!({}))[method.to_lowercase()] = op;
    };
    for p in LIST.iter().chain(DETAIL) {
        operation(p, "GET");
    }
    for k in reports::KINDS {
        operation(&format!("/api/v1/paper/runs/{{id}}/{k}"), "GET");
    }
    for (p, _) in WRITE {
        operation(p, "POST");
    }
    operation(DETAIL[0], "PATCH");
}
