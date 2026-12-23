//! Connector contract harness. Compiled only by cargo test.
use super::*;
use async_trait::async_trait;
use domain::{Candle, Decimal, Environment, Instrument, Listing, VenueId, interval_ms};
use exchanges::Result as ExchangeResult;
use exchanges::{
    Descriptor, Error, Factory, HistoricalDataProvider, InstrumentCatalog, MarketDataProvider,
    MarketEvent, Page, Providers, Subscription,
};
use std::time::Duration;

mod replay;
struct Fixture(Descriptor);
#[derive(Clone)]
struct Source(String);
struct Stream(i64);
impl Factory for Fixture {
    fn descriptor(&self) -> &Descriptor {
        &self.0
    }
    fn build(&self, env: Environment, config: &Value) -> ExchangeResult<Providers> {
        if env != Environment::Public || config != &json!({}) {
            return Err(Error::InvalidConfiguration);
        }
        let source = Source(self.0.venue_id.0.clone());
        let streams = self.0.data.iter().any(|k| k == "kline_stream");
        Ok(Providers {
            catalog: Some(Box::new(source.clone())),
            market: streams.then(|| Box::new(source.clone()) as Box<dyn MarketDataProvider>),
            history: streams.then(|| Box::new(source) as Box<dyn HistoricalDataProvider>),
            account: None,
            execution: None,
        })
    }
}
fn candle(t: i64, step: i64) -> Candle {
    let price = Decimal::new(12345, 2);
    Candle {
        open_ms: t,
        close_ms: t + step - 1,
        open: price,
        close: price,
        high: price,
        low: price,
        volume: Decimal::ONE,
        trades: Some(1),
        quote_volume: None,
        taker_quote: None,
        taker_base: None,
    }
}
#[async_trait]
impl InstrumentCatalog for Source {
    async fn instruments(&self) -> ExchangeResult<Vec<Listing>> {
        if self.0 == "test-offline" {
            return Err(Error::Unavailable);
        }
        Ok(["BTCEUR", "ETHEUR", "LTCEUR"]
            .into_iter()
            .map(|symbol| Listing {
                instrument: Instrument {
                    venue: VenueId(self.0.clone()),
                    environment: Environment::Public,
                    symbol: symbol.into(),
                    base: symbol[..3].into(),
                    quote: "EUR".into(),
                },
                status: "TRADING".into(),
                order_types: vec!["MARKET".into(), "LIMIT".into()],
                rules: ["price", "quantity"]
                    .map(|kind| domain::MarketRule {
                        kind: kind.into(),
                        min: Some(Decimal::new(1, 4)),
                        increment: Some(Decimal::new(1, 4)),
                        max: None,
                        market_min: None,
                        market_max: None,
                        average_minutes: None,
                    })
                    .to_vec(),
            })
            .collect())
    }
}
#[async_trait]
impl HistoricalDataProvider for Source {
    async fn server_time_ms(&self) -> ExchangeResult<i64> {
        Ok(now() + 500)
    }
    async fn candles(
        &self,
        ins: &Instrument,
        frame: &str,
        start: i64,
        end: i64,
        cursor: Option<&str>,
    ) -> ExchangeResult<Page<Candle>> {
        if ins.venue.0 != self.0 || !matches!(frame, "1m" | "3m" | "5m") {
            return Err(Error::Unsupported);
        }
        if ins.symbol == "LTCEUR" {
            return Err(Error::RateLimited(120));
        }
        let step = interval_ms(frame).unwrap();
        let from = cursor
            .map(|s| {
                s.strip_prefix("page-")
                    .and_then(|v| v.parse::<i64>().ok())
                    .ok_or(Error::InvalidConfiguration)
            })
            .transpose()?
            .unwrap_or(start);
        let to = end.min(from + step * 7);
        let items = (from..to)
            .step_by(step as usize)
            .map(|t| candle(t, step))
            .collect();
        Ok(Page {
            items,
            next: (to < end).then(|| format!("page-{to}")),
        })
    }
}
#[async_trait]
impl MarketDataProvider for Source {
    async fn server_time_ms(&self) -> ExchangeResult<i64> {
        Ok(now() + 500)
    }
    async fn subscribe(
        &self,
        ins: &Instrument,
        frame: &str,
    ) -> ExchangeResult<Box<dyn Subscription>> {
        if ins.venue.0 != self.0 || !matches!(frame, "1m" | "3m" | "5m") {
            return Err(Error::Unsupported);
        }
        Ok(Box::new(Stream(interval_ms(frame).unwrap())))
    }
}
#[async_trait]
impl Subscription for Stream {
    async fn next(&mut self) -> ExchangeResult<MarketEvent> {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let time = now();
        Ok(MarketEvent::Bar {
            bar: candle(time - time % self.0, self.0),
            closed: false,
            event_ms: time,
        })
    }
}

#[tokio::test]
#[ignore = "Dedicated loopback Playwright harness with isolated databases"]
async fn test_venue_server() {
    assert_eq!(env::var("PM_CONTRACT_TEST").as_deref(), Ok("1"));
    let paper = env::var("PM_DISPOSABLE").as_deref() == Ok("1");
    if !paper {
        assert_eq!(setting("UI_BIND", ""), "127.0.0.1:18440");
        // Cargo starts this dedicated test executable inside crates/server.
        env::set_current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .unwrap();
    }
    let mut registry = exchanges::ExchangeRegistry::default();
    for (key, name, streams) in [
        ("test-a", "CI Alpha", true),
        ("test-b", "CI Beta", true),
        ("test-c", "CI Catalogue", false),
        ("test-offline", "CI Indisponible", false),
    ] {
        let mut data = vec!["instruments".into()];
        if streams {
            data.extend(["kline_stream".into(), "candles".into()]);
        }
        let fixture = Fixture(Descriptor {
            venue_id: VenueId(key.into()),
            name: name.into(),
            version: "test".into(),
            environments: vec![Environment::Public],
            modes: if streams {
                vec![domain::Mode::Backtest, domain::Mode::Paper]
            } else {
                vec![]
            },
            data,
            order_types: vec![],
            limits: if streams {
                if paper {
                    json!({"timeframes":["1m","3m","5m"]})
                } else {
                    json!({"timeframes":["3m","5m"]})
                }
            } else {
                json!({})
            },
            config_schema: json!({"type":"object","additionalProperties":false}),
            secret_fields: vec![],
        });
        registry.register(Box::new(fixture)).unwrap();
    }
    if paper {
        return serve(registry, std::path::Path::new("/data"))
            .await
            .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    serve(registry, dir.path()).await.unwrap()
}
