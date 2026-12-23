use super::*;
use domain::{Mode, Window};
use engine::{Plan, Snapshot};
use execution::{Market, Markets};

pub const WARNINGS: [&str; 4] = [
    "Marché à l’ouverture suivante. Coûts et volume simulés, sans exécution partielle.",
    "Limites valables une bougie. Traversée stricte, limites opposées ambiguës écartées.",
    "Filtres du catalogue capturé. Prix relatif estimé par la dernière clôture.",
    "Les performances historiques ne préjugent pas des résultats futurs.",
];
fn version_error(e: storage::strategies::Failure) -> Error {
    match e {
        storage::strategies::Failure::Integrity => Error::Code("SOURCE_INTEGRITY"),
        _ => Error::Code("VERSION_UNAVAILABLE"),
    }
}
pub async fn capture(s: &App, body: Value) -> Result<Snapshot> {
    capture_market(s, body, false).await
}
pub(crate) async fn capture_market(s: &App, body: Value, paper: bool) -> Result<Snapshot> {
    let p: Plan = serde_json::from_value(body).map_err(|_| Error::Code("INVALID_PLAN"))?;
    if p.mode != if paper { "PAPER" } else { "BACKTEST" } {
        return Err(Error::Code("MODE_NOT_ALLOWED"));
    }
    if !p.risk.valid() || p.warmup > 200 || p.seed > 9_007_199_254_740_991 {
        return Err(Error::Code("INVALID_RISK_OR_WINDOW"));
    }
    let connector = s
        .registry
        .catalog()
        .into_iter()
        .find(|d| {
            d.venue_id.0 == p.venue
                && d.modes
                    .contains(&if paper { Mode::Paper } else { Mode::Backtest })
        })
        .ok_or(Error::Code("UNSUPPORTED_VENUE"))?;
    if !s.registry.supports_interval(&p.venue, &p.timeframe) {
        return Err(Error::Code("UNSUPPORTED_TIMEFRAME"));
    }
    if s.db
        .venue_status(&p.venue)
        .await
        .map_err(|_| Error::Code("STORAGE_UNAVAILABLE"))?
        .0
        != "ENABLED"
    {
        return Err(Error::Code("VENUE_DISABLED"));
    }
    let mut version =
        s.db.strategy_version(&p.strategy_id, &p.version_id)
            .await
            .map_err(version_error)?;
    if s.db.strategy(&p.strategy_id).await.map_err(version_error)?["archived"] == 1 {
        return Err(Error::Code("ARCHIVED"));
    }
    if version["validation"]["sdk"] != 1
        || version["validation"]["runtime"] != engine::PYTHON
        || version["validation"]["indicator_version"] != indicators::VERSION
    {
        return Err(Error::Code("INCOMPATIBLE_VERSION"));
    }
    version["parameters"] = p.parameters.clone();
    strategies::synthetic::request(&version, "preflight")
        .map_err(|_| Error::Code("INVALID_PARAMETERS"))?;
    let manifest = &version["manifest"];
    if manifest["timeframe"] != p.timeframe {
        return Err(Error::Code("TIMEFRAME_MISMATCH"));
    }
    let history = manifest["history"]
        .as_u64()
        .ok_or(Error::Code("INVALID_MANIFEST"))? as usize;
    let dependencies: Vec<engine::Dependency> =
        serde_json::from_value(manifest["indicators"].clone())
            .map_err(|_| Error::Code("INVALID_MANIFEST"))?;
    let needed = dependencies
        .iter()
        .map(|d| d.period)
        .max()
        .unwrap_or(1)
        .max(history);
    if p.warmup < needed {
        return Err(Error::Code("WARMUP_REQUIRED"));
    }
    let pairs: Vec<String> = serde_json::from_value(manifest["instruments"].clone())
        .map_err(|_| Error::Code("INVALID_MANIFEST"))?;
    let mut window = Window {
        venue: p.venue.clone(),
        symbol: pairs[0].clone(),
        timeframe: p.timeframe.clone(),
        from_ms: p.from_ms,
        to_ms: p.to_ms,
    };
    let step = window
        .step(now(), 5000 / pairs.len() as i64)
        .ok_or(Error::Code("INVALID_WINDOW"))?;
    window.from_ms -= step * p.warmup as i64;
    if window.from_ms < 0 {
        return Err(Error::Code("INVALID_WINDOW"));
    }
    let (catalog_ms, inputs) = s.db.backtest_inputs(&window, &pairs).await?;
    let mut markets = Markets::new();
    for (pair, input) in pairs.into_iter().zip(inputs) {
        let e = input.entry;
        if e.status != "TRADING"
            || e.quote != p.currency
            || pair != format!("{}/{}", e.base, e.quote)
        {
            return Err(Error::Code("INSTRUMENT_MISMATCH"));
        }
        let m = Market {
            symbol: e.symbol,
            order_types: serde_json::from_value(e.filters["order_types"].clone())
                .map_err(|_| Error::Code("INVALID_FILTERS"))?,
            rules: serde_json::from_value(e.filters["rules"].clone())
                .map_err(|_| Error::Code("INVALID_FILTERS"))?,
            bars: input.bars,
        };
        if m.increment("price").is_none()
            || m.increment("quantity").is_none()
            || !m
                .order_types
                .iter()
                .any(|k| matches!(k.as_str(), "LIMIT" | "MARKET"))
        {
            return Err(Error::Code("INVALID_FILTERS"));
        }
        if m.bars.len() as i64 != (window.to_ms - window.from_ms) / step
            || m.bars
                .iter()
                .enumerate()
                .any(|(i, b)| b.open_ms != window.from_ms + i as i64 * step || !b.valid(step))
        {
            let times: Vec<_> = m.bars.iter().map(|b| b.open_ms).collect();
            let coverage = storage::Coverage::from_times(&window, step, &times)
                .map_err(|_| Error::Code("INVALID_CANDLE"))?;
            let gap = coverage.gaps.first().ok_or(Error::Code("INVALID_CANDLE"))?;
            return Err(Error::Gap(
                json!({"instrument":pair,"expected":coverage.expected,"received":coverage.received,
                "gaps":coverage.gaps.len(),"window":{"venue":p.venue,"symbol":m.symbol,"timeframe":p.timeframe,"from_ms":gap.from_ms,"to_ms":gap.to_ms}}),
            ));
        }
        if m.bars.iter().any(|b| {
            !execution::bounded(b.high)
                || !execution::bounded(b.low)
                || !execution::bounded(b.close)
                || !execution::bounded(b.open)
        }) {
            return Err(Error::Code("PRICE_RANGE"));
        }
        markets.insert(pair, m);
    }
    let mut snapshot = Snapshot {
        plan: p,
        markets,
        connector: connector.version.clone(),
        environment: "public".into(),
        market_type: "spot".into(),
        source_hash: version["source_hash"]
            .as_str()
            .ok_or(Error::Code("SOURCE_INTEGRITY"))?
            .into(),
        version_hash: version["hash"]
            .as_str()
            .ok_or(Error::Code("SOURCE_INTEGRITY"))?
            .into(),
        sdk: 1,
        runtime: engine::PYTHON.into(),
        engine: engine::VERSION.into(),
        model: engine::MODEL.into(),
        history,
        indicator_version: indicators::VERSION,
        profiles: engine::profiles(&dependencies),
        dependencies,
        dataset_hash: String::new(),
        catalog_ms,
    };
    snapshot.dataset_hash = snapshot.dataset();
    if !paper {
        strategies::session::probe().await.map_err(Error::Code)?;
    }
    Ok(snapshot)
}
pub async fn restore(s: &App, hash: &str) -> Result<(Snapshot, String)> {
    let data = s.db.frozen(hash).await?;
    if engine::hash(&data) != hash {
        return Err(Error::Code("SNAPSHOT_INTEGRITY"));
    }
    let snapshot: Snapshot =
        serde_json::from_value(data).map_err(|_| Error::Code("SNAPSHOT_INTEGRITY"))?;
    if !snapshot.compatible() {
        return Err(Error::Code("INCOMPATIBLE_VERSION"));
    }
    let p = &snapshot.plan;
    let version =
        s.db.strategy_version(&p.strategy_id, &p.version_id)
            .await
            .map_err(version_error)?;
    if version["source_hash"] != snapshot.source_hash || version["hash"] != snapshot.version_hash {
        return Err(Error::Code("SOURCE_INTEGRITY"));
    }
    let source = version["source"]
        .as_str()
        .ok_or(Error::Code("SOURCE_INTEGRITY"))?
        .to_owned();
    Ok((snapshot, source))
}
