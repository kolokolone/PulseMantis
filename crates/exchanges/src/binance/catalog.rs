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
    let raw = filter[field].as_str().ok_or(Error::InvalidResponse)?;
    Decimal::from_str_exact(raw)
        .ok()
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
        let (kind, min, max, step) = match f["filterType"].as_str().ok_or(Error::InvalidResponse)? {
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
