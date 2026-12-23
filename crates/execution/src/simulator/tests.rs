use super::*;
fn fixture() -> (Book, Markets, Prices) {
    let p = Policy {
        capital: D::from(1000),
        maker_bps: D::from(100),
        taker_bps: D::from(100),
        spread_bps: D::ZERO,
        slippage_bps: D::ZERO,
        max_order: D::from(1000),
        max_exposure: D::from(1000),
        max_open: 10,
        max_per_hour: 30,
        max_loss: D::from(500),
        max_drawdown: D::ONE,
        participation: D::ONE,
    };
    let rules = ["price", "quantity"]
        .map(|kind| MarketRule {
            kind: kind.into(),
            min: None,
            max: None,
            increment: Some(D::new(1, 2)),
            market_max: None,
            market_min: None,
            average_minutes: None,
        })
        .to_vec();
    let bars = [100, 120, 150]
        .into_iter()
        .enumerate()
        .map(|(i, x)| Candle {
            open_ms: i as i64 * 60000,
            close_ms: (i as i64 + 1) * 60000 - 1,
            open: x.into(),
            high: D::from(160),
            low: D::from(80),
            close: x.into(),
            volume: D::from(100),
            trades: None,
            quote_volume: None,
            taker_quote: None,
            taker_base: None,
        })
        .collect();
    let m = Market {
        symbol: "A".into(),
        order_types: vec!["MARKET".into(), "LIMIT".into()],
        rules,
        bars,
    };
    (
        Book::new(p, "EUR".into()),
        Markets::from([
            ("A".into(), m.clone()),
            (
                "B".into(),
                Market {
                    symbol: "B".into(),
                    ..m
                },
            ),
        ]),
        Prices::from([("A".into(), 100.into()), ("B".into(), 100.into())]),
    )
}
fn order(pair: &str, side: &str, q: &str, limit: Option<&str>) -> Intent {
    Intent {
        instrument: pair.into(),
        side: side.into(),
        kind: if limit.is_some() { "LIMIT" } else { "MARKET" }.into(),
        quantity: Some(q.into()),
        amount: None,
        limit: limit.map(str::to_string),
        reason: "test".into(),
    }
}
#[test]
fn thresholds_and_reservations() {
    let (mut b, m, mut prices) = fixture();
    b.policy.max_order = 200.into();
    b.policy.max_exposure = 150.into();
    b.policy.max_per_hour = 1;
    b.policy.max_drawdown = D::new(1, 2);
    for (q, reason) in [
        ("3", "ORDER_SIZE"),
        ("2", "EXPOSURE"),
        ("0.001", "LOT_SIZE"),
    ] {
        b.decide(order("A", "BUY", q, None), &m, &prices, 0, None);
        assert_eq!(b.events.last().unwrap()["payload"]["reason"], reason);
    }
    b.decide(order("A", "BUY", "1", None), &m, &prices, 0, None);
    b.decide(order("B", "BUY", "1", None), &m, &prices, 0, None);
    assert_eq!(b.events.last().unwrap()["payload"]["reason"], "FREQUENCY");
    assert_eq!(b.settle(&m, 0, &prices).len(), 1);
    prices.insert("A".into(), 90.into());
    assert_eq!(b.close(&prices, 60000), Some("MAX_DRAWDOWN"));
    b.policy.max_loss = 11.into();
    assert_eq!(b.close(&prices, 120000), Some("MAX_LOSS"));
    assert!(b.reconciled(&prices));
    b.ledger.equity += D::ONE;
    assert!(!b.reconciled(&prices));
}
#[test]
fn shared_budget_and_no_shorts() {
    let (mut b, m, p) = fixture();
    for i in [
        order("A", "BUY", "6", None),
        order("B", "BUY", "5", None),
        order("A", "SELL", "1", None),
    ] {
        b.decide(i, &m, &p, 0, None);
    }
    assert_eq!(b.available(), D::from(394));
    assert_eq!(b.pending.len(), 1);
    assert_eq!(b.events[4]["payload"]["reason"], "BUDGET");
    assert_eq!(b.events[6]["payload"]["reason"], "INVENTORY");
    b.settle(&m, 0, &p);
    assert!(b.settle(&m, 0, &p).is_empty());
    assert_eq!(b.ledger.cash, D::from(394));
}
#[test]
fn partial_fifo_net_fees() {
    let (mut b, m, mut p) = fixture();
    for (index, (side, qty, price)) in [("BUY", "2", 100), ("BUY", "2", 120), ("SELL", "3", 150)]
        .into_iter()
        .enumerate()
    {
        p.insert("A".into(), price.into());
        b.decide(
            order("A", side, qty, None),
            &m,
            &p,
            index as i64 * 60000,
            None,
        );
        assert_eq!(b.settle(&m, index, &p).len(), 1);
        b.close(&p, index as i64 * 60000 + 60000);
    }
    assert!(b.reconciled(&p));
    let v = b.metrics();
    for (k, cents) in [
        ("fees", 890),
        ("realized", 12230),
        ("unrealized", 2880),
        ("pnl", 15110),
        ("equity", 115110),
        ("cash", 100110),
    ] {
        assert_eq!(
            D::from_str_exact(v[k].as_str().unwrap()).unwrap(),
            D::new(cents, 2),
            "{k}"
        )
    }
    assert_eq!(v["trades"], 1);
    assert!(v["profit_factor"].is_null());
}
#[test]
fn ambiguous_limits_neither_side_filled() {
    let (mut b, m, p) = fixture();
    b.decide(order("A", "BUY", "1", None), &m, &p, 0, None);
    b.settle(&m, 0, &p);
    b.decide(order("A", "SELL", "1", Some("130")), &m, &p, 60000, None);
    b.decide(order("A", "BUY", "1", Some("90")), &m, &p, 60000, None);
    assert_eq!(b.pending.len(), 2);
    assert!(b.settle(&m, 1, &p).is_empty());
    assert_eq!(
        b.events
            .iter()
            .filter(|e| e["payload"]["reason"] == "AMBIGUOUS_LIMITS")
            .count(),
        2
    );
    assert_eq!(b.available(), D::from(899));
}
#[test]
fn refuses_gap_and_illiquid_fill() {
    let (mut b, mut m, p) = fixture();
    b.decide(order("A", "BUY", "1", None), &m, &p, 0, None);
    assert!(b.settle(&m, 1, &p).is_empty());
    m.get_mut("A").unwrap().bars[0].volume = D::ZERO;
    b.decide(order("A", "BUY", "1", None), &m, &p, 60000, None);
    assert!(b.settle(&m, 0, &p).is_empty());
    assert_eq!(b.available(), D::from(1000));
    assert!(b.metrics()["win_rate"].is_null());
}
