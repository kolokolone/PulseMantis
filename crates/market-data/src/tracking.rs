use crate::{Feeds, ingestion::now};
use exchanges::ExchangeRegistry;
use serde::Serialize;
use std::{collections::HashMap, sync::Arc, time::Duration};
use storage::{Storage, Watch};
#[cfg(test)]
mod tests;
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
    time::sleep,
};

#[derive(Clone, Copy, Serialize)]
pub struct FeedState {
    pub status: &'static str,
    pub event_ms: Option<i64>,
}
impl FeedState {
    fn pending(status: &'static str) -> Self {
        Self {
            status,
            event_ms: None,
        }
    }
}
struct Worker {
    task: JoinHandle<()>,
    state: watch::Receiver<FeedState>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
pub struct Tracking(Mutex<HashMap<String, Worker>>);
impl Tracking {
    pub async fn state(&self, id: &str) -> FeedState {
        let workers = self.0.lock().await;
        let Some(worker) = workers.get(id) else {
            return FeedState::pending("CONNECTING");
        };
        if worker.task.is_finished() {
            return FeedState::pending("INTERRUPTED");
        }
        let mut state = *worker.state.borrow();
        if state.event_ms.is_some_and(|t| t.abs_diff(now()) > 10000) {
            state.status = "STALE"
        }
        state
    }
    /// Serialize reloads so a slow request cannot reinstate a deleted watch.
    pub async fn reload(
        &self,
        db: &Storage,
        registry: &Arc<ExchangeRegistry>,
        feeds: &Arc<Feeds>,
    ) -> Result<(), &'static str> {
        let mut workers = self.0.lock().await;
        let rows = db.watches().await.map_err(|_| "STORAGE_UNAVAILABLE")?;
        workers.retain(|id, w| !w.task.is_finished() && rows.iter().any(|r| &r.id == id));
        for row in rows {
            workers.entry(row.id.clone()).or_insert_with(|| {
                let (tx, state) = watch::channel(FeedState::pending("CONNECTING"));
                let task =
                    tokio::spawn(track(db.clone(), registry.clone(), feeds.clone(), row, tx));
                Worker { task, state }
            });
        }
        Ok(())
    }
}

async fn track(
    db: Storage,
    registry: Arc<ExchangeRegistry>,
    feeds: Arc<Feeds>,
    row: Watch,
    tx: watch::Sender<FeedState>,
) {
    let mut next = row.next_ms;
    loop {
        let mut delay = 15;
        let result = feeds
            .subscribe(
                db.clone(),
                &registry,
                row.venue.clone(),
                row.symbol.clone(),
                row.timeframe.clone(),
            )
            .await;
        match result {
            Err(code) => {
                tx.send_replace(FeedState::pending(code));
            }
            Ok(mut rx) => {
                while let Ok(update) = rx.recv().await {
                    tx.send_replace(FeedState {
                        status: update.status,
                        event_ms: update.event_ms,
                    });
                    if let Some(bar) = update.bar {
                        // Only move the cursor after the feed has committed all preceding bars.
                        let cursor = if update.closed {
                            bar.close_ms + 1
                        } else {
                            bar.open_ms
                        };
                        if cursor > next {
                            if db.advance_watch(&row.id, cursor).await.is_err() {
                                tx.send_replace(FeedState::pending("STORAGE_UNAVAILABLE"));
                                break;
                            }
                            next = cursor;
                        }
                    }
                }
                if tx.borrow().status == "READY" {
                    tx.send_replace(FeedState::pending("DISCONNECTED"));
                }
            }
        }
        if let Ok(until) = db.cooldown(&row.venue).await {
            delay = delay.max((until.saturating_sub(now()).max(0) as u64).div_ceil(1000));
        }
        sleep(Duration::from_secs(delay.min(86400))).await;
    }
}
