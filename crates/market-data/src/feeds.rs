use crate::ingestion::now;
use domain::{Candle, Instrument, Window, interval_ms};
use exchanges::{ExchangeRegistry, HistoricalDataProvider, MarketDataProvider, MarketEvent};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex, time::Duration};
use storage::Storage;
use tokio::{
    sync::broadcast,
    time::{sleep, timeout},
};

#[derive(Clone, Serialize)]
pub struct Update {
    pub indicators: Option<indicators::Values>,
    pub status: &'static str,
    pub bar: Option<Candle>,
    pub closed: bool,
    pub event_ms: Option<i64>,
}
impl Update {
    fn state(status: &'static str) -> Self {
        Self {
            indicators: None,
            status,
            bar: None,
            closed: false,
            event_ms: None,
        }
    }
}
type StreamMap = HashMap<(i64, String), broadcast::WeakSender<Update>>;
#[derive(Default)]
pub struct Feeds(Mutex<StreamMap>);

impl Feeds {
    pub async fn subscribe(
        &self,
        db: Storage,
        registry: &ExchangeRegistry,
        venue: String,
        symbol: String,
        timeframe: String,
    ) -> Result<broadcast::Receiver<Update>, &'static str> {
        let step = interval_ms(&timeframe).ok_or("INVALID_TIMEFRAME")?;
        if !registry.supports_interval(&venue, &timeframe) {
            return Err("UNSUPPORTED_INTERVAL");
        }
        let window = Window {
            venue,
            symbol,
            timeframe,
            from_ms: 0,
            to_ms: step,
        };
        if !enabled(&db, &window.venue).await {
            return Err("VENUE_DISABLED");
        }
        let (key, instrument) = db
            .instrument(&window, true)
            .await
            .map_err(|_| "STORAGE_UNAVAILABLE")?
            .ok_or("INSTRUMENT_UNAVAILABLE")?;
        let next_open = db
            .watch_cursor(&window)
            .await
            .map_err(|_| "STORAGE_UNAVAILABLE")?;
        let mut active = self.0.lock().unwrap();
        let id = (key, window.timeframe.clone());
        active.retain(|_, s| s.upgrade().is_some_and(|s| s.receiver_count() > 0));
        if let Some(tx) = active.get(&id).and_then(|s| s.upgrade()) {
            return Ok(tx.subscribe());
        }
        if active.len() >= storage::MAX_WATCHES as usize {
            return Err("FEED_LIMIT");
        }
        let provider = registry
            .public_market(&window.venue)
            .map_err(|_| "STREAM_UNAVAILABLE")?;
        let history = registry
            .public_history(&window.venue)
            .map_err(|_| "HISTORY_UNAVAILABLE")?;
        let (tx, rx) = broadcast::channel(16);
        active.insert(id, tx.downgrade());
        let feed = Feed {
            db,
            key,
            instrument,
            window,
            step,
            provider,
            history,
            tx,
            next_open,
            last_event: None,
        };
        tokio::spawn(feed.run());
        Ok(rx)
    }
}

async fn enabled(db: &Storage, venue: &str) -> bool {
    matches!(db.venue_status(venue).await,Ok((state,_)) if state=="ENABLED")
}
struct Feed {
    db: Storage,
    key: i64,
    instrument: Instrument,
    window: Window,
    step: i64,
    provider: Box<dyn MarketDataProvider>,
    history: Box<dyn HistoricalDataProvider>,
    tx: broadcast::Sender<Update>,
    next_open: Option<i64>,
    last_event: Option<i64>,
}
impl Feed {
    async fn run(mut self) {
        let mut delay = 1;
        loop {
            if self.tx.receiver_count() == 0 || !enabled(&self.db, &self.window.venue).await {
                break;
            }
            let tx = self.tx.clone();
            let outcome = tokio::select! {
            _=tx.closed()=>break,
            r=self.session()=>r
            };
            let _ = tx.send(Update::state(outcome));
            if !matches!(outcome, "DISCONNECTED" | "STALE") {
                break;
            }
            tokio::select! {_=tx.closed()=>break,_=sleep(Duration::from_secs(delay))=>{}}
            delay = (delay * 2).min(60);
        }
    }

    async fn available(&self) -> Result<(), &'static str> {
        match self.db.cooldown(&self.window.venue).await {
            Ok(until) if until > now() => Err("RATE_LIMITED"),
            Ok(_) => Ok(()),
            Err(_) => Err("STORAGE_UNAVAILABLE"),
        }
    }
    async fn failure(&self, err: exchanges::Error) -> &'static str {
        match crate::ingestion::provider_error(err) {
            ("RATE_LIMITED", until) => {
                match self.db.defer_stream(&self.window.venue, until).await {
                    Ok(()) => "RATE_LIMITED",
                    Err(_) => "STORAGE_UNAVAILABLE",
                }
            }
            _ => "DISCONNECTED",
        }
    }
    async fn session(&mut self) -> &'static str {
        if let Err(code) = self.available().await {
            return code;
        }
        let mut socket = match timeout(
            Duration::from_secs(30),
            self.provider
                .subscribe(&self.instrument, &self.window.timeframe),
        )
        .await
        {
            Ok(Ok(socket)) => socket,
            Ok(Err(e)) => return self.failure(e).await,
            Err(_) => return "DISCONNECTED",
        };
        loop {
            // A quiet instrument can go a whole bar without a trade update. The closing
            // frame of a 1m bar still arrives within a minute; keep the socket alive longer.
            let Ok(Ok(event)) = timeout(Duration::from_secs(90), socket.next()).await else {
                return "DISCONNECTED";
            };
            if !enabled(&self.db, &self.window.venue).await {
                return "VENUE_DISABLED";
            }
            if let Err(code) = self.handle(event).await {
                return code;
            }
        }
    }

    // A provisional bar never advances the durable timeline. A missed close is fetched
    // from the public history endpoint before the next period is announced.
    async fn handle(&mut self, event: MarketEvent) -> Result<(), &'static str> {
        let MarketEvent::Bar {
            bar,
            closed,
            event_ms,
        } = event
        else {
            return Err("INVALID_EVENT");
        };
        let time = now();
        if time.abs_diff(event_ms) > 10000 {
            return Err("STALE");
        }
        if !bar.valid(self.step)
            || event_ms < bar.open_ms
            || closed && (event_ms < bar.close_ms || bar.close_ms >= time)
        {
            return Err("INVALID_EVENT");
        }
        if self.last_event.is_some_and(|prev| prev > event_ms)
            || self.next_open.is_some_and(|next| bar.open_ms < next)
        {
            return Ok(());
        }
        if let Some(start) = self.next_open
            && start < bar.open_ms
        {
            self.catch_up(start, bar.open_ms).await?;
        }
        let indicators = if closed {
            let w = Window {
                from_ms: bar.open_ms,
                to_ms: bar.close_ms + 1,
                ..self.window.clone()
            };
            Some(
                self.db
                    .save_close(self.key, &w, &bar, time)
                    .await
                    .map_err(|_| "CANDLE_WRITE_FAILED")?,
            )
        } else {
            None
        };
        self.next_open = Some(if closed {
            bar.close_ms + 1
        } else {
            bar.open_ms
        });
        self.last_event = Some(event_ms);
        let _ = self.tx.send(Update {
            indicators,
            status: "READY",
            bar: Some(bar),
            closed,
            event_ms: Some(event_ms),
        });
        Ok(())
    }

    async fn catch_up(&self, start: i64, end: i64) -> Result<(), &'static str> {
        // A crash can leave committed bars ahead of the watch cursor.
        let window = Window {
            from_ms: start,
            to_ms: end,
            ..self.window.clone()
        };
        if (end - start) / self.step > crate::MAX_BARS {
            return Err("DATA_GAP");
        }
        let report = self
            .db
            .coverage(self.key, &window, self.step)
            .await
            .map_err(|_| "STORAGE_UNAVAILABLE")?;
        let Some(gap) = report.gaps.first() else {
            return Ok(());
        };
        let start = gap.from_ms;
        if (end - start) / self.step > 1000 {
            return Err("DATA_GAP");
        }
        let _ = self.tx.send(Update::state("RECOVERING"));
        let mut budget = 100;
        for gap in report.gaps {
            let mut cursor = None;
            let mut next = gap.from_ms;
            while next < gap.to_ms {
                if budget == 0 {
                    return Err("DATA_GAP");
                }
                budget -= 1;
                self.available().await?;
                let page = match self
                    .history
                    .candles(
                        &self.instrument,
                        &window.timeframe,
                        gap.from_ms,
                        gap.to_ms,
                        cursor.as_deref(),
                    )
                    .await
                {
                    Ok(page) => page,
                    Err(e) => return Err(self.failure(e).await),
                };
                if !enabled(&self.db, &window.venue).await {
                    return Err("VENUE_DISABLED");
                }
                let w = Window {
                    from_ms: next,
                    to_ms: gap.to_ms,
                    ..window.clone()
                };
                if page.items.is_empty() {
                    return Err("DATA_GAP");
                }
                for bar in &page.items {
                    if bar.open_ms != next || !bar.valid(self.step) || bar.close_ms >= gap.to_ms {
                        return Err("DATA_GAP");
                    }
                    next = bar.close_ms + 1;
                }
                self.db
                    .save_page(self.key, &w, &page.items, now())
                    .await
                    .map_err(|_| "CANDLE_WRITE_FAILED")?;
                if next < gap.to_ms && (page.next.is_none() || page.next == cursor) {
                    return Err("DATA_GAP");
                }
                cursor = page.next;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
