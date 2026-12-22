use super::*;
use domain::{Candle, Decimal, Environment, Instrument, Listing, VenueId};
use exchanges::Page;
use std::sync::Mutex;

pub(crate) struct History {
    pub(crate) calls: Mutex<Vec<(i64, i64)>>,
    pub(crate) empty: bool,
}

pub(crate) fn candle(t: i64) -> Candle {
    Candle {
        open_ms: t,
        close_ms: t + 59999,
        low: Decimal::ONE,
        high: Decimal::ONE,
        open: Decimal::ONE,
        close: Decimal::ONE,
        volume: Decimal::ZERO,
        trades: None,
        quote_volume: None,
        taker_base: None,
        taker_quote: None,
    }
}
#[async_trait::async_trait]
impl HistoricalDataProvider for History {
    async fn server_time_ms(&self) -> exchanges::Result<i64> {
        Ok(300000)
    }
    async fn candles(
        &self,
        instrument: &Instrument,
        timeframe: &str,
        start: i64,
        end: i64,
        cursor: Option<&str>,
    ) -> exchanges::Result<Page<Candle>> {
        assert_eq!(instrument.venue.0, "fixture");
        assert_eq!(timeframe, "1m");
        self.calls.lock().unwrap().push((start, end));
        let first = cursor.map(|v| v.parse().unwrap()).unwrap_or(start);
        let until = end.min(first + 120000);
        let items = if self.empty {
            vec![]
        } else {
            (first..until).step_by(60000).map(candle).collect()
        };
        Ok(Page {
            items,
            next: (!self.empty && until < end).then(|| until.to_string()),
        })
    }
}

#[tokio::test]
async fn repair_fetches_only_missing_ranges_and_never_interpolates() {
    let dir = tempfile::tempdir().unwrap();
    let db = Storage::open(dir.path()).await.unwrap();
    let window = Window {
        venue: "fixture".into(),
        symbol: "ABC".into(),
        timeframe: "1m".into(),
        from_ms: 0,
        to_ms: 300000,
    };
    let instrument = Instrument {
        venue: VenueId(window.venue.clone()),
        environment: Environment::Public,
        symbol: "ABC".into(),
        base: "A".into(),
        quote: "BC".into(),
    };
    let listing = Listing {
        instrument,
        status: "TRADING".into(),
        order_types: vec![],
        rules: vec![],
    };
    db.save_catalog("fixture", &[listing], now()).await.unwrap();
    db.start_command("fixture", "enable", "ENABLE", now())
        .await
        .unwrap();
    let (key, _) = db.instrument(&window, true).await.unwrap().unwrap();
    db.save_page(key, &window, &[candle(60000), candle(240000)], now())
        .await
        .unwrap();
    for (id, empty, status) in [
        ("incomplete", true, "INCOMPLETE"),
        ("repair", false, "DONE"),
        ("replay", false, "DONE"),
    ] {
        db.start_import(id, &window, now(), 5).await.unwrap();
        let provider = History {
            calls: Mutex::default(),
            empty,
        };
        ingest(&db, id, &window, &provider).await.unwrap();
        db.finish_import(id, None, 0).await.unwrap();
        let record = db.import(id).await.unwrap().unwrap();
        assert_eq!(record.status, status);
        assert_eq!(record.received, if empty { 2 } else { 5 });
        let calls = provider.calls.into_inner().unwrap();
        if id == "replay" {
            assert!(calls.is_empty())
        } else {
            assert_eq!(calls, [(0, 60000), (120000, 240000)])
        }
    }

    let mut extended = window.clone();
    extended.to_ms = 20 * 60000;
    let tail: Vec<_> = (6..20).map(|i| candle(i * 60000)).collect();
    db.save_page(key, &extended, &tail, now()).await.unwrap();
    let before = db.latest_indicators(key, "1m").await.unwrap().unwrap();
    assert_eq!(before["samples"], 14);
    assert!(before["sma"].is_null());
    db.save_page(key, &extended, &[candle(5 * 60000)], now())
        .await
        .unwrap();
    let repaired = db.latest_indicators(key, "1m").await.unwrap().unwrap();
    assert_eq!(repaired["samples"], 20);
    assert_eq!(repaired["sma"], 1.0);
    extended.from_ms = 19 * 60000;
    let (_, points) = db.series(key, &extended).await.unwrap();
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].sma, Some(1.0));
}
