use super::*;
use axum::Extension;

#[derive(Clone, Copy)]
pub struct Access(pub bool, pub bool, pub u8, pub u8, pub u8);

#[derive(Clone)]
pub struct Identity {
    pub client: String,
    pub fingerprint: [u8; 32],
}

pub const INSTRUMENTS: &str = "/api/v1/instruments";
pub const VENUES: &str = "/api/v1/exchanges";
pub const VENUE: &str = "/api/v1/exchanges/{venue}";
pub const VENUE_HEALTH: &str = "/api/v1/exchanges/{venue}/health";
pub const CANDLES: &str = "/api/v1/market/candles";
pub const COVERAGE: &str = "/api/v1/data/coverage";
pub const INDICATORS: &str = "/api/v1/indicators";
pub const CATALOG: &str = "/api/v1/indicators/catalog";
pub const STATUS: &str = "/api/v1/indicators/status";
pub const WS: &str = "/api/v1/ws";

const SYSTEM: [&str; 4] = [
    "/api/v1/version",
    "/api/v1/health",
    "/api/v1/capabilities",
    "/api/v1/openapi.json",
];
const SYSTEM_MARKET: [&str; 11] = [
    "/api/v1/version",
    "/api/v1/health",
    "/api/v1/capabilities",
    "/api/v1/openapi.json",
    VENUES,
    VENUE,
    VENUE_HEALTH,
    INSTRUMENTS,
    CANDLES,
    COVERAGE,
    WS,
];
const ALL: [&str; 14] = [
    "/api/v1/version",
    "/api/v1/health",
    "/api/v1/capabilities",
    "/api/v1/openapi.json",
    VENUES,
    VENUE,
    VENUE_HEALTH,
    INSTRUMENTS,
    CANDLES,
    COVERAGE,
    WS,
    INDICATORS,
    CATALOG,
    STATUS,
];

fn segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn parameterized(path: &str) -> Option<&'static str> {
    let rest = path.strip_prefix("/api/v1/exchanges/")?;
    if let Some(venue) = rest.strip_suffix("/health") {
        return segment(venue).then_some(VENUE_HEALTH);
    }
    segment(rest).then_some(VENUE)
}
pub fn operation(path: &str) -> Option<&'static str> {
    ALL.iter()
        .copied()
        .find(|p| *p == path)
        .or_else(|| parameterized(path))
}
impl Access {
    pub fn paths(self) -> &'static [&'static str] {
        if !self.0 {
            &SYSTEM
        } else if self.1 {
            &ALL
        } else {
            &SYSTEM_MARKET
        }
    }
}
pub fn router() -> Router<App> {
    common()
        .merge(market::read_router())
        .merge(backtests::router())
        .merge(paper::router(false))
        .merge(strategies::router(false))
        .merge(venues::read_router())
        .route(WS, get(crate::ws::agent_upgrade))
        .route("/api/v1/capabilities", get(capabilities))
        .route(
            "/api/v1/openapi.json",
            get(async |Extension(a): Extension<Access>| Json(contract(a))),
        )
}
async fn capabilities(Extension(a): Extension<Access>) -> Json<Value> {
    let mut scopes = vec!["system:read"];
    if a.0 {
        scopes.push("market:read")
    }
    if a.0 && a.1 {
        scopes.push("indicators:read")
    }
    scopes.extend(strategies::scopes(a.2));
    if a.3 & 1 != 0 {
        scopes.push("runs:read")
    }
    if a.3 & 2 != 0 {
        scopes.push("backtests:write")
    }
    if a.4 != 0 {
        if a.3 & 1 == 0 {
            scopes.push("runs:read");
        }
        scopes.extend(["trades:read", "wallets:read", "data:read", "data:diagnose"]);
        if a.4 & 2 != 0 {
            scopes.push("proposals:write");
        }
        if a.4 & 4 != 0 {
            scopes.extend(["plans:write:paper", "runs:control:paper"]);
        }
    }
    let mut modes = vec![];
    if a.3 != 0 {
        modes.push("BACKTEST");
    }
    if a.4 != 0 {
        modes.push("PAPER");
    }
    let mut operations = a.paths().to_vec();
    let mut extra = serde_json::Map::new();
    strategies::extend_contract(&mut extra, a.2);
    backtests::extend(&mut extra, a.3);
    paper::extend(&mut extra, a.4);
    operations.extend(extra.keys().map(String::as_str));
    Json(
        json!({"api":"v1","operations":operations,"scopes":scopes,"modes":modes,"limits":{"requests_per_second":20,"max_page":500},"mcp":false}),
    )
}
fn contract(a: Access) -> Value {
    let mut paths = serde_json::Map::new();
    for path in a.paths() {
        paths.insert((*path).into(), operation_spec(path));
    }
    strategies::extend_contract(&mut paths, a.2);
    backtests::extend(&mut paths, a.3);
    paper::extend(&mut paths, a.4);
    if a.4 != 0 {
        paths[WS]["get"]["description"] = json!(
            "Subscribe to market or paper. For PAPER send stream=paper, run_id and exclusive after cursor. REST and WS share event IDs."
        );
    }
    json!({"openapi":"3.0.3","info":{"title":"PulseMantis Agent","version":env!("CARGO_PKG_VERSION")},"paths":paths,"security":[{"bearer":[]}],"components":{"securitySchemes":{"bearer":{"type":"http","scheme":"bearer"}},"schemas":{"Error":{"type":"object","required":["code","message","details","request_id","retryable"],"properties":{"code":{"type":"string"},"message":{"type":"string"},"details":{"type":"object"},"request_id":{"type":"string"},"retryable":{"type":"boolean"}}}}}})
}
fn error_response() -> Value {
    json!({"description":"Request rejected","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}})
}
fn operation_spec(path: &str) -> Value {
    if path == WS {
        return json!({
            "get": {
                "description": "Requires market:read. WebSocket upgrade; send the subscription as first text frame.",
                "responses": {
                    "101": {"description":"WebSocket established"},
                    "default": error_response()
                }
            }
        });
    }
    let (description, schema) = route_schema(path);
    let mut get = json!({
        "description": description,
        "responses": {
            "200": {"description":"OK","content":{"application/json":{"schema": schema}}},
            "default": error_response()
        }
    });
    if matches!(path, VENUE | VENUE_HEALTH) {
        get["parameters"] =
            json!([{"name":"venue","required":true,"in":"path","schema":{"type":"string"}}]);
    } else if path == INSTRUMENTS {
        get["parameters"] = json!([
            {"name":"venue","in":"query","required":true,"schema":{"type":"string"}},
            {"name":"search","in":"query","schema":{"type":"string","maxLength":80}},
            {"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":500,"default":100}},
            {"name":"after","in":"query","description":"Last symbol, requires revision","schema":{"type":"string"}},
            {"name":"revision","in":"query","description":"snapshot.synced_ms","schema":{"type":"integer"}}
        ]);
    } else if matches!(path, CANDLES | COVERAGE | INDICATORS) {
        let mut parameters: Vec<Value> = ["venue","symbol","timeframe","from_ms","to_ms"].map(|name| {
            json!({"name":name,"required":true,"in":"query","schema":{"type":if name.ends_with("_ms"){"integer"}else{"string"}}})
        }).to_vec();
        if matches!(path, INDICATORS) {
            parameters.push(profile_parameter());
        }
        get["parameters"] = json!(parameters);
    } else if path == STATUS {
        get["parameters"] = json!([
            {"name":"venue","required":true,"in":"query","schema":{"type":"string"}},
            {"name":"symbol","required":true,"in":"query","schema":{"type":"string"}},
            {"name":"timeframe","required":true,"in":"query","schema":{"type":"string"}},
            profile_parameter()
        ]);
    } else if path == CATALOG {
        get["parameters"] = json!([profile_parameter()]);
    }
    json!({"get": get})
}
fn route_schema(path: &str) -> (&'static str, Value) {
    match path {
        "/api/v1/version" => (
            "Requires system:read",
            json!({"type":"object","required":["version","api"],"properties":{"version":{"type":"string"},"api":{"type":"string"}}}),
        ),
        "/api/v1/health" => (
            "Requires system:read",
            json!({"type":"object","required":["alive","ready","app","market","uptime_s","timestamp_ms","execution","live","runtime","backtests"],"properties":{"alive":{"type":"boolean"},"ready":{"type":"boolean"},"app":{"type":"boolean"},"market":{"type":"boolean"},"uptime_s":{"type":"integer"},"timestamp_ms":{"type":"integer"},"execution":{"type":"boolean"},"live":{"type":"boolean"},"runtime":{"type":"object","properties":{"available":{"type":"boolean"},"isolated":{"type":"boolean"},"python":{"type":"string"}}},"backtests":{"type":"object","properties":{"active":{"type":"integer","nullable":true},"capacity":{"type":"integer"},"risk_rejections":{"type":"integer","nullable":true},"timeouts":{"type":"integer","nullable":true}}}}}),
        ),
        "/api/v1/capabilities" => (
            "Requires system:read",
            json!({"type":"object","required":["api","operations","scopes","modes","limits","mcp"],"properties":{"api":{"type":"string"},"operations":{"type":"array","items":{"type":"string"}},"scopes":{"type":"array","items":{"type":"string"}},"modes":{"type":"array","items":{"type":"string"}},"limits":{"type":"object"},"mcp":{"type":"boolean"}}}),
        ),
        "/api/v1/openapi.json" => (
            "Requires system:read",
            json!({"type":"object","required":["openapi","info","paths"]}),
        ),
        VENUES => (
            "Requires market:read",
            json!({"type":"array","items":{"type":"object","required":["descriptor","state","snapshot"],"properties":{"descriptor":{"type":"object"},"state":{"type":"string"},"snapshot":{"type":"object","nullable":true}}}}),
        ),
        VENUE => ("Requires market:read", venue_schema(false)),
        VENUE_HEALTH => ("Requires market:read", venue_schema(true)),
        INSTRUMENTS => (
            "Requires market:read",
            json!({"type":"object","required":["venue","environment","market","snapshot","age_ms","items","next"],"properties":{
                "venue":{"type":"string"},"environment":{"type":"string"},"market":{"type":"string"},"age_ms":{"type":"integer"},"next":{"type":"string","nullable":true},
                "snapshot":{"type":"object","required":["synced_ms","count"],"properties":{"synced_ms":{"type":"integer"},"count":{"type":"integer"}}},
                "items":{"type":"array","maxItems":500,"items":{"type":"object","required":["symbol","base","quote","status","filters"],"properties":{"symbol":{"type":"string"},"base":{"type":"string"},"quote":{"type":"string"},"status":{"type":"string"},"filters":{"type":"object"}}}}}}),
        ),
        CANDLES => (
            "Requires market:read. UTC [from_ms,to_ms), 500 bars maximum.",
            history_schema(true),
        ),
        COVERAGE => (
            "Requires market:read. UTC [from_ms,to_ms), 50000 intervals, first 500 gaps.",
            history_schema(false),
        ),
        INDICATORS => (
            "Requires indicators:read. UTC [from_ms,to_ms), 500 intervals maximum.",
            indicator_schema(),
        ),
        CATALOG => (
            "Requires indicators:read",
            json!({"type":"object","required":["definitions","algorithm_version","warmup","profile","profile_id"]}),
        ),
        STATUS => (
            "Requires indicators:read",
            json!({"type":"object","required":["venue","symbol","timeframe","profile","algorithm_version","status","watched","latest","age_ms"],"properties":{"status":{"type":"string","enum":["READY","REBUILDING","WARMING_UP","UNAVAILABLE","STALE","ERROR"]},"watched":{"type":"boolean"},"latest":{"type":"object","nullable":true},"age_ms":{"type":"integer","nullable":true}}}),
        ),
        _ => ("Requires system:read", json!({})),
    }
}
fn venue_schema(health: bool) -> Value {
    let mut required = vec![
        "descriptor",
        "state",
        "diagnostic",
        "snapshot",
        "clock",
        "retry_ms",
        "timestamp_ms",
    ];
    if health {
        required.extend(["venue_id", "streams"]);
    }
    let mut schema = json!({
        "type": "object",
        "required": required,
        "properties": {
            "descriptor": {"type":"object"},
            "state": {"type":"string"},
            "diagnostic": {"type":"string"},
            "snapshot": {"type":"object","nullable":true},
            "clock": {"type":"object","nullable":true,"properties":{"measured_ms":{"type":"integer"},"offset_ms":{"type":"integer"},"roundtrip_ms":{"type":"integer"}}},
            "retry_ms": {"type":"integer","nullable":true},
            "timestamp_ms": {"type":"integer"}
        }
    });
    if health {
        schema["properties"]["venue_id"] = json!({"type":"string"});
        schema["properties"]["streams"] = json!({
            "type":"array",
            "items":{
                "type":"object",
                "required":["symbol","timeframe","feed"],
                "properties":{
                    "symbol":{"type":"string"},
                    "timeframe":{"type":"string"},
                    "feed":{"type":"object","required":["status","event_ms"],"properties":{"status":{"type":"string"},"event_ms":{"type":"integer","nullable":true}}}
                }
            }
        });
    }
    schema
}

fn history_schema(bars: bool) -> Value {
    let item = json!({"type":"object","required":["open_ms","close_ms","open","high","low","close","volume"],"properties":{"open_ms":{"type":"integer"},"close_ms":{"type":"integer"},"open":{"type":"string"},"high":{"type":"string"},"low":{"type":"string"},"close":{"type":"string"},"volume":{"type":"string"}}});
    json!({"type":"object","required":["window","coverage","gap_count","items","step_ms","freshness","age_ms"],"properties":{"freshness":{"type":"string","enum":["FRESH","STALE","UNAVAILABLE"]},"age_ms":{"type":"integer","nullable":true},"window":{"type":"object"},"coverage":{"type":"object","required":["expected","received","gaps"],"properties":{"expected":{"type":"integer"},"received":{"type":"integer"},"gaps":{"type":"array","items":{"type":"object"}}}},"gap_count":{"type":"integer"},"step_ms":{"type":"integer"},"items":{"type":"array","nullable":!bars,"maxItems":500,"items":item}}})
}

fn profile_parameter() -> Value {
    json!({"name":"profile","in":"query","description":"Indicator profile id, standard by default","schema":{"type":"string","maxLength":64}})
}
fn indicator_schema() -> Value {
    let mut schema = history_schema(true);
    let mut point = json!({"type":"object","required":["revision","open_ms","samples","status","sma","volume_sma","lower","middle","upper"],"properties":{"revision":{"type":"integer"},"open_ms":{"type":"integer"},"samples":{"type":"integer"},"status":{"type":"string","enum":["READY","WARMING_UP"]}}});
    for key in ["sma", "volume_sma", "lower", "middle", "upper"] {
        point["properties"][key] = json!({"type":"number","nullable":true});
    }
    schema["properties"]["items"]["items"] = point;
    schema
}
