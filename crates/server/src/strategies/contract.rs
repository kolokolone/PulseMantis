use super::*;
const OPS: &[(&str, &str, u8, &str)] = &[
    (SDK, "GET", 1, ""),
    (TEMPLATES, "GET", 1, ""),
    (ROOT, "GET", 1, ""),
    (ONE, "GET", 1, ""),
    (DRAFT, "GET", 1, ""),
    (VERSIONS, "GET", 1, ""),
    (VERSION, "GET", 1, ""),
    (ROOT, "POST", 2, "name source manifest parameters"),
    (COPY, "POST", 2, "expected_revision name"),
    (
        DRAFT,
        "PATCH",
        2,
        "expected_revision source manifest parameters",
    ),
    (CHECK, "POST", 4, "expected_revision"),
    (
        VERSIONS,
        "POST",
        2,
        "expected_revision validation_id hash comment",
    ),
];
pub fn allowed(rights: u8, path: &str, method: &str) -> bool {
    OPS.iter()
        .any(|&(p, m, b, _)| path == p && method == m && rights & b != 0)
}
pub fn scopes(rights: u8) -> Vec<&'static str> {
    ["strategies:read", "strategies:write", "strategies:validate"]
        .into_iter()
        .enumerate()
        .filter_map(|(i, s)| (rights & (1 << i) != 0).then_some(s))
        .collect()
}
pub fn extend_contract(paths: &mut serde_json::Map<String, Value>, rights: u8) {
    for &(path, method, bit, required) in OPS {
        if rights & bit == 0 {
            continue;
        }
        let mut params = vec![];
        for name in ["id", "version"] {
            if path.contains(&format!("{{{name}}}")) {
                params.push(json!({"in":"path","name":name,"required":true,"schema":{"type":"string","format":"uuid"}}))
            }
        }
        let mut op = json!({"description":scopes(bit)[0],"responses":{"200":{"description":"OK","content":{"application/json":{"schema":{"type":"object"}}}},"default":{"description":"Rejected","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}}}});
        let keys: &[&str] = match (path, method) {
            (ROOT | VERSIONS, "GET") | (TEMPLATES, _) => &["items"],
            (SDK, _) => &["sdk", "source", "template", "types"],
            (CHECK, _) => &[
                "validation_id",
                "valid",
                "revision",
                "hash",
                "runtime",
                "diagnostics",
                "duration_ms",
            ],
            (VERSION, _) => &[
                "id",
                "strategy_id",
                "source",
                "source_hash",
                "hash",
                "revision",
                "author",
                "created_ms",
                "comment",
                "draft_author",
                "manifest",
                "parameters",
                "validation",
                "sdk",
                "runtime",
                "indicator_version",
                "dependencies",
            ],
            (VERSIONS, _) => &[
                "id",
                "strategy_id",
                "source_hash",
                "hash",
                "revision",
                "author",
                "created_ms",
                "comment",
                "draft_author",
                "manifest",
                "parameters",
                "validation",
                "sdk",
                "runtime",
                "indicator_version",
                "dependencies",
            ],
            (ONE | DRAFT, "GET") => &[
                "id",
                "name",
                "author",
                "revision",
                "hash",
                "draft",
                "draft_author",
                "validation",
            ],
            _ => &["id", "revision", "hash"],
        };
        let mut properties = json!({});
        for key in keys {
            properties[*key] = match *key {
                "revision" | "sdk" | "duration_ms" | "created_ms" | "indicator_version" => {
                    json!({"type":"integer"})
                }
                "runtime" => json!({"type":"string","nullable":true}),
                "dependencies" => json!({"type":"object"}),
                "valid" => json!({"type":"boolean"}),
                "items" | "diagnostics" => json!({"type":"array","items":{"type":"object"}}),
                "types" => json!({"type":"array","items":{"type":"string"}}),
                "validation" => json!({"type":"object","nullable":true}),
                "draft" | "manifest" | "parameters" | "template" => json!({"type":"object"}),
                _ => json!({"type":"string"}),
            }
        }
        op["responses"]["200"]["content"]["application/json"]["schema"] =
            json!({"type":"object","required":keys,"properties":properties});
        if method != "GET" {
            params.push(json!({"in":"header","name":"Idempotency-Key","required":true,"schema":{"type":"string","format":"uuid"}}));
            let keys: Vec<_> = required.split_whitespace().collect();
            let mut fields = json!({});
            for key in &keys {
                fields[*key] = json!({"type":match *key{"expected_revision"=>"integer","manifest"|"parameters"=>"object",_=>"string"}})
            }
            if matches!(path, ROOT | COPY) {
                fields["description"] = json!({"type":"string","maxLength":500})
            }
            if path == COPY {
                fields["version_id"] = json!({"type":"string","format":"uuid"})
            }
            op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":{"type":"object","additionalProperties":false,"required":keys,"properties":fields}}}});
        } else if matches!(path, ROOT | VERSIONS) {
            params.push(
                json!({"in":"query","name":"after","schema":{"type":"string","format":"uuid"}}),
            );
        }
        op["parameters"] = json!(params);
        paths.entry(path).or_insert(json!({}))[method.to_ascii_lowercase()] = op;
    }
}
