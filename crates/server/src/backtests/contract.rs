use super::*;
use axum::extract::DefaultBodyLimit;
use axum::routing::post;
const READ: &[&str] = &[
    PLANS,
    PLAN,
    RUNS,
    RUN,
    "/api/v1/runs/{id}/snapshot",
    "/api/v1/runs/{id}/orders",
    "/api/v1/runs/{id}/fills",
    "/api/v1/runs/{id}/equity",
    "/api/v1/runs/{id}/metrics",
    "/api/v1/runs/{id}/trades",
    "/api/v1/runs/{id}/events",
    "/api/v1/runs/{id}/ledger",
    "/api/v1/runs/{id}/signals",
    "/api/v1/runs/{id}/risk",
    "/api/v1/runs/{id}/export",
];
const POST: &[&str] = &[PREFLIGHT, COMPARE, PLANS, START, CONTROL, REPLAY];
pub fn known(path: &str) -> bool {
    READ.contains(&path) || POST.contains(&path)
}
pub fn allowed(rights: u8, path: &str, method: &str) -> bool {
    match method {
        "GET" => rights & 1 != 0 && READ.contains(&path),
        "POST" if path == COMPARE => rights & 1 != 0,
        "POST" => rights & 2 != 0 && POST.contains(&path),
        "PATCH" => rights & 2 != 0 && path == PLAN,
        _ => false,
    }
}
pub fn router() -> Router<App> {
    let mut r = Router::new();
    for path in READ {
        r = r.route(path, get(read))
    }
    for path in POST {
        r = r.route(path, post(write))
    }
    r.route(PLAN, axum::routing::patch(write))
        .layer(DefaultBodyLimit::max(16384))
}
pub(crate) fn plan_schema() -> Value {
    let mut props = json!({"mode":{"type":"string","enum":["BACKTEST"]},"name":{"type":"string"},"benchmark":{"type":"boolean"},"parameters":{"type":"object"}});
    for k in [
        "venue",
        "strategy_id",
        "version_id",
        "timeframe",
        "currency",
    ] {
        props[k] = json!({"type":"string"})
    }
    for k in ["from_ms", "to_ms", "warmup", "seed"] {
        props[k] = json!({"type":"integer","minimum":0})
    }
    let mut risk = json!({});
    for k in [
        "capital",
        "maker_bps",
        "taker_bps",
        "spread_bps",
        "slippage_bps",
        "max_order",
        "max_exposure",
        "max_loss",
        "max_drawdown",
        "participation",
        "max_open",
        "max_per_hour",
    ] {
        risk[k] = json!({"type":if matches!(k,"max_open"|"max_per_hour"){"integer"}else{"string"}})
    }
    props["risk"] = object(risk);
    let mut schema = object(props);
    if let Some(required) = schema["required"].as_array_mut() {
        required.retain(|value| value != "name");
    }
    schema
}
fn object(props: Value) -> Value {
    json!({"type":"object","additionalProperties":false,"required":props.as_object().unwrap().keys().collect::<Vec<_>>(),"properties":props})
}
fn response(method: &str, path: &str) -> Value {
    let required: &[&str] = match (method, path) {
        ("GET", RUNS | PLANS) => &["items", "next"],
        ("GET", RUN) => &[
            "id",
            "status",
            "snapshot_hash",
            "snapshot",
            "processed",
            "total",
            "error_details",
        ],
        ("GET", PLAN) => &["id", "revision", "snapshot_hash", "snapshot"],
        (_, START | REPLAY) => &["id", "status", "mode", "snapshot_hash"],
        (_, CONTROL) => &["id", "status"],
        (_, PLANS | PLAN) => &["id", "revision", "mode", "snapshot_hash"],
        (_, PREFLIGHT) => &[
            "ready",
            "snapshot",
            "volumes",
            "snapshot_hash",
            "warnings",
            "preflight_us",
        ],
        (_, COMPARE) => &["runs", "differences", "comparable"],
        _ if path.ends_with("/snapshot") => &[
            "plan",
            "markets",
            "profiles",
            "dataset_hash",
            "source_hash",
            "engine",
            "model",
        ],
        _ if path.ends_with("/export") => &[
            "schema_version",
            "run",
            "snapshot",
            "result",
            "warnings",
            "units",
        ],
        _ if path.ends_with("/metrics") => &[
            "capital",
            "currency",
            "cash",
            "equity",
            "realized",
            "unrealized",
            "pnl",
            "fees",
            "trades",
            "return",
            "max_drawdown",
            "win_rate",
            "benchmark",
        ],
        _ => &["run_id", "items", "next"],
    };
    let mut props = json!({});
    for &key in required {
        props[key] = match key {
            "warnings" | "differences" => json!({"type":"array","items":{"type":"string"}}),
            "items" | "runs" | "profiles" => json!({"type":"array","items":{"type":"object"}}),
            "plan" | "markets" | "snapshot" | "result" | "run" | "units" | "volumes" => {
                json!({"type":"object"})
            }
            "ready" | "comparable" => json!({"type":"boolean"}),
            "revision" | "processed" | "total" | "preflight_us" | "schema_version" | "trades" => {
                json!({"type":"integer"})
            }
            "next" | "win_rate" | "benchmark" => json!({}),
            "error_details" => json!({"type":"object","nullable":true}),
            _ => json!({"type":"string"}),
        };
    }
    json!({"type":"object","required":required,"properties":props})
}
pub fn extend(paths: &mut serde_json::Map<String, Value>, rights: u8) {
    for (method, routes) in [("GET", READ), ("POST", POST), ("PATCH", &[PLAN][..])] {
        for &path in routes {
            if !allowed(rights, path, method) {
                continue;
            }
            let mut args = vec![];
            if path.contains("{id}") {
                args.push(json!({"name":"id","in":"path","required":true,"schema":{"type":"string","format":"uuid"}}))
            }
            let code = if matches!(path, START | REPLAY) {
                "202"
            } else {
                "200"
            };
            let mut op = json!({"description":"BACKTEST only. Own resources. UTC milliseconds, decimal strings, ratios as fractions.","responses":{(code):{"description":"OK","content":{"application/json":{"schema":response(method,path)}}},"default":{"description":"Rejected","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}}}});
            if method != "GET" {
                if !matches!(path, PREFLIGHT | COMPARE) {
                    args.push(json!({"name":"Idempotency-Key","in":"header","required":true,"schema":{"type":"string","format":"uuid"}}))
                }
                let schema = match path {
                    START | REPLAY => object(json!({"snapshot_hash":{"type":"string"}})),
                    CONTROL => object(
                        json!({"action":{"type":"string","enum":["PAUSE","RESUME","CANCEL"]}}),
                    ),
                    COMPARE => object(
                        json!({"run_ids":{"type":"array","minItems":2,"maxItems":8,"items":{"type":"string"}}}),
                    ),
                    _ => {
                        let mut p = plan_schema();
                        if path != PREFLIGHT {
                            p["properties"]["expected_snapshot_hash"] = json!({"type":"string"})
                        }
                        if path == PLANS {
                            p["required"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!("expected_snapshot_hash"))
                        }
                        if method == "PATCH" {
                            p["properties"]["expected_revision"] = json!({"type":"integer"});
                            p["required"]
                                .as_array_mut()
                                .unwrap()
                                .push(json!("expected_revision"))
                        }
                        p
                    }
                };
                op["requestBody"] =
                    json!({"required":true,"content":{"application/json":{"schema":schema}}})
            } else if matches!(path, PLANS | RUNS) {
                for name in [
                    "after",
                    "actor",
                    "mode",
                    "venue",
                    "strategy_id",
                    "version_id",
                    "instrument",
                    "id",
                    "from_ms",
                    "to_ms",
                ] {
                    let schema = if matches!(name, "from_ms" | "to_ms") {
                        json!({"type":"integer"})
                    } else {
                        json!({"type":"string"})
                    };
                    args.push(json!({"name":name,"in":"query","schema":schema}));
                }
                args.push(
                    json!({"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":500}}),
                );
                if path == RUNS {
                    args.push(json!({"name":"status","in":"query","schema":{"type":"string"}}));
                }
            } else if !matches!(path, PLAN | RUN)
                && !["snapshot", "metrics", "export"]
                    .iter()
                    .any(|k| path.ends_with(k))
            {
                args.push(
                    json!({"name":"after","in":"query","schema":{"type":"integer","minimum":0}}),
                );
                args.push(json!({"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":500}}));
            }
            op["parameters"] = json!(args);
            paths.entry(path).or_insert(json!({}))[method.to_ascii_lowercase()] = op;
        }
    }
}
