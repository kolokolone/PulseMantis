use super::*;
#[test]
fn typed_intentions_and_correlation() {
    let req = synthetic::request(&template(), "v").unwrap();
    let mut reply = json!({"protocol":1,"sdk":1,"runtime":"3.13.18","run_id":"v","result":{"callbacks":4,"state":{"version":1,"run_id":"v","data":{}},"intentions":[{"instrument":"BTC/EUR","side":"BUY","kind":"LIMIT","quantity":"1","limit":"123.45","reason":"test"}]}});
    assert_eq!(check(&req, &reply), Some(Value::Null));
    for (field, bad) in [
        ("quantity", json!("NaN")),
        ("limit", json!("-1")),
        ("instrument", json!("OTHER")),
        ("amount", json!("1")),
        ("quantity", json!(1.25)),
        ("side", json!("SHORT")),
    ] {
        let mut invalid = reply.clone();
        invalid["result"]["intentions"][0][field] = bad;
        assert_ne!(check(&req, &invalid), Some(Value::Null));
    }
    reply["run_id"] = json!("other");
    assert!(check(&req, &reply).is_none());
    reply["run_id"] = json!("v");
    reply["result"]["state"]["version"] = json!(2);
    assert!(check(&req, &reply).is_none());
    reply["result"]["state"]["version"] = json!(1);
    reply["result"]["state"]["data"]["x"] = json!("x".repeat(8192));
    assert!(check(&req, &reply).is_none());
}
#[test]
fn synthetic_warmup_and_manifest() {
    let mut sample = template();
    let req = synthetic::request(&sample, "r").unwrap();
    assert_eq!(req["events"][0]["history"], json!([]));
    assert_eq!(req["events"][1]["series"][0]["value"], 101.0);
    sample["manifest"]["history"] = json!(1);
    let req = synthetic::request(&sample, "r").unwrap();
    assert_eq!(req["events"][1]["series"][0]["status"], "WARMING_UP");
    assert!(req["events"][1]["series"][0]["value"].is_null());
    sample["parameters"]["size"] = json!(42);
    assert!(synthetic::request(&sample, "r").is_err());
}
#[test]
fn manifest_issues_identify_the_field() {
    let mut sample = template();
    sample["manifest"]["timeframe"] = json!("forever");
    let issue = synthetic::request(&sample, "r").unwrap_err();
    assert_eq!(issue.field, "timeframe");
    let mut sample = template();
    sample["manifest"]["history"] = json!(0);
    let issue = synthetic::request(&sample, "r").unwrap_err();
    assert_eq!(issue.field, "history");
    let mut sample = template();
    sample["manifest"]["schema"]["size"] = json!("ratio");
    let issue = synthetic::request(&sample, "r").unwrap_err();
    assert_eq!(issue.field, "schema.size");
    let mut sample = template();
    sample["parameters"]["size"] = json!(42);
    let issue = synthetic::request(&sample, "r").unwrap_err();
    assert_eq!(issue.field, "parameters.size");
    let mut sample = template();
    sample["manifest"]["indicators"] = json!([{"name":"ema","period":3}]);
    assert!(synthetic::request(&sample, "r").is_ok());
    sample["manifest"]["indicators"] = json!([{"name":"not_available","period":3}]);
    let issue = synthetic::request(&sample, "r").unwrap_err();
    assert_eq!(issue.field, "indicators");
}
