use super::*;
use engine::{Driver, Snapshot};
use std::time::Duration;
use strategies::session::Session;

struct Worker {
    db: Storage,
    id: String,
    python: Session,
    last: Instant,
}
impl Worker {
    async fn sync(&mut self, done: usize) -> engine::Result<()> {
        loop {
            match self
                .db
                .replay_progress(&self.id, done)
                .await
                .map_err(|_| "STORAGE_UNAVAILABLE")?
                .as_str()
            {
                "RUNNING" => {
                    self.last = Instant::now();
                    return Ok(());
                }
                "PAUSED" => tokio::time::sleep(Duration::from_millis(150)).await,
                _ => return Err("CANCELLED"),
            }
        }
    }
}
impl Driver for Worker {
    async fn invoke(&mut self, event: Value) -> engine::Result<Vec<execution::Intent>> {
        self.python.callback(event).await
    }
    async fn checkpoint(&mut self, done: usize) -> engine::Result<()> {
        if done == 0 || self.last.elapsed() >= Duration::from_millis(50) {
            self.sync(done).await?;
        }
        Ok(())
    }
}
async fn execute(
    db: Storage,
    id: String,
    s: Snapshot,
    source: String,
    read_us: u128,
    expected: Value,
) -> engine::Result<()> {
    let before = Instant::now();
    let init = json!({"source":source,"instruments":s.markets.keys().collect::<Vec<_>>(),"parameters":s.plan.parameters,"seed":s.plan.seed});
    let python = Session::start(id.clone(), init).await?;
    let startup = before.elapsed().as_micros();
    let mut worker = Worker {
        db: db.clone(),
        id: id.clone(),
        python,
        last: Instant::now(),
    };
    let outcome = engine::run(&s, &mut worker).await?;
    let processed = outcome.metrics["processed"]
        .as_u64()
        .ok_or("INVALID_RESULT")? as usize;
    let result = json!({"events":outcome.events,"metrics":outcome.metrics});
    let hash = engine::hash(&result);
    if !expected.is_null() && expected != hash {
        return Err("REPLAY_DIVERGENCE");
    }
    let mut timing = json!(outcome.timing);
    timing["read_us"] = json!(read_us);
    timing["startup_us"] = json!(startup);
    loop {
        worker.sync(processed).await?;
        if db
            .finish_run(&id, &result, &hash, &timing, now())
            .await
            .map_err(|_| "STORAGE_UNAVAILABLE")?
        {
            return Ok(());
        }
    }
}
pub async fn launch(
    s: &App,
    id: String,
    snapshot: Snapshot,
    source: String,
    read_us: u128,
    expected: Value,
) {
    let db = s.db.clone();
    let mut handles = s.imports.lock().await;
    handles.retain(|h| !h.is_finished());
    // Keep CPU-heavy replay and serialization off the HTTP / market executor.
    // The transactional admission check limits this work to two active runs.
    let handle = tokio::runtime::Handle::current();
    let (guard, stop) = tokio::sync::oneshot::channel::<()>();
    let job = execute(db.clone(), id.clone(), snapshot, source, read_us, expected);
    let task = tokio::task::spawn_blocking(move || {
        handle.block_on(async {
            tokio::select! { _=stop=>Err("INTERRUPTED"), outcome=job=>outcome }
        })
    });
    handles.push(tokio::spawn(async move {
        let _guard = guard;
        let failed = match task.await {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(_) => "ENGINE_ERROR",
        };
        if db.fail_run(&id, failed, now()).await.is_err() {
            tracing::error!(run_id=%id,"backtest status unavailable")
        }
    }));
}
