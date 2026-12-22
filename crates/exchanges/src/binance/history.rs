use super::*;
const API: &str = "https://data-api.binance.vision/api/v3";

fn parse(bytes: &[u8], start: i64, end: i64, step: i64) -> Result<Page<Candle>> {
    let rows: Vec<Vec<Value>> =
        serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
    if rows.len() > 1000 {
        return Err(Error::InvalidResponse);
    }
    let mut items = Vec::with_capacity(rows.len());
    let mut cursor = start;
    for row in rows {
        if row.len() != 12 {
            return Err(Error::InvalidResponse);
        }
        let price = |n: usize| {
            row[n]
                .as_str()
                .and_then(|s| Decimal::from_str_exact(s).ok())
                .ok_or(Error::InvalidResponse)
        };
        let bar = Candle {
            open_ms: row[0].as_i64().ok_or(Error::InvalidResponse)?,
            open: price(1)?,
            high: price(2)?,
            low: price(3)?,
            close: price(4)?,
            volume: price(5)?,
            close_ms: row[6].as_i64().ok_or(Error::InvalidResponse)?,
            quote_volume: Some(price(7)?),
            trades: Some(row[8].as_u64().ok_or(Error::InvalidResponse)?),
            taker_base: Some(price(9)?),
            taker_quote: Some(price(10)?),
        };
        if bar.open_ms < cursor || bar.close_ms >= end || !bar.valid(step) {
            return Err(Error::InvalidResponse);
        }
        cursor = bar.close_ms + 1;
        items.push(bar)
    }
    let next = (items.len() == 1000 && cursor < end).then(|| cursor.to_string());
    Ok(Page { items, next })
}

#[async_trait]
impl HistoricalDataProvider for Spot {
    async fn server_time_ms(&self) -> Result<i64> {
        let bytes = self
            .fetch(self.client.get(format!("{API}/time")), 4096, 1)
            .await?;
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["serverTime"].as_i64())
            .filter(|t| *t > 0)
            .ok_or(Error::InvalidResponse)
    }
    async fn candles(
        &self,
        instrument: &Instrument,
        timeframe: &str,
        from_ms: i64,
        to_ms: i64,
        cursor: Option<&str>,
    ) -> Result<Page<Candle>> {
        if instrument.venue.0 != VENUE || instrument.environment != Environment::Public {
            return Err(Error::Unsupported);
        }
        let start = cursor
            .map(str::parse::<i64>)
            .transpose()
            .map_err(|_| Error::InvalidConfiguration)?
            .unwrap_or(from_ms);
        let window = Window {
            venue: VENUE.into(),
            symbol: instrument.symbol.clone(),
            timeframe: timeframe.into(),
            from_ms: start,
            to_ms,
        };
        let step = window
            .step(to_ms, i64::MAX)
            .filter(|_| start >= from_ms)
            .ok_or(Error::InvalidConfiguration)?;
        let request = self.client.get(format!("{API}/klines")).query(&[
            ("symbol", instrument.symbol.as_str()),
            ("interval", timeframe),
            ("startTime", &start.to_string()),
            ("endTime", &(to_ms - 1).to_string()),
            ("limit", "1000"),
        ]);
        let bytes = self.fetch(request, 1024 * 1024, 2).await?;
        parse(&bytes, start, to_ms, step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_partial_invalid_and_duplicate_rows() {
        let r = json!([
            0, "1", "2", "0.1", "1.2", "7", 59999, "10", 2, "2", "4", "0"
        ]);
        let decode = |items: Value| parse(items.to_string().as_bytes(), 0, 60000, 60000);
        assert_eq!(decode(json!([r])).unwrap().items[0].trades, Some(2));
        assert!(decode(json!([r, r])).is_err());
        for (i, bad) in [
            (2, json!("1.1")),
            (3, json!("0")),
            (5, json!("-1")),
            (6, json!(60000)),
            (9, json!("8")),
            (4, json!("NaN")),
        ] {
            let mut item = r.clone();
            item[i] = bad;
            assert!(decode(json!([item])).is_err())
        }
    }
}
