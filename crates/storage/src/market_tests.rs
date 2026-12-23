use super::*;
use domain::{Environment, Instrument, Listing, VenueId};

#[tokio::test]
async fn watch_cursor_survives_restart_and_old_commands_cannot_restore_it() -> sqlx::Result<()> {
    let root = std::env::temp_dir().join(format!("pm-watches-{}", std::process::id()));
    let db = Storage::open(&root).await?;
    let q = WatchRequest {
        venue: "a".into(),
        symbol: "ABC".into(),
        timeframe: "1m".into(),
        enabled: true,
    };
    let stop = WatchRequest {
        enabled: false,
        ..q.clone()
    };
    assert_eq!(
        db.change_watch("start", &q, 61000).await?,
        Decision::Disabled
    );
    db.start_command("a", "enable", "ENABLE", 60000).await?;
    assert_eq!(
        db.change_watch("start", &q, 61000).await?,
        Decision::Accepted
    );
    assert_eq!(
        db.change_watch("start", &stop, 62000).await?,
        Decision::Conflict
    );
    assert_eq!(db.watch_cursor(&q.window().unwrap()).await?, Some(60000));
    db.advance_watch("start", 120000).await?;
    db.advance_watch("start", 60000).await?;
    db.app.close().await;
    db.market.close().await;
    let db = Storage::open(&root).await?;
    db.change_watch("second", &q, 210000).await?;
    assert_eq!(db.watches().await?.len(), 1);
    assert_eq!(db.watches().await?[0].next_ms, 120000);
    assert_eq!(
        db.start_command("a", "start", "DISABLE", 210000).await?,
        Decision::Conflict
    );
    db.change_watch("stop", &stop, 211000).await?;
    assert_eq!(
        db.change_watch("start", &q, 220000).await?,
        Decision::Repeated
    );
    assert!(db.watches().await?.is_empty());
    for i in 0..MAX_WATCHES {
        let request = WatchRequest {
            symbol: format!("A{i}"),
            ..q.clone()
        };
        assert_eq!(
            db.change_watch(&format!("add{i}"), &request, 220000)
                .await?,
            Decision::Accepted
        );
    }
    assert_eq!(
        db.change_watch("overflow", &q, 220000).await?,
        Decision::Busy
    );
    db.start_command("a", "disable", "DISABLE", 230000).await?;
    db.start_command("a", "again", "ENABLE", 240000).await?;
    assert!(db.watches().await?.is_empty());
    db.app.close().await;
    db.market.close().await;
    std::fs::remove_dir_all(root)?;
    Ok(())
}

fn listing(venue: &str, symbol: &str) -> Listing {
    Listing {
        instrument: Instrument {
            venue: VenueId(venue.into()),
            environment: Environment::Public,
            symbol: symbol.into(),
            base: "AAA".into(),
            quote: "BBB".into(),
        },
        status: "TRADING".into(),
        order_types: vec![],
        rules: vec![],
    }
}
#[tokio::test]
async fn atomic_snapshots_and_restart() -> sqlx::Result<()> {
    let root = std::env::temp_dir().join(format!("pm-markets-{}", std::process::id()));
    let db = Storage::open(&root).await?;
    let rows = [listing("a", "AAA"), listing("a", "BBB")];
    db.save_catalog("a", &rows, 1).await?;
    db.save_catalog("a", &rows, 2).await?;
    db.save_catalog("b", &[listing("b", "AAA")], 2).await?;
    assert!(db.save_catalog("b", &rows, 3).await.is_err());
    assert_eq!(db.instruments("a", "", "AAA", 10).await?[0].symbol, "BBB");
    assert_eq!(db.instruments("a", "A", "", 10).await?.len(), 1);
    let mut bad = rows.clone();
    bad[1].instrument.base = "CC".into();
    assert!(db.save_catalog("a", &bad, 3).await.is_err());
    assert_eq!(db.snapshot("a").await?.unwrap().synced_ms, 2);
    assert_eq!(db.instruments("a", "", "", 10).await?.len(), 2);
    db.save_catalog("a", &rows[1..], 4).await?;
    assert_eq!(db.instruments("a", "", "", 10).await?.len(), 1);
    assert_eq!(db.instruments("b", "", "", 10).await?.len(), 1);
    assert_eq!(
        db.start_command("a", "1", "REFRESH", 1).await?,
        Decision::Disabled
    );
    assert_eq!(
        db.start_command("a", "1", "ENABLE", 1).await?,
        Decision::Accepted
    );
    assert_eq!(
        db.start_command("a", "1", "ENABLE", 1).await?,
        Decision::Repeated
    );
    assert_eq!(
        db.start_command("a", "1", "DISABLE", 1).await?,
        Decision::Conflict
    );
    let (x, y) = tokio::join!(
        db.start_command("a", "2", "REFRESH", 2),
        db.start_command("a", "3", "REFRESH", 2)
    );
    let decisions = [x?, y?];
    assert!(decisions.contains(&Decision::Accepted) && decisions.contains(&Decision::Busy));
    assert_eq!(
        db.start_command("a", "4", "DISABLE", 4).await?,
        Decision::Busy
    );
    db.app.close().await;
    db.market.close().await;
    let db = Storage::open(&root).await?;
    db.recover_catalog().await?;
    let (state, last) = db.venue_status("a").await?;
    assert_eq!(state, "ENABLED");
    assert_eq!(last.unwrap().error.as_deref(), Some("INTERRUPTED"));
    assert_eq!(
        db.start_command("a", "5", "REFRESH", 10).await?,
        Decision::Cooldown(60002)
    );
    assert_eq!(
        db.start_command("a", "6", "DISABLE", 11).await?,
        Decision::Accepted
    );
    assert_eq!(db.snapshot("a").await?.unwrap().count, 1);
    db.app.close().await;
    db.market.close().await;
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[tokio::test]
async fn missing_bars_replay_and_jobs() -> sqlx::Result<()> {
    use domain::{Candle, Decimal, Window};
    let root = std::env::temp_dir().join(format!("pm-bars-{}", std::process::id()));
    let db = Storage::open(&root).await?;
    let w = Window {
        venue: "a".into(),
        symbol: "ABC".into(),
        timeframe: "1m".into(),
        from_ms: 0,
        to_ms: 180000,
    };
    assert!(w.step(179999, 500).is_none());
    assert!(w.step(180000, 2).is_none());
    db.save_catalog("a", &[listing("a", "ABC")], 1).await?;
    let (id, _) = db.instrument(&w, true).await?.unwrap();
    let bar = |t| Candle {
        open_ms: t,
        close_ms: t + 59999,
        low: Decimal::new(1, 8),
        open: Decimal::ONE,
        high: Decimal::ONE,
        close: Decimal::ONE,
        volume: Decimal::ZERO,
        quote_volume: None,
        trades: Some(0),
        taker_base: None,
        taker_quote: None,
    };
    let page = [bar(0), bar(120000)];
    db.save_page(id, &w, &page, 200000).await?;
    db.save_page(id, &w, &page, 200000).await?;
    let report = db.coverage(id, &w, 60000).await?;
    assert_eq!(report.received, 2);
    assert_eq!(report.gaps.len(), 1);
    assert_eq!(report.gaps[0].from_ms, 60000);
    assert_eq!(report.gaps[0].to_ms, 120000);
    let mut conflicting = bar(120000);
    conflicting.volume = Decimal::ONE;
    assert!(
        db.save_page(id, &w, &[bar(60000), conflicting], 200000)
            .await
            .is_err()
    );
    assert_eq!(db.bars(id, &w).await?, page);
    assert_eq!(
        db.start_import("imp", &w, 200000, 3).await?,
        Decision::Disabled
    );
    db.start_command("a", "enable", "ENABLE", 200000).await?;
    assert_eq!(
        db.start_import("imp", &w, 200000, 3).await?,
        Decision::Accepted
    );
    assert_eq!(
        db.start_import("imp", &w, 200000, 3).await?,
        Decision::Repeated
    );
    assert_eq!(
        db.start_command("a", "disable", "DISABLE", 200001).await?,
        Decision::Busy
    );
    db.app.close().await;
    db.market.close().await;
    let db = Storage::open(&root).await?;
    let recovered = db.recover_imports().await?;
    assert_eq!(recovered[0].request, w);
    assert_eq!(db.coverage(id, &w, 60000).await?.received, 2);
    db.save_page(id, &w, &[bar(60000)], 200000).await?;
    assert!(db.coverage(id, &w, 60000).await?.gaps.is_empty());
    db.progress("imp", 3).await?;
    db.finish_import("imp", None, 0).await?;
    assert_eq!(db.import("imp").await?.unwrap().status, "DONE");
    db.start_import("cancel", &w, 200001, 3).await?;
    db.cancel_import("cancel").await?;
    assert!(!db.progress("cancel", 1).await?);
    assert!(db.recover_imports().await?.is_empty());
    assert_eq!(db.import("cancel").await?.unwrap().status, "CANCELLED");
    db.defer_stream("a", 400000).await?;
    db.defer_stream("a", 300000).await?;
    let profile = indicators::Config {
        revision: 1,
        sma_period: 3,
        volume_period: 3,
        bollinger_period: 3,
        bollinger_deviations: 1.5,
    };
    let (a, b) = tokio::join!(
        db.configure_indicators("p1", "standard", profile, 310000),
        db.configure_indicators("p2", "standard", profile, 310000)
    );
    let winner = match (a?, b?) {
        (ProfileChange::Applied(_), ProfileChange::Stale) => "p1",
        (ProfileChange::Stale, ProfileChange::Applied(_)) => "p2",
        _ => panic!("concurrent updates did not serialize"),
    };
    assert!(
        matches!(db.configure_indicators(winner,"standard",profile,310001).await?,ProfileChange::Applied(c) if c.revision==2)
    );
    assert!(matches!(
        db.configure_indicators(winner, "standard", indicators::Config::default(), 310002)
            .await?,
        ProfileChange::Conflict
    ));
    assert!(db.latest_indicators(id, "1m").await?.is_none());
    assert!(db.indicator_tail(id, "1m", "standard").await?.2);
    db.app.close().await;
    db.market.close().await;
    let db = Storage::open(&root).await?;
    assert!(db.refresh_indicator_tail().await?);
    assert!(!db.refresh_indicator_tail().await?);
    let (bars, points, config) = db.configured_series(id, &w, "standard").await?;
    assert_eq!(bars, [bar(0), bar(60000), bar(120000)]);
    assert_eq!(config.revision, 2);
    assert!(points[1].sma.is_none());
    assert_eq!(points[2].sma, Some(1.));
    assert_eq!(
        db.latest_indicators(id, "1m").await?.unwrap(),
        serde_json::to_value(&points[2]).unwrap()
    );
    let live = db.save_close(id, &w, &bar(120000), 400000).await?;
    assert_eq!(live, points[2]);
    let short = indicators::Config {
        revision: 0,
        sma_period: 2,
        volume_period: 2,
        bollinger_period: 2,
        bollinger_deviations: 1.0,
    };
    assert!(matches!(
        db.configure_indicators("short-create", "short", short, 400001).await?,
        ProfileChange::Applied(c) if c.revision == 1
    ));
    assert!(matches!(
        db.configure_indicators("short-create", "short", short, 400001).await?,
        ProfileChange::Applied(c) if c.revision == 1
    ));
    assert!(matches!(
        db.configure_indicators(
            "short-create",
            "short",
            indicators::Config {
                revision: 1,
                ..short
            },
            400002
        )
        .await?,
        ProfileChange::Conflict
    ));
    assert!(matches!(
        db.configure_indicators("short-stale", "short", short, 400003)
            .await?,
        ProfileChange::Stale
    ));
    assert!(matches!(
        db.configure_indicators(
            "unknown",
            "other",
            indicators::Config {
                revision: 5,
                ..short
            },
            400004
        )
        .await?,
        ProfileChange::Stale
    ));
    assert!(matches!(
        db.configure_indicators(
            "bad-period",
            "short",
            indicators::Config {
                revision: 1,
                sma_period: 1,
                ..short
            },
            400006
        )
        .await?,
        ProfileChange::Invalid
    ));
    let profiles = db.indicator_profiles().await?;
    assert_eq!(
        profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["short", "standard"]
    );
    assert!(db.refresh_indicator_tail().await?);
    assert!(!db.refresh_indicator_tail().await?);
    let (profile, tail, pending) = db.indicator_tail(id, "1m", "short").await?;
    assert!(!pending);
    assert_eq!(profile.sma_period, 2);
    let tail = tail.unwrap();
    assert_eq!(
        (tail["sma"].as_f64(), tail["middle"].as_f64()),
        (Some(1.), Some(1.))
    );
    assert!(db.indicator_tail(id, "1m", "missing").await.is_err());
    let (short_bars, short_points, short_config) = db.configured_series(id, &w, "short").await?;
    assert_eq!(short_bars, bars);
    assert_eq!(short_config.sma_period, 2);
    assert!(short_points[0].sma.is_none());
    assert_eq!(short_points[1].sma, Some(1.0));
    assert_eq!(short_points[2].middle, Some(1.0));
    let (_, standard_points, standard_config) = db.configured_series(id, &w, "standard").await?;
    assert_eq!(standard_config.sma_period, 3);
    assert!(standard_points[1].sma.is_none());
    assert_eq!(standard_points[2].sma, Some(1.0));
    assert_eq!(
        db.start_import("next", &w, 399999, 3).await?,
        Decision::Cooldown(400000)
    );
    assert_eq!(
        db.start_command("a", "refresh", "REFRESH", 399999).await?,
        Decision::Cooldown(400000)
    );
    assert_eq!(
        db.start_import("next", &w, 400000, 3).await?,
        Decision::Accepted
    );
    db.app.close().await;
    db.market.close().await;
    std::fs::remove_dir_all(root)?;
    Ok(())
}
