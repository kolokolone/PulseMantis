use super::*;
use serde::Deserialize;
use std::collections::HashSet;
const URL: &str =
    "https://data-api.binance.vision/api/v3/exchangeInfo?permissions=SPOT&showPermissionSets=false";
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Catalog {
    symbols: Vec<Symbol>,
    #[serde(rename = "rateLimits", default)]
    limits: Vec<quota::Limit>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Symbol {
    symbol: String,
    base_asset: String,
    quote_asset: String,
    status: String,
    is_spot_trading_allowed: bool,
    order_types: Vec<String>,
    filters: Vec<Value>,
}

fn amount(filter: &Value, field: &str) -> Result<Decimal> {
    let parsed = match &filter[field] {
        Value::String(raw) => Decimal::from_str_exact(raw).ok(),
        Value::Number(number) => number
            .as_u64()
            .map(Decimal::from)
            .or_else(|| number.to_string().parse::<Decimal>().ok()),
        _ => None,
    };
    parsed
        .filter(|n| !n.is_sign_negative())
        .ok_or(Error::InvalidResponse)
}
fn rules(filters: &[Value]) -> Result<Vec<MarketRule>> {
    let mut result = Vec::new();
    for f in filters {
        let minutes = f["avgPriceMins"].as_u64();
        let mut band = |kind: &str, low: &str, high: &str| -> Result<()> {
            let min = amount(f, low)?;
            let max = amount(f, high)?;
            if min > max || minutes.is_none() {
                return Err(Error::InvalidResponse);
            }
            result.push(MarketRule {
                kind: kind.into(),
                min: Some(min),
                max: Some(max),
                increment: None,
                average_minutes: minutes,
                market_min: None,
                market_max: None,
            });
            Ok(())
        };
        let filter = f["filterType"].as_str().ok_or(Error::InvalidResponse)?;
        let limit = |kind: &str, value: Decimal| -> MarketRule {
            MarketRule {
                kind: kind.into(),
                average_minutes: None,
                market_min: None,
                market_max: None,
                min: None,
                max: Some(value),
                increment: None,
            }
        };
        match filter {
            "MAX_NUM_ORDERS" => {
                result.push(limit("max_orders", amount(f, "maxNumOrders")?));
                continue;
            }
            "MAX_NUM_ALGO_ORDERS" => {
                result.push(limit("max_algo_orders", amount(f, "maxNumAlgoOrders")?));
                continue;
            }
            "MAX_NUM_ICEBERG_ORDERS" => {
                result.push(limit(
                    "max_iceberg_orders",
                    amount(f, "maxNumIcebergOrders")?,
                ));
                continue;
            }
            "MAX_NUM_ORDER_LISTS" => {
                result.push(limit("max_order_lists", amount(f, "maxNumOrderLists")?));
                continue;
            }
            "MAX_NUM_ORDER_AMENDS" => {
                result.push(limit("max_order_amends", amount(f, "maxNumOrderAmends")?));
                continue;
            }
            "ICEBERG_PARTS" => {
                let value = if f.get("limit").is_some() {
                    amount(f, "limit")?
                } else {
                    amount(f, "maxParts")?
                };
                result.push(limit("iceberg_parts", value));
                continue;
            }
            "MAX_POSITION" => {
                result.push(limit("max_position", amount(f, "maxPosition")?));
                continue;
            }
            "TRAILING_DELTA" => {
                for (kind, low, high) in [
                    (
                        "trailing_delta_above",
                        "minTrailingAboveDelta",
                        "maxTrailingAboveDelta",
                    ),
                    (
                        "trailing_delta_below",
                        "minTrailingBelowDelta",
                        "maxTrailingBelowDelta",
                    ),
                ] {
                    let min = amount(f, low)?;
                    let max = amount(f, high)?;
                    if min > max {
                        return Err(Error::InvalidResponse);
                    }
                    result.push(MarketRule {
                        kind: kind.into(),
                        average_minutes: minutes,
                        market_min: None,
                        market_max: None,
                        min: Some(min),
                        max: Some(max),
                        increment: None,
                    });
                }
                continue;
            }
            _ => {}
        }
        let (kind, min, max, step) = match filter {
            "PERCENT_PRICE" => {
                band("price_multiplier", "multiplierDown", "multiplierUp")?;
                continue;
            }
            "PERCENT_PRICE_BY_SIDE" => {
                band("bid_multiplier", "bidMultiplierDown", "bidMultiplierUp")?;
                band("ask_multiplier", "askMultiplierDown", "askMultiplierUp")?;
                continue;
            }
            "PRICE_FILTER" => ("price", "minPrice", Some("maxPrice"), Some("tickSize")),
            "LOT_SIZE" => ("quantity", "minQty", Some("maxQty"), Some("stepSize")),
            "MARKET_LOT_SIZE" => (
                "market_quantity",
                "minQty",
                Some("maxQty"),
                Some("stepSize"),
            ),
            "MIN_NOTIONAL" => ("notional", "minNotional", None, None),
            "NOTIONAL" => ("notional", "minNotional", Some("maxNotional"), None),
            _ => continue,
        };
        result.push(MarketRule {
            kind: kind.into(),
            average_minutes: minutes,
            market_min: f["applyMinToMarket"]
                .as_bool()
                .or(f["applyToMarket"].as_bool()),
            market_max: f["applyMaxToMarket"].as_bool(),
            min: Some(amount(f, min)?),
            max: max.map(|k| amount(f, k)).transpose()?,
            increment: step.map(|k| amount(f, k)).transpose()?,
        });
    }
    Ok(result)
}

fn parse(bytes: &[u8], spot: &Spot) -> Result<Vec<Listing>> {
    let data: Catalog = serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
    let mut seen = HashSet::new();
    let mut listings = Vec::new();
    for row in data
        .symbols
        .into_iter()
        .filter(|s| s.is_spot_trading_allowed)
    {
        if [&row.symbol, &row.base_asset, &row.quote_asset, &row.status]
            .iter()
            .any(|s| s.trim().is_empty())
            || !seen.insert(row.symbol.clone())
        {
            return Err(Error::InvalidResponse);
        }
        listings.push(Listing {
            instrument: Instrument {
                venue: VenueId(VENUE.into()),
                environment: Environment::Public,
                symbol: row.symbol,
                base: row.base_asset,
                quote: row.quote_asset,
            },
            status: row.status,
            order_types: row.order_types,
            rules: rules(&row.filters)?,
        });
    }
    if listings.is_empty() {
        return Err(Error::InvalidResponse);
    }
    spot.quota.lock().unwrap().configure(data.limits)?;
    Ok(listings)
}

#[async_trait]
impl InstrumentCatalog for Spot {
    async fn instruments(&self) -> Result<Vec<Listing>> {
        let bytes = self.fetch(self.client.get(URL), MAX_BYTES, 20).await?;
        let spot = self.clone();
        tokio::task::spawn_blocking(move || parse(&bytes, &spot))
            .await
            .map_err(|_| Error::Unavailable)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn side_specific_price_bands_and_notional() {
        let bands = json!({"filterType":"PERCENT_PRICE_BY_SIDE","avgPriceMins":5,
            "bidMultiplierDown":"0.8","bidMultiplierUp":"1.3","askMultiplierDown":"0.75","askMultiplierUp":"1.4"});
        let notional = json!({"filterType":"NOTIONAL","minNotional":"5","maxNotional":"50","applyMinToMarket":true,"applyMaxToMarket":false,"avgPriceMins":0});
        let parsed = rules(&[bands, notional]).unwrap();
        assert_eq!(parsed[0].kind, "bid_multiplier");
        assert_eq!(parsed[1].min, Some(Decimal::new(75, 2)));
        assert_eq!(parsed[1].average_minutes, Some(5));
        assert_eq!(
            (parsed[2].market_min, parsed[2].market_max),
            (Some(true), Some(false))
        );
        assert!(rules(&[json!({"filterType":"PERCENT_PRICE","multiplierDown":"1.5","multiplierUp":"1","avgPriceMins":1})]).is_err());
    }
    #[test]
    fn complementary_filters() {
        let filters = vec![
            json!({"filterType":"MAX_NUM_ORDERS","maxNumOrders":200}),
            json!({"filterType":"MAX_NUM_ORDER_LISTS","maxNumOrderLists":20}),
            json!({"filterType":"MAX_NUM_ALGO_ORDERS","maxNumAlgoOrders":5}),
            json!({"filterType":"MAX_NUM_ORDER_AMENDS","maxNumOrderAmends":10}),
            json!({"filterType":"MAX_NUM_ICEBERG_ORDERS","maxNumIcebergOrders":10}),
            json!({"filterType":"ICEBERG_PARTS","limit":100}),
            json!({"filterType":"ICEBERG_PARTS","maxParts":10}),
            json!({"filterType":"MAX_POSITION","maxPosition":"1000.5"}),
            json!({"filterType":"TRAILING_DELTA",
                "minTrailingAboveDelta":10,"maxTrailingAboveDelta":2000,
                "minTrailingBelowDelta":10,"maxTrailingBelowDelta":2000}),
        ];
        let parsed = rules(&filters).unwrap();
        let kinds: Vec<_> = parsed.iter().map(|r| r.kind.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "max_orders",
                "max_order_lists",
                "max_algo_orders",
                "max_order_amends",
                "max_iceberg_orders",
                "iceberg_parts",
                "iceberg_parts",
                "max_position",
                "trailing_delta_above",
                "trailing_delta_below"
            ]
        );
        assert_eq!(parsed[0].max, Some(Decimal::new(200, 0)));
        assert_eq!(parsed[5].max, Some(Decimal::new(100, 0)));
        assert_eq!(parsed[7].max, Some(Decimal::new(10005, 1)));
        assert_eq!(
            (parsed[8].min, parsed[8].max, parsed[8].average_minutes),
            (Some(Decimal::new(10, 0)), Some(Decimal::new(2000, 0)), None)
        );
        assert!(
            rules(&[json!({"filterType":"TRAILING_DELTA","minTrailingAboveDelta":10,"maxTrailingAboveDelta":5,"minTrailingBelowDelta":1,"maxTrailingBelowDelta":2})]).is_err()
        );
        assert!(rules(&[json!({"filterType":"MAX_POSITION","maxPosition":"-1"})]).is_err());
    }
    #[test]
    fn exact_and_unique() {
        let row = json!({"symbol":"AAABBB","baseAsset":"AAA","quoteAsset":"BBB","isSpotTradingAllowed":true,"orderTypes":["LIMIT"],"status":"TRADING","filters":[{"filterType":"PRICE_FILTER","minPrice":"0.00000001","maxPrice":"10000","tickSize":"0.00000001"}]});
        let spot = Binance::new().unwrap().spot;
        let decode = |items: Value| {
            parse(json!({"symbols":items,"rateLimits":[{"rateLimitType":"REQUEST_WEIGHT","interval":"MINUTE","intervalNum":1,"limit":6000}]}).to_string().as_bytes(),&spot)
        };
        let listing = decode(json!([row])).unwrap();
        assert_eq!(listing[0].rules[0].increment, Some(Decimal::new(1, 8)));
        assert!(decode(json!([row, row])).is_err());
        let mut broken = row;
        broken["filters"][0]["tickSize"] = json!("-1");
        assert!(decode(json!([broken])).is_err());
    }
    #[tokio::test]
    #[ignore = "explicit public network test"]
    async fn public_catalog() {
        let rows = Binance::new()
            .unwrap()
            .build(Environment::Public, &json!({}))
            .unwrap()
            .catalog
            .unwrap()
            .instruments()
            .await
            .unwrap();
        println!("{} spot instruments", rows.len());
        assert!(rows.iter().any(|r| !r.rules.is_empty()))
    }
}
