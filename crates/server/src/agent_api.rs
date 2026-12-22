use super::*;
use axum::Extension;
#[derive(Clone, Copy)]
pub struct Access(pub bool, pub bool);
pub const INSTRUMENTS: &str = "/api/v1/instruments";
pub const VENUES: &str = "/api/v1/exchanges";
pub const CANDLES: &str = "/api/v1/market/candles";
pub const COVERAGE: &str = "/api/v1/data/coverage";
pub const INDICATORS: &str = "/api/v1/indicators";
pub const CATALOG: &str = "/api/v1/indicators/catalog";
pub const STATUS: &str = "/api/v1/indicators/status";
const PATHS: [&str; 11] = [
    "/api/v1/version",
    "/api/v1/health",
    "/api/v1/capabilities",
    "/api/v1/openapi.json",
    VENUES,
    INSTRUMENTS,
    CANDLES,
    COVERAGE,
    INDICATORS,
    CATALOG,
    STATUS,
];
pub fn operation(path: &str) -> Option<&'static str> {
    PATHS.into_iter().find(|p| *p == path)
}
impl Access {
    pub fn paths(self) -> &'static [&'static str] {
        &PATHS[..if !self.0 {
            4
        } else if self.1 {
            PATHS.len()
        } else {
            8
        }]
    }
}
pub fn router() -> Router<App> {
    common()
        .merge(market::read_router())
        .route(PATHS[2], get(capabilities))
        .route(
            PATHS[3],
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
    Json(
        json!({"api":"v1","operations":a.paths(),"scopes":scopes,"modes":[],"limits":{"requests_per_second":20,"max_page":500},"mcp":false}),
    )
}
fn contract(a: Access) -> Value {
    let mut paths = json!({});
    for (path,schema) in a.paths().iter().zip([
json!({"type":"object","required":["version","api"],"properties":{"version":{"type":"string"},"api":{"type":"string"}}}),
json!({"type":"object","required":["alive","ready","app","market","uptime_s","timestamp_ms","execution","live"],"properties":{"alive":{"type":"boolean"},"ready":{"type":"boolean"},"app":{"type":"boolean"},"market":{"type":"boolean"},"uptime_s":{"type":"integer"},"timestamp_ms":{"type":"integer"},"execution":{"type":"boolean"},"live":{"type":"boolean"}}}),
json!({"type":"object","required":["api","operations","scopes","modes","limits","mcp"],"properties":{"api":{"type":"string"},"operations":{"type":"array","items":{"type":"string"}},"scopes":{"type":"array","items":{"type":"string"}},"modes":{"type":"array","items":{"type":"string"}},"limits":{"type":"object"},"mcp":{"type":"boolean"}}}),
json!({"type":"object","required":["openapi","info","paths"]}),
json!({"type":"array","items":{"type":"object","required":["descriptor","state","snapshot"],"properties":{"descriptor":{"type":"object"},"state":{"type":"string"},"snapshot":{"type":"object","nullable":true}}}}),
json!({"type":"object","required":["venue","environment","market","snapshot","age_ms","items","next"],"properties":{
"venue":{"type":"string"},"environment":{"type":"string"},"market":{"type":"string"},"age_ms":{"type":"integer"},"next":{"type":"string","nullable":true},
"snapshot":{"type":"object","required":["synced_ms","count"],"properties":{"synced_ms":{"type":"integer"},"count":{"type":"integer"}}},
"items":{"type":"array","maxItems":500,"items":{"type":"object","required":["symbol","base","quote","status","filters"],"properties":{"symbol":{"type":"string"},"base":{"type":"string"},"quote":{"type":"string"},"status":{"type":"string"},"filters":{"type":"object"}}}}}}),
history_schema(true),history_schema(false),indicator_schema(),json!({"type":"object","required":["definitions","algorithm_version","warmup","period","profile"]}),
json!({"type":"object","required":["venue","symbol","timeframe","profile","algorithm_version","status","watched","latest","age_ms"],"properties":{"status":{"type":"string","enum":["READY","REBUILDING","WARMING_UP","UNAVAILABLE","STALE","ERROR"]},"watched":{"type":"boolean"},"latest":{"type":"object","nullable":true},"age_ms":{"type":"integer","nullable":true}}})
]){
paths[*path]=json!({"get":{"description":"Requires system:read","responses":{"200":{"description":"OK","content":{"application/json":{"schema":schema}}},"default":{"description":"Request rejected","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}}}}});
if matches!(*path,INSTRUMENTS|VENUES|CANDLES|COVERAGE){paths[*path]["get"]["description"]=json!("Requires market:read")}
if matches!(*path,CATALOG|STATUS){paths[*path]["get"]["description"]=json!("Requires indicators:read")}
if *path==STATUS{paths[*path]["get"]["parameters"]=json!(["venue","symbol","timeframe"].map(|name|json!({"name":name,"required":true,"in":"query","schema":{"type":"string"}})));}
if matches!(*path,CANDLES|COVERAGE|INDICATORS){
paths[*path]["get"]["parameters"]=json!(["venue","symbol","timeframe","from_ms","to_ms"].map(|name|json!({"name":name,"required":true,"in":"query","schema":{"type":if name.ends_with("_ms"){"integer"}else{"string"}}})));
paths[*path]["get"]["description"]=json!(if *path==INDICATORS{"indicators:read. UTC [from_ms,to_ms), 500 intervals maximum."}else if *path==CANDLES{"market:read. UTC [from_ms,to_ms), 500 bars maximum."}else{"market:read. UTC [from_ms,to_ms), 50000 intervals, first 500 gaps."});
}
if *path==INSTRUMENTS{
paths[*path]["get"]["parameters"]=json!([
{"name":"venue","in":"query","required":true,"schema":{"type":"string"}},
{"name":"search","in":"query","schema":{"type":"string","maxLength":80}},
{"name":"limit","in":"query","schema":{"type":"integer","minimum":1,"maximum":500,"default":100}},
{"name":"after","in":"query","description":"Last symbol, requires revision","schema":{"type":"string"}},
{"name":"revision","in":"query","description":"snapshot.synced_ms","schema":{"type":"integer"}}])
}
}
    json!({"openapi":"3.0.3","info":{"title":"PulseMantis Agent","version":env!("CARGO_PKG_VERSION")},"paths":paths,"security":[{"bearer":[]}],"components":{"securitySchemes":{"bearer":{"type":"http","scheme":"bearer"}},"schemas":{"Error":{"type":"object","required":["code","message","details","request_id","retryable"],"properties":{"code":{"type":"string"},"message":{"type":"string"},"details":{"type":"object"},"request_id":{"type":"string"},"retryable":{"type":"boolean"}}}}}})
}

fn history_schema(bars: bool) -> Value {
    let item = json!({"type":"object","required":["open_ms","close_ms","open","high","low","close","volume"],"properties":{"open_ms":{"type":"integer"},"close_ms":{"type":"integer"},"open":{"type":"string"},"high":{"type":"string"},"low":{"type":"string"},"close":{"type":"string"},"volume":{"type":"string"}}});
    json!({"type":"object","required":["window","coverage","gap_count","items","step_ms","freshness","age_ms"],"properties":{"freshness":{"type":"string","enum":["FRESH","STALE","UNAVAILABLE"]},"age_ms":{"type":"integer","nullable":true},"window":{"type":"object"},"coverage":{"type":"object","required":["expected","received","gaps"],"properties":{"expected":{"type":"integer"},"received":{"type":"integer"},"gaps":{"type":"array","items":{"type":"object"}}}},"gap_count":{"type":"integer"},"step_ms":{"type":"integer"},"items":{"type":"array","nullable":!bars,"maxItems":500,"items":item}}})
}

fn indicator_schema() -> Value {
    let mut schema = history_schema(true);
    let mut point = json!({"type":"object","required":["open_ms","samples","status","sma","volume_sma","lower","upper"],"properties":{"open_ms":{"type":"integer"},"samples":{"type":"integer"},"status":{"type":"string","enum":["READY","WARMING_UP"]}}});
    for key in ["sma", "volume_sma", "lower", "upper"] {
        point["properties"][key] = json!({"type":"number","nullable":true});
    }
    schema["properties"]["items"]["items"] = point;
    schema
}
