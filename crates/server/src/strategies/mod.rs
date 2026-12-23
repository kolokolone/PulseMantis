mod contract;
mod runtime;
pub(crate) mod session;
pub(crate) mod synthetic;
use super::*;
use axum::{
    Extension,
    extract::{DefaultBodyLimit, MatchedPath, Path, Query},
    http::{HeaderMap, Method},
    response::{IntoResponse, Response},
    routing::post,
};
pub use contract::{allowed, extend_contract, scopes};
use std::collections::HashMap;
use storage::strategies::{Change, Failure as Repo, Request, digest};

const ROOT: &str = "/api/v1/strategies";
const SDK: &str = "/api/v1/strategies/sdk";
const TEMPLATES: &str = "/api/v1/strategies/templates";
const ONE: &str = "/api/v1/strategies/{id}";
const DRAFT: &str = "/api/v1/strategies/{id}/draft";
const CHECK: &str = "/api/v1/strategies/{id}/validate";
const VERSIONS: &str = "/api/v1/strategies/{id}/versions";
const VERSION: &str = "/api/v1/strategies/{id}/versions/{version}";
const COPY: &str = "/api/v1/strategies/{id}/duplicate";

pub fn router(operator: bool) -> Router<App> {
    let detail = if operator {
        get(read).patch(write).delete(write)
    } else {
        get(read)
    };
    Router::new()
        .route(ROOT, get(read).post(write))
        .route(ONE, detail)
        .route(SDK, get(read))
        .route(TEMPLATES, get(read))
        .route(DRAFT, get(read).patch(write))
        .route(CHECK, post(write))
        .route(COPY, post(write))
        .route(VERSIONS, get(read).post(write))
        .route(VERSION, get(read))
        .layer(DefaultBodyLimit::max(98304))
}

#[derive(Debug)]
enum Failure {
    Repo(Repo),
    Invalid,
    Unavailable,
    Busy,
    Denied,
}
impl From<Repo> for Failure {
    fn from(e: Repo) -> Self {
        Self::Repo(e)
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Self::Repo(Repo::Missing) => (404, "STRATEGY_NOT_FOUND"),
            Self::Repo(Repo::Storage) => (503, "STORAGE_UNAVAILABLE"),
            Self::Repo(Repo::Stale) => (409, "STALE_REVISION"),
            Self::Repo(Repo::Conflict) => (409, "IDEMPOTENCY_CONFLICT"),
            Self::Repo(Repo::Archived) => (409, "ARCHIVED"),
            Self::Repo(Repo::Proof) => (409, "VALIDATION_REQUIRED"),
            Self::Repo(Repo::Integrity) => (409, "SOURCE_INTEGRITY"),
            Self::Unavailable => (503, "ISOLATED_RUNTIME_UNAVAILABLE"),
            Self::Busy => (429, "QUOTA_EXCEEDED"),
            Self::Denied => (403, "SCOPE_DENIED"),
            Self::Invalid => (400, "INVALID_REQUEST"),
        };
        market::fail(status, code)
    }
}
type Params = HashMap<String, String>;
type Reply = Result<Json<Value>, Failure>;
fn page(mut items: Vec<Value>) -> Value {
    let next = (items.len() > 100).then(|| items[99]["id"].clone());
    items.truncate(100);
    json!({"items":items,"next":next})
}
fn template() -> Value {
    json!({"source":include_str!("../../../../strategy-runtime/examples/average.py"),"manifest":{"sdk":1,"instruments":["BTC/EUR"],"timeframe":"1m","history":3,"indicators":[{"name":"sma","period":3}],"schema":{"size":"decimal"}},"parameters":{"size":"10"}})
}
async fn read(
    State(s): State<App>,
    path: MatchedPath,
    Path(p): Path<Params>,
    Query(query): Query<Params>,
) -> Reply {
    let after = query.get("after").map(String::as_str).unwrap_or_default();
    if query.len() > 1
        || (!query.is_empty()
            && (!matches!(path.as_str(), ROOT | VERSIONS) || Uuid::parse_str(after).is_err()))
    {
        return Err(Failure::Invalid);
    }
    Ok(Json(match path.as_str() {
        SDK => {
            json!({"sdk":1,"source":include_str!("../../../../strategy-runtime/sdk/__init__.py"),"class":"Plan","imports":["sdk"],"template":template(),"types":["integer","number","boolean","decimal","string"],"max_source_bytes":65536})
        }
        TEMPLATES => json!({"items":[template()]}),
        ROOT => page(s.db.strategies(after).await.map_err(Repo::from)?),
        ONE | DRAFT => s.db.strategy(&p["id"]).await?,
        VERSIONS => page(s.db.versions(&p["id"], after).await.map_err(Repo::from)?),
        VERSION => s.db.strategy_version(&p["id"], &p["version"]).await?,
        _ => return Err(Failure::Invalid),
    }))
}
fn field<'a>(body: &'a Value, key: &str, max: usize) -> Result<&'a str, Failure> {
    body[key]
        .as_str()
        .filter(|s| s.len() <= max)
        .ok_or(Failure::Invalid)
}
fn content(body: &Value) -> Result<Value, Failure> {
    let source = field(body, "source", 65536)?;
    if !body["manifest"].is_object()
        || !body["parameters"].is_object()
        || body["manifest"].to_string().len() + body["parameters"].to_string().len() > 8192
    {
        return Err(Failure::Invalid);
    }
    Ok(json!({"source":source,"manifest":body["manifest"],"parameters":body["parameters"]}))
}
async fn write(
    State(s): State<App>,
    identity: Option<Extension<agent_api::Identity>>,
    method: Method,
    path: MatchedPath,
    Path(p): Path<Params>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Reply {
    let route = path.as_str();
    let id = p.get("id").map(String::as_str).unwrap_or_default();
    let operator = identity.is_none();
    let actor = identity
        .as_ref()
        .map_or_else(|| "operator".to_string(), |i| i.client.clone());
    if let Some(Extension(identity)) = &identity {
        let Some((client, _, _, _, rights, _)) =
            s.db.identify(&identity.fingerprint, now())
                .await
                .map_err(Repo::from)?
        else {
            return Err(Failure::Denied);
        };
        if client != identity.client || !allowed(rights, route, method.as_str()) {
            return Err(Failure::Denied);
        }
    }
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .ok_or(Failure::Invalid)?;
    let r = Request {
        actor,
        operation: format!("{method} {route}"),
        key: key.to_string(),
        digest: digest(&json!([id, body]).to_string()),
        now: now(),
    };
    if let Some(result) = s.db.replay_strategy(&r).await? {
        return Ok(Json(result));
    }
    let rev = if route == ROOT {
        0
    } else {
        body["expected_revision"]
            .as_i64()
            .filter(|i| *i > 0)
            .ok_or(Failure::Invalid)?
    };
    let name = || {
        field(&body, "name", 100).and_then(|n| {
            if n.trim().is_empty() {
                Err(Failure::Invalid)
            } else {
                Ok(n.trim().to_owned())
            }
        })
    };
    let description = || {
        if body.get("description").is_none() {
            Ok(String::new())
        } else {
            field(&body, "description", 500).map(str::to_owned)
        }
    };
    let (fields, change) = match route {
        ROOT => (
            "name description source manifest parameters",
            Change::Create {
                name: name()?,
                description: description()?,
                content: content(&body)?,
                parent_version: None,
            },
        ),
        DRAFT => (
            "expected_revision source manifest parameters",
            Change::Draft(content(&body)?),
        ),
        ONE if method == Method::DELETE => ("expected_revision", Change::Archive),
        ONE => (
            "expected_revision name description favorite active_version",
            Change::Metadata {
                name: name()?,
                description: description()?,
                favorite: body["favorite"].as_bool().ok_or(Failure::Invalid)?,
                active_version: serde_json::from_value(
                    body.get("active_version").ok_or(Failure::Invalid)?.clone(),
                )
                .map_err(|_| Failure::Invalid)?,
            },
        ),
        COPY => {
            let parent_version = body
                .get("version_id")
                .map(|_| field(&body, "version_id", 36).map(str::to_owned))
                .transpose()?;
            let draft = match &parent_version {
                Some(v) => content(&s.db.strategy_version(id, v).await?)?,
                None => s.db.strategy(id).await?["draft"].clone(),
            };
            (
                "expected_revision name description version_id",
                Change::Create {
                    name: name()?,
                    description: description()?,
                    content: draft,
                    parent_version,
                },
            )
        }
        CHECK => {
            if body.as_object().map(|b| b.len()) != Some(1) {
                return Err(Failure::Invalid);
            }
            let draft = s.db.strategy(id).await?;
            if draft["revision"] != rev {
                return Err(Repo::Stale.into());
            }
            if draft["archived"] == 1 {
                return Err(Repo::Archived.into());
            }
            (
                "expected_revision",
                Change::Validate(runtime::validate(&draft, &r.actor).await?),
            )
        }
        VERSIONS => (
            "expected_revision validation_id hash comment",
            Change::Publish {
                validation_id: field(&body, "validation_id", 36)?.into(),
                hash: field(&body, "hash", 64)?.into(),
                comment: field(&body, "comment", 500)?.into(),
            },
        ),
        _ => return Err(Failure::Invalid),
    };
    if body
        .as_object()
        .ok_or(Failure::Invalid)?
        .keys()
        .any(|k| !fields.split_whitespace().any(|f| f == k))
    {
        return Err(Failure::Invalid);
    }
    let result = s.db.change_strategy(&r, id, rev, change).await?;
    if operator
        && s.db
            .audit(storage::Event {
                timestamp_ms: now(),
                request_id: Uuid::new_v4().to_string(),
                actor: Some("operator".into()),
                operation: format!("{method} {}", route.replace("{id}", id)),
                status: 200,
                reason: None,
                correlation: None,
            })
            .await
            .is_err()
    {
        tracing::warn!("strategy operator audit unavailable");
    }
    Ok(Json(result))
}
