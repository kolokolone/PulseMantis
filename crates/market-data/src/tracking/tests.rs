use super::*;
use crate::ingestion::tests::{History, candle};
use domain::{Environment, Instrument, Listing, VenueId};
use exchanges::{Descriptor, Factory, MarketDataProvider, MarketEvent, Providers, Subscription};
use storage::WatchRequest;
use tokio::{sync::broadcast, time::timeout};

struct Fixture(Descriptor, broadcast::Sender<i64>);
struct Provider(broadcast::Sender<i64>);
struct Socket(broadcast::Receiver<i64>);
impl Factory for Fixture {
    fn descriptor(&self) -> &Descriptor {
        &self.0
    }
    fn build(&self, env: Environment, _: &serde_json::Value) -> exchanges::Result<Providers> {
        assert_eq!(env, Environment::Public);
        Ok(Providers {
            catalog: None,
            market: Some(Box::new(Provider(self.1.clone()))),
            history: Some(Box::new(History {
                calls: Default::default(),
                empty: false,
            })),
            account: None,
            execution: None,
        })
    }
}
#[async_trait::async_trait]
impl MarketDataProvider for Provider {
    async fn server_time_ms(&self) -> exchanges::Result<i64> {
        Ok(now())
    }
    async fn subscribe(
        &self,
        ins: &Instrument,
        frame: &str,
    ) -> exchanges::Result<Box<dyn Subscription>> {
        assert_eq!(ins.venue.0, "fixture");
        assert_eq!(frame, "1m");
        Ok(Box::new(Socket(self.0.subscribe())))
    }
}
#[async_trait::async_trait]
impl Subscription for Socket {
    async fn next(&mut self) -> exchanges::Result<MarketEvent> {
        let t = self
            .0
            .recv()
            .await
            .map_err(|_| exchanges::Error::Unavailable)?;
        Ok(MarketEvent::Bar {
            bar: candle(t),
            closed: true,
            event_ms: now(),
        })
    }
}

#[tokio::test]
async fn shared_stream_recovers_gap_and_closes_after_last_subscriber() {
    let root = tempfile::tempdir().unwrap();
    let db = Storage::open(root.path()).await.unwrap();
    let id = VenueId("fixture".into());
    let instrument = Instrument {
        venue: id.clone(),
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
    let (events, _) = broadcast::channel(8);
    let mut registry = ExchangeRegistry::default();
    registry
        .register(Box::new(Fixture(
            Descriptor {
                venue_id: id,
                name: "test".into(),
                version: "1".into(),
                environments: vec![Environment::Public],
                modes: vec![],
                data: vec!["candles".into(), "kline_stream".into()],
                order_types: vec![],
                limits: serde_json::json!({"timeframes":["1m"]}),
                config_schema: Default::default(),
                secret_fields: vec![],
            },
            events.clone(),
        )))
        .unwrap();
    let registry = Arc::new(registry);
    let feeds = Arc::new(Feeds::default());
    let tracking = Tracking::default();
    let q = WatchRequest {
        venue: "fixture".into(),
        symbol: "ABC".into(),
        timeframe: "1m".into(),
        enabled: true,
    };
    let t = now() / 60000 * 60000 - 180000;
    db.change_watch("watch", &q, t).await.unwrap();
    let mut w = q.window().unwrap();
    w.from_ms = t;
    w.to_ms = t + 180000;
    let (key, _) = db.instrument(&w, true).await.unwrap().unwrap();
    // Crash between market commit and application cursor update.
    db.save_page(key, &w, &[candle(t)], now()).await.unwrap();
    timeout(Duration::from_secs(5), async {
        tracking.reload(&db, &registry, &feeds).await.unwrap();
        while events.receiver_count() == 0 {
            sleep(Duration::from_millis(5)).await
        }
        let ui = feeds
            .subscribe(
                db.clone(),
                &registry,
                q.venue.clone(),
                q.symbol.clone(),
                q.timeframe.clone(),
            )
            .await
            .unwrap();
        assert_eq!(events.receiver_count(), 1);
        drop(ui);
        events.send(t + 120000).unwrap();
        while db.watch_cursor(&w).await.unwrap() != Some(w.to_ms) {
            sleep(Duration::from_millis(5)).await
        }
        assert_eq!(tracking.state("watch").await.status, "READY");
        assert_eq!(
            db.bars(key, &w).await.unwrap(),
            vec![candle(t), candle(t + 60000), candle(t + 120000)]
        );
        db.start_command("fixture", "disable", "DISABLE", now())
            .await
            .unwrap();
        tracking.reload(&db, &registry, &feeds).await.unwrap();
        while events.receiver_count() != 0 {
            sleep(Duration::from_millis(5)).await
        }
        assert!(db.watches().await.unwrap().is_empty());
    })
    .await
    .unwrap();
}
