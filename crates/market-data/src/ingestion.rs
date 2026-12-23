use crate::MAX_BARS;
use domain::Window;
use exchanges::{Error, ExchangeRegistry, HistoricalDataProvider};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use storage::Storage;
use tokio::time::sleep;

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("UTC")
        .as_millis() as i64
}
type Failure = (&'static str, i64);
const DB: Failure = ("STORAGE_UNAVAILABLE", 0);

pub(super) fn provider_error(error: Error) -> Failure {
    match error {
        Error::RateLimited(seconds) => (
            "RATE_LIMITED",
            now().saturating_add(
                i64::try_from(seconds)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1000),
            ),
        ),
        Error::InvalidResponse => ("INVALID_CANDLES", 0),
        Error::Unsupported => ("UNSUPPORTED", 0),
        _ => ("PROVIDER_UNAVAILABLE", 0),
    }
}
pub fn launch(
    db: Storage,
    registry: Arc<ExchangeRegistry>,
    id: String,
    w: Window,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let result = match registry.public_history(&w.venue) {
            Ok(provider) => ingest(&db, &id, &w, provider.as_ref()).await,
            Err(e) => Err(provider_error(e)),
        };
        let (error, retry) = match result {
            Ok(()) => (None, 0),
            Err((code, until)) => (Some(code), until),
        };
        if db.finish_import(&id, error, retry).await.is_err() {
            tracing::error!(%id,"failed to persist import result")
        }
    })
}

async fn ingest(
    db: &Storage,
    id: &str,
    w: &Window,
    provider: &dyn HistoricalDataProvider,
) -> Result<(), Failure> {
    let (key, instrument) = db
        .instrument(w, true)
        .await
        .map_err(|_| DB)?
        .ok_or(("INSTRUMENT_UNAVAILABLE", 0))?;
    let step = w.step(now(), MAX_BARS).ok_or(("INVALID_WINDOW", 0))?;
    let original = db.coverage(key, w, step).await.map_err(|_| DB)?;
    let mut received = original.received;
    if !db.progress(id, received).await.map_err(|_| DB)? || original.gaps.is_empty() {
        return Ok(());
    }
    let retry = db.cooldown(&w.venue).await.map_err(|_| DB)?;
    if retry > now() {
        return Err(("RATE_LIMITED", retry));
    }
    let server_time = provider.server_time_ms().await.map_err(provider_error)?;
    if w.to_ms > server_time {
        return Err(("UNFINISHED_CANDLE", 0));
    }
    // Bound fragmented repairs. Restarting the same range processes only outstanding gaps.
    let mut requests = 0;
    for gap in original.gaps {
        let mut cursor = None;
        let mut start = gap.from_ms;
        loop {
            if requests >= 100 {
                return Err(("PAGE_BUDGET", 0));
            }
            let mut attempts = 0;
            let page = loop {
                if requests > 0 {
                    sleep(Duration::from_millis(250)).await
                }
                if !db.progress(id, received).await.map_err(|_| DB)? {
                    return Ok(());
                }
                requests += 1;
                match provider
                    .candles(
                        &instrument,
                        &w.timeframe,
                        gap.from_ms,
                        gap.to_ms,
                        cursor.as_deref(),
                    )
                    .await
                {
                    Ok(p) => break p,
                    Err(Error::Unavailable) if attempts < 2 && requests < 100 => {
                        attempts += 1;
                        sleep(Duration::from_millis(500 * attempts + (now() % 250) as u64)).await;
                    }
                    Err(e) => return Err(provider_error(e)),
                }
            };
            if !db.progress(id, received).await.map_err(|_| DB)? {
                return Ok(());
            }
            if !page.items.is_empty() {
                let page_window = Window {
                    from_ms: start,
                    to_ms: gap.to_ms,
                    ..w.clone()
                };
                db.save_page(key, &page_window, &page.items, now())
                    .await
                    .map_err(|_| ("CANDLE_WRITE_FAILED", 0))?;
                start = page.items.last().unwrap().close_ms + 1;
                received += page.items.len() as i64;
            }
            if page.next.is_none() {
                break;
            }
            if page.items.is_empty() || page.next == cursor || start >= gap.to_ms {
                return Err(("INVALID_CURSOR", 0));
            }
            cursor = page.next;
        }
    }
    let final_count = db.coverage(key, w, step).await.map_err(|_| DB)?.received;
    db.progress(id, final_count).await.map_err(|_| DB)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
