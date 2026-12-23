use super::*;
fn fields(body: &Value, keys: &[&str]) -> Result<()> {
    if !body
        .as_object()
        .is_some_and(|v| v.keys().all(|k| keys.contains(&k.as_str())))
    {
        return Err(Failure("INVALID_REQUEST"));
    }
    if body.get("mode").is_some_and(|m| m != "PAPER") {
        return Err(Failure("MODE_NOT_ALLOWED"));
    }
    Ok(())
}
fn revision(r: &Record, v: &Value) -> Result<()> {
    if !r.intact() {
        return Err(Failure("CHECKPOINT_INTEGRITY"));
    }
    if v["expected_revision"] != r.revision {
        return Err(Failure("STALE_REVISION"));
    }
    Ok(())
}
async fn create_wallet(s: &App, v: &Value) -> Result<Change> {
    fields(v, &["venue", "currency", "capital", "mode"])?;
    let venue = string(v, "venue")?;
    let currency = string(v, "currency")?;
    let capital =
        D::from_str_exact(string(v, "capital")?).map_err(|_| Failure("INVALID_CAPITAL"))?;
    if !execution::bounded(capital)
        || currency.len() > 16
        || !currency
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(Failure("INVALID_CAPITAL"));
    }
    if !s
        .registry
        .catalog()
        .iter()
        .any(|d| d.venue_id.0 == venue && d.modes.contains(&domain::Mode::Paper))
        || s.db.venue_status(venue).await?.0 != "ENABLED"
    {
        return Err(Failure("VENUE_DISABLED"));
    }
    Ok(Change {
        wallet: Some(Wallet {
            id: Uuid::new_v4().to_string(),
            venue: venue.into(),
            currency: currency.into(),
            capital,
            free: capital,
            revision: 0,
            halted: false,
        }),
        ..Default::default()
    })
}
async fn plan(s: &App, id: &str, v: &Value, scope: &str, q: &Request) -> Result<Change> {
    fields(
        v,
        &[
            "name",
            "wallet",
            "config",
            "expected_revision",
            "archive",
            "mode",
        ],
    )?;
    let mut r = if id.is_empty() {
        Record::new("plans", string(v, "wallet")?, json!({}))
    } else {
        let r = s.db.paper_record("plans", id, scope).await?;
        revision(&r, v)?;
        r
    };
    let w = wallet(s, &r.wallet, scope).await?;
    if v.get("wallet").is_some_and(|id| id != &r.wallet) {
        return Err(Failure("WALLET_MISMATCH"));
    }
    if v["archive"] == true && r.revision > 0 {
        r.body["status"] = json!("ARCHIVED");
        return Ok(Change::save(r));
    }
    let name = string(v, "name")?;
    if name.len() > 96 {
        return Err(Failure("INVALID_NAME"));
    }
    let (snap, _, feed) = validate(s, &v["config"], &w).await?;
    r.body = json!({"name":name,"status":"READY","mode":"PAPER","config":v["config"],"model":model(&snap),"feed_ms":feed,"author":q.actor});
    Ok(Change::save(r))
}
async fn start(s: &App, p: Record, mut w: Wallet, v: &Value, q: &Request) -> Result<Change> {
    fields(v, &["expected_revision", "mode"])?;
    revision(&p, v)?;
    if p.body["status"] != "READY" || w.halted {
        return Err(Failure("PAPER_BLOCKED"));
    }
    let cfg = &p.body["config"];
    let (snap, frame, feed) = validate(s, cfg, &w).await?;
    if p.body["model"] != model(&snap) {
        return Err(Failure("MODEL_CHANGED"));
    }
    if reports::summary(s, w.clone()).await?["reconciled"] != true {
        return Err(Failure("WALLET_MISMATCH"));
    }
    let risk = &snap.plan.risk;
    if w.free < risk.capital {
        return Err(Failure("INSUFFICIENT_FUNDS"));
    }
    w.free -= risk.capital;
    let mut r = Record::new(
        "runs",
        &w.id,
        json!({"name":p.body["name"],"mode":"PAPER","plan_id":p.id,"plan_revision":p.revision,"config":cfg,"model":p.body["model"],"actor":q.actor,"start_ms":now(),"feed_ms":feed,"cursor_ms":frame.time,"prices":frame.prices,"deferred":[],"snapshot_hash":digest(&json!(snap)),"dataset_hash":snap.dataset_hash}),
    );
    let mut book = Book::paper(risk.clone(), w.currency.clone(), r.id.clone());
    transition(&mut r, &mut book.events, "STARTING", "");
    live::invoke(
        s,
        &mut r,
        &snap,
        &frame,
        &mut book,
        frame.callbacks(true, vec![]),
    )
    .await?;
    fresh(s, &snap).await?;
    if boundary(interval(cfg)?) != frame.time {
        return Err(Failure("STALE_FEED"));
    }
    transition(&mut r, &mut book.events, "RUNNING", "");
    let events = std::mem::take(&mut book.events);
    checkpoint(&mut r, &book);
    Ok(Change {
        records: vec![r],
        wallet: Some(w),
        events,
        admission: true,
        guard: Some((p.id, p.revision)),
    })
}
fn stop(mut r: Record, mut w: Wallet, mut book: Book, reason: &str) -> Result<Change> {
    transition(&mut r, &mut book.events, "STOPPING", reason);
    book.cancel(now(), reason);
    w.free += book.available();
    r.body["released"] = json!(book.available());
    r.body["end_ms"] = json!(now());
    transition(&mut r, &mut book.events, "STOPPED", reason);
    let events = std::mem::take(&mut book.events);
    checkpoint(&mut r, &book);
    Ok(Change {
        wallet: Some(w),
        events,
        ..Change::save(r)
    })
}
pub async fn emergency(s: &App, r: Record, w: Wallet) -> Result<()> {
    let book = checked(&r)?;
    let req = Request {
        actor: "engine".into(),
        key: String::new(),
        digest: String::new(),
        time: now(),
        action: "EMERGENCY".into(),
        fingerprint: None,
    };
    s.db.paper_commit(&req, stop(r, w, book, "EMERGENCY")?)
        .await?;
    Ok(())
}
async fn control(s: &App, mut r: Record, w: Wallet, v: &Value) -> Result<Change> {
    fields(v, &["action", "expected_revision", "mode"])?;
    revision(&r, v)?;
    let mut book = checked(&r)?;
    let mut admission = false;
    let status = string(&r.body, "status")?;
    match (string(v, "action")?, status) {
        ("STOP", "RUNNING" | "PAUSED" | "ERROR" | "RECOVERING") => return stop(r, w, book, "STOP"),
        ("PAUSE", "RUNNING") => {
            transition(&mut r, &mut book.events, "PAUSING", "");
            transition(&mut r, &mut book.events, "PAUSED", "");
        }
        ("CANCEL_ORDERS", "RUNNING" | "PAUSED" | "ERROR" | "RECOVERING") => {
            book.cancel(now(), "OPERATOR_CANCEL")
        }
        ("RESUME", "PAUSED" | "ERROR" | "RECOVERING") => {
            if w.halted
                || !r.body["risk_stop"].is_null()
                || reports::summary(s, w.clone()).await?["reconciled"] != true
            {
                return Err(Failure("PAPER_BLOCKED"));
            }
            if s.db.paper_scan(&r, false).await?["status"] != "PASS" {
                return Err(Failure("LEDGER_MISMATCH"));
            }
            let (snap, frame, feed) = validate(s, &r.body["config"], &w).await?;
            if r.body["model"] != model(&snap) {
                return Err(Failure("MODEL_CHANGED"));
            }
            if r.body["cursor_ms"] != frame.time {
                if status == "ERROR" {
                    transition(&mut r, &mut book.events, "RECOVERING", "CATCH_UP");
                } else {
                    return Err(Failure("DATA_GAP"));
                }
            } else {
                r.body["feed_ms"] = json!(feed);
                transition(&mut r, &mut book.events, "RUNNING", "");
                admission = true;
            }
        }
        _ => return Err(Failure("INVALID_TRANSITION")),
    }
    let events = std::mem::take(&mut book.events);
    checkpoint(&mut r, &book);
    Ok(Change {
        events,
        admission,
        ..Change::save(r)
    })
}
pub async fn apply(
    s: &App,
    action: &str,
    id: &str,
    v: &Value,
    scope: &str,
    q: &Request,
) -> Result<Change> {
    match action {
        "wallets" => create_wallet(s, v).await,
        "halt" => {
            fields(v, &["expected_revision", "halted"])?;
            let mut w = wallet(s, id, scope).await?;
            if v["expected_revision"] != w.revision {
                return Err(Failure("STALE_REVISION"));
            }
            w.halted = decode(&v["halted"])?;
            if !w.halted && !s.db.paper_list("runs", id, "", true).await?.is_empty() {
                return Err(Failure("ACTIVE_RUNS"));
            }
            Ok(Change {
                wallet: Some(w),
                ..Default::default()
            })
        }
        "plans" => plan(s, id, v, scope, q).await,
        "start" | "commands" => {
            let r =
                s.db.paper_record(if action == "start" { "plans" } else { "runs" }, id, scope)
                    .await?;
            let w = wallet(s, &r.wallet, scope).await?;
            if action == "start" {
                start(s, r, w, v, q).await
            } else {
                control(s, r, w, v).await
            }
        }
        "checks" => reports::check(s, v, scope, q).await,
        "proposals" => {
            fields(
                v,
                &[
                    "plan_id",
                    "expected_revision",
                    "config",
                    "reason",
                    "backtest_ids",
                ],
            )?;
            let p =
                s.db.paper_record("plans", string(v, "plan_id")?, scope)
                    .await?;
            revision(&p, v)?;
            let reason = string(v, "reason")?;
            let ids: Vec<String> = decode(&v["backtest_ids"])?;
            if reason.len() > 1000
                || ids.is_empty()
                || ids.len() > 8
                || v["config"] == p.body["config"]
            {
                return Err(Failure("INVALID_PROPOSAL"));
            }
            let w = wallet(s, &p.wallet, scope).await?;
            let (snap, _, _) = validate(s, &v["config"], &w).await?;
            for id in &ids {
                let run =
                    s.db.backtests(&q.actor, false, Some(id), "")
                        .await
                        .map_err(|_| Failure("NOT_FOUND"))?;
                if run["status"] != "COMPLETED"
                    || run["snapshot"]["version_hash"] != snap.version_hash
                {
                    return Err(Failure("INVALID_EVIDENCE"));
                }
            }
            let proposal = Record::new(
                "proposals",
                &p.wallet,
                json!({"mode":"PAPER","status":"PENDING_REVIEW","actor":q.actor,"plan_id":p.id,"base_revision":p.revision,"before":p.body["config"],"after":v["config"],"version_hash":snap.version_hash,"reason":reason,"backtest_ids":ids}),
            );
            Ok(Change {
                guard: Some((p.id, p.revision)),
                ..Change::save(proposal)
            })
        }
        "decision" => {
            fields(v, &["expected_revision", "approve"])?;
            let mut proposal = s.db.paper_record("proposals", id, scope).await?;
            revision(&proposal, v)?;
            if proposal.body["status"] != "PENDING_REVIEW" {
                return Err(Failure("INVALID_TRANSITION"));
            }
            let approve: bool = decode(&v["approve"])?;
            let mut c = Change::default();
            if approve {
                let p =
                    s.db.paper_record("plans", string(&proposal.body, "plan_id")?, scope)
                        .await?;
                let update = json!({
                    "config":proposal.body["after"], "name":p.body["name"],
                    "expected_revision":proposal.body["base_revision"]
                });
                c = plan(s, &p.id, &update, scope, q).await?;
            }
            proposal.body["status"] = json!(if approve { "APPROVED" } else { "REJECTED" });
            c.records.push(proposal);
            Ok(c)
        }
        _ => Err(Failure("INVALID_REQUEST")),
    }
}
