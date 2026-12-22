use super::*;
use crate::ingestion::tests::{History, candle};
use domain::{Environment, Listing, VenueId};
use exchanges::{Error, Subscription};

struct Offline;
#[async_trait::async_trait]
impl MarketDataProvider for Offline {
    async fn server_time_ms(&self) -> exchanges::Result<i64> {
        Err(Error::Unavailable)
    }
    async fn subscribe(&self, _: &Instrument, _: &str) -> exchanges::Result<Box<dyn Subscription>> {
        Err(Error::Unavailable)
    }
}

#[tokio::test]
async fn missed_close_is_recovered_before_publishing_next_bar() {
    let folder = tempfile::tempdir().unwrap();
    let db = Storage::open(folder.path()).await.unwrap();
    let instrument = Instrument {
        venue: VenueId("fixture".into()),
        environment: Environment::Public,
        symbol: "ABC".into(),
        base: "A".into(),
        quote: "BC".into(),
    };
    let listing = Listing {
        instrument: instrument.clone(),
        status: "TRADING".into(),
        order_types: vec![],
        rules: vec![],
    };
    db.save_catalog("fixture", &[listing], now()).await.unwrap();
    db.start_command("fixture", "first", "ENABLE", now())
        .await
        .unwrap();
    let t = now() / 60000 * 60000 - 120000;
    let window = Window {
        venue: "fixture".into(),
        symbol: "ABC".into(),
        timeframe: "1m".into(),
        from_ms: t,
        to_ms: t + 120000,
    };
    let (key, _) = db.instrument(&window, true).await.unwrap().unwrap();
    let (tx, mut rx) = broadcast::channel(10);
    let mut feed = Feed {
        db: db.clone(),
        key,
        instrument,
        window: window.clone(),
        step: 60000,
        provider: Box::new(Offline),
        history: Box::new(History {
            calls: Mutex::default(),
            empty: false,
        }),
        tx,
        next_open: None,
        last_event: None,
    };
    let event = |ms, closed| MarketEvent::Bar {
        bar: candle(ms),
        closed,
        event_ms: now(),
    };
    feed.handle(event(t, false)).await.unwrap();
    assert!(!rx.recv().await.unwrap().closed);
    assert!(db.bars(key, &window).await.unwrap().is_empty());
    feed.handle(event(t + 60000, true)).await.unwrap();
    assert_eq!(rx.recv().await.unwrap().status, "RECOVERING");
    assert!(rx.recv().await.unwrap().closed);
    assert_eq!(
        db.bars(key, &window).await.unwrap(),
        vec![candle(t), candle(t + 60000)]
    );
    feed.handle(event(t + 60000, true)).await.unwrap();
    assert!(rx.try_recv().is_err());
    assert_eq!(
        feed.handle(MarketEvent::Bar {
            bar: candle(t),
            closed: true,
            event_ms: t
        })
        .await,
        Err("STALE")
    );
    feed.catch_up(t - 300000, t).await.unwrap();
    assert_eq!(db.inventory(key).await.unwrap()[0].rows_count, 7);
    feed.catch_up(t - 300000, t).await.unwrap();
    assert_eq!(db.inventory(key).await.unwrap()[0].revision, 7);
    assert_eq!(feed.failure(Error::RateLimited(120)).await, "RATE_LIMITED");
    assert_eq!(feed.session().await, "RATE_LIMITED");
    // A replay after a crash needs no network for committed bars.
    assert_eq!(feed.catch_up(t, t + 120000).await, Ok(()));
    assert_eq!(feed.catch_up(t - 360000, t).await, Err("RATE_LIMITED"));
    assert_eq!(db.cooldown("other").await.unwrap(), 0);
}
