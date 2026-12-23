use super::*;
use engine::{Driver, Snapshot};
use execution::{Intent, Market, Markets};

#[derive(Default)]
struct Trace(Vec<(i64, String)>);
impl Driver for Trace {
    async fn checkpoint(&mut self, _: usize) -> engine::Result<()> {
        Ok(())
    }
    async fn invoke(&mut self, event: Value) -> engine::Result<Vec<Intent>> {
        if event["callback"] != "on_bar" {
            return Ok(vec![]);
        }
        let t = event["now_ms"].as_i64().unwrap();
        let symbol = event["data"]["instrument"].as_str().unwrap();
        assert_eq!(event["data"]["close_ms"], t - 1);
        assert!(
            event["history"]
                .as_array()
                .unwrap()
                .iter()
                .all(|b| b["close_ms"].as_i64().unwrap() < t)
        );
        assert_eq!(event["series"].as_array().unwrap().len(), 2);
        self.0.push((t, symbol.into()));
        if t != 540000 {
            return Ok(vec![]);
        }
        Ok(vec![Intent {
            instrument: symbol.into(),
            side: "BUY".into(),
            kind: "MARKET".into(),
            quantity: Some("1".into()),
            amount: None,
            limit: None,
            reason: "test".into(),
        }])
    }
}
#[tokio::test]
async fn fixture_merges_simultaneous_closes_and_shares_cash() {
    let source = Source("test-a".into());
    let mut markets = Markets::new();
    for listing in source
        .instruments()
        .await
        .unwrap()
        .into_iter()
        .take(2)
        .rev()
    {
        let i = listing.instrument;
        let bars = source
            .candles(&i, "3m", 0, 720000, None)
            .await
            .unwrap()
            .items;
        markets.insert(
            format!("{}/{}", i.base, i.quote),
            Market {
                symbol: i.symbol,
                rules: listing.rules,
                order_types: listing.order_types,
                bars,
            },
        );
    }
    let dependencies = vec![engine::Dependency {
        name: "sma".into(),
        period: 2,
    }];
    let mut snapshot=Snapshot{
        markets, plan: serde_json::from_value(json!({
            "venue":"test-a","mode":"BACKTEST","strategy_id":"s","version_id":"v","timeframe":"3m",
            "from_ms":360000,"to_ms":720000,"warmup":2,"seed":0,"parameters":{},"benchmark":true,
            "currency":"EUR","risk":{"capital":"200","maker_bps":"0","taker_bps":"0","spread_bps":"0",
            "slippage_bps":"0","max_order":"200","max_exposure":"200","max_open":2,"max_per_hour":2,
            "max_loss":"100","max_drawdown":"1","participation":"1"}
        })).unwrap(),
        history:2,profiles:engine::profiles(&dependencies),dependencies,indicator_version:indicators::VERSION,
        connector:"test".into(),environment:"public".into(),market_type:"spot".into(),source_hash:String::new(),
        version_hash:String::new(),runtime:engine::PYTHON.into(),sdk:1,engine:engine::VERSION.into(),
        model:engine::MODEL.into(),dataset_hash:String::new(),catalog_ms:0
    };
    snapshot.dataset_hash = snapshot.dataset();
    assert!(snapshot.compatible());
    let mut trace = Trace::default();
    let result = engine::run(&snapshot, &mut trace).await.unwrap();
    assert_eq!(
        trace.0,
        [
            (540000, "BTC/EUR".into()),
            (540000, "ETH/EUR".into()),
            (720000, "BTC/EUR".into()),
            (720000, "ETH/EUR".into())
        ]
    );
    assert!(
        result
            .events
            .iter()
            .any(|e| e["payload"]["reason"] == "BUDGET")
    );
    assert_eq!(result.metrics["positions"]["BTC/EUR"], "1");
    assert_eq!(result.metrics["benchmark_reason"], "MULTI_INSTRUMENT");
    snapshot.profiles[0].bollinger_deviations = 3.;
    assert!(!snapshot.compatible());
}
