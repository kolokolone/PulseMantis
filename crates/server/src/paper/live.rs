use super::*;
use std::collections::HashMap;
use tokio::time::{Duration, sleep};

async fn persist(s: &App, r: Record, events: Vec<Value>, admission: bool) -> Result<()> {
    let req = Request {
        actor: "engine".into(),
        key: String::new(),
        action: "tick".into(),
        digest: String::new(),
        time: now(),
        fingerprint: None,
    };
    s.db.paper_commit(
        &req,
        Change {
            events,
            admission,
            ..Change::save(r)
        },
    )
    .await?;
    Ok(())
}
async fn fail(s: &App, mut r: Record, reason: &'static str) -> Result<()> {
    if !r.intact() {
        return Err(Failure("CHECKPOINT_INTEGRITY"));
    }
    let mut events = vec![];
    transition(&mut r, &mut events, "ERROR", reason);
    persist(s, r, events, false).await
}
pub async fn recover(s: &App) -> Result<()> {
    for mut r in s.db.paper_list("runs", "", "", true).await? {
        if !r.intact() {
            tracing::error!(run_id = r.id, "paper checkpoint damaged, blocked");
            continue;
        }
        let mut events = vec![];
        let balance = wallet(s, &r.wallet, "").await?;
        let valid = checked(&r).is_ok()
            && reports::summary(s, balance)
                .await
                .is_ok_and(|v| v["reconciled"] == true)
            && s.db
                .paper_scan(&r, false)
                .await
                .is_ok_and(|v| v["status"] == "PASS");
        transition(&mut r, &mut events, "RECOVERING", "RESTART");
        if !valid {
            transition(&mut r, &mut events, "ERROR", "LEDGER_MISMATCH");
        } else if r.body["risk_stop"].is_string() {
            transition(&mut r, &mut events, "ERROR", "RISK_STOP");
        }
        persist(s, r, events, false).await?;
    }
    Ok(())
}

pub(super) async fn invoke(
    s: &App,
    r: &mut Record,
    snap: &Snapshot,
    frame: &Frame,
    book: &mut Book,
    events: Vec<Value>,
) -> Result<()> {
    let p = &snap.plan;
    let v =
        s.db.strategy_version(&p.strategy_id, &p.version_id)
            .await
            .map_err(|_| Failure("SOURCE_INTEGRITY"))?;
    if v["hash"] != snap.version_hash || v["source_hash"] != snap.source_hash {
        return Err(Failure("SOURCE_INTEGRITY"));
    }
    let mut init = json!({"source":v["source"],"parameters":p.parameters,"seed":p.seed^(frame.time as u64),"instruments":snap.markets.keys().collect::<Vec<_>>()});
    if !r.body["state"].is_null() {
        init["state"] = r.body["state"].clone();
    }
    let mut session = Session::start(r.id.clone(), init)
        .await
        .map_err(|e| Failure(e.0))?;
    for mut e in events {
        let blocked = match e["callback"].as_str() {
            Some("on_start") => Some("START"),
            Some("on_stop") => Some("STOP"),
            _ => None,
        };
        e["positions"] = json!(book.positions());
        e["budget"] = json!(book.available());
        let intents = session.callback(e).await.map_err(Failure)?;
        for i in intents {
            book.decide(i, &snap.markets, &frame.prices, frame.time, blocked);
        }
    }
    r.body["state"] = session.checkpoint.take().unwrap_or_default();
    Ok(())
}
async fn advance(s: &App, mut r: Record, snap: Arc<Snapshot>, frame: Arc<Frame>) -> Result<()> {
    let mut book = checked(&r)?;
    if r.body["model"] != model(&snap) {
        return Err(Failure("MODEL_CHANGED"));
    }
    let previous: Prices = decode(&r.body["prices"])?;
    let (fills, stop) = frame.settle(&snap, &mut book, &previous);
    let feed = fresh(s, &snap).await.ok();
    let trading = r.body["status"] == "RUNNING"
        && stop.is_none()
        && feed.is_some()
        && now().abs_diff(frame.time) <= 10000
        && frame.ready();
    r.body["prices"] = json!(frame.prices);
    r.body["cursor_ms"] = json!(frame.time);
    r.body["feed_ms"] = json!(feed);
    let mut deferred: Vec<Value> = decode(&r.body["deferred"])?;
    deferred.extend(fills);
    if let Some(reason) = stop {
        r.body["risk_stop"] = json!(reason);
        transition(&mut r, &mut book.events, "ERROR", reason);
    } else if trading {
        let callbacks = frame.callbacks(false, deferred.clone());
        let previous_state = r.body["state"].clone();
        let settled = json!(book);
        let result = invoke(s, &mut r, &snap, &frame, &mut book, callbacks).await;
        let failure = if let Err(e) = result {
            Some(e.0)
        } else if now().abs_diff(frame.time) > 10000 || fresh(s, &snap).await.is_err() {
            Some("STALE_FEED")
        } else {
            None
        };
        if let Some(reason) = failure {
            r.body["state"] = previous_state;
            book = decode(&settled)?;
            transition(&mut r, &mut book.events, "ERROR", reason);
        } else {
            deferred.clear();
        }
    } else if r.body["status"] == "RUNNING" {
        transition(
            &mut r,
            &mut book.events,
            "RECOVERING",
            if frame.ready() {
                "MISSED_CLOSE"
            } else {
                "INDICATOR_UNAVAILABLE"
            },
        );
    }
    r.body["deferred"] = json!(deferred);
    if !book.check(&frame.prices) {
        return Err(Failure("LEDGER_MISMATCH"));
    }
    let mut events = std::mem::take(&mut book.events);
    events.push(json!({"type":"bars","timestamp_ms":frame.time,"payload":{"bars":frame.bars(),"readings":frame.readings(),"decision":trading && r.body["status"]=="RUNNING"}}));
    if !trading {
        events.push(event(
            "skipped",
            json!({"close_ms":frame.time,"reason":r.body["status"]}),
        ));
    }
    checkpoint(&mut r, &book);
    persist(s, r, events, trading).await
}
async fn cycle(s: &App) -> Result<()> {
    let rows = s.db.paper_list("runs", "", "", true).await?;
    let mut frames = HashMap::new();
    let mut tasks = tokio::task::JoinSet::new();
    for mut r in rows {
        if !r.intact() {
            continue;
        }
        let w = wallet(s, &r.wallet, "").await?;
        if w.halted {
            commands::emergency(s, r, w).await?;
            continue;
        }
        if r.body["status"] == "ERROR" {
            continue;
        }
        let config = &r.body["config"];
        let step = interval(config)?;
        let end = r.body["cursor_ms"]
            .as_i64()
            .ok_or(Failure("INVALID_CHECKPOINT"))?
            + step;
        if end > now() {
            if r.body["status"] == "RECOVERING" {
                let Ok(snap) = capture(s, config, end - step).await else {
                    continue;
                };
                if fresh(s, &snap).await.is_ok() && r.body["model"] == model(&snap) {
                    let mut events = vec![];
                    transition(&mut r, &mut events, "PAUSED", "RESUME_REQUIRED");
                    persist(s, r, events, false).await?;
                }
            }
            continue;
        }
        let snap = match capture(s, config, end).await {
            Ok(snap) => Arc::new(snap),
            Err(e) => {
                if now() - end > 10000 && r.body["status"] != "RECOVERING" {
                    let mut events = vec![];
                    transition(&mut r, &mut events, "RECOVERING", e.0);
                    persist(s, r, events, false).await?;
                }
                continue;
            }
        };
        let key = digest(&json!([snap.dataset_hash, snap.dependencies, snap.history]));
        let frame = frames
            .entry(key)
            .or_insert_with(|| Frame::new(&snap).map(Arc::new))
            .clone()
            .map_err(Failure)?;
        let app = s.clone();
        tasks.spawn(async move {
            if let Err(e) = advance(&app, r.clone(), snap, frame).await
                && !matches!(e.0, "STALE_REVISION" | "PAPER_BLOCKED")
            {
                tracing::error!(run_id = r.id, code = e.0, "paper processing failed");
                let _ = fail(&app, r, e.0).await;
            }
        });
    }
    while let Some(res) = tasks.join_next().await {
        if res.is_err() {
            tracing::error!("paper task failed");
        }
    }
    Ok(())
}
pub async fn supervise(s: App, mut stop: tokio::sync::watch::Receiver<bool>) {
    loop {
        tokio::select! {_=wait_stop(&mut stop)=>return,_=sleep(Duration::from_millis(750))=>{}}
        if let Err(e) = cycle(&s).await
            && e.0 != "STALE_REVISION"
        {
            tracing::error!(code = e.0, "paper supervision");
        }
    }
}
