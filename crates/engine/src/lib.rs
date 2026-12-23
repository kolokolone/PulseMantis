pub mod paper;
mod replay;
mod series;
mod statistics;
use execution::{Book, Intent, Markets, Policy, Prices};
pub use replay::{Driver, Outcome, run, run_with_id};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub const MODEL: &str = "ohlcv-1";
pub const PYTHON: &str = "3.13.18";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub mode: String,
    pub venue: String,
    pub strategy_id: String,
    pub version_id: String,
    pub timeframe: String,
    pub from_ms: i64,
    pub to_ms: i64,
    pub currency: String,
    pub warmup: usize,
    pub seed: u64,
    pub benchmark: bool,
    pub risk: Policy,
    pub parameters: Value,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Dependency {
    pub name: String,
    pub period: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    pub plan: Plan,
    pub markets: Markets,
    pub connector: String,
    pub environment: String,
    pub market_type: String,
    pub source_hash: String,
    pub version_hash: String,
    pub sdk: u8,
    pub runtime: String,
    pub engine: String,
    pub model: String,
    pub history: usize,
    pub indicator_version: i64,
    pub profiles: Vec<indicators::Config>,
    pub dependencies: Vec<Dependency>,
    pub dataset_hash: String,
    pub catalog_ms: i64,
}
pub fn hash(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string()))
}
pub fn profiles(deps: &[Dependency]) -> Vec<indicators::Config> {
    deps.iter()
        .map(|d| d.period)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|n| indicators::Config {
            sma_period: n,
            volume_period: n,
            bollinger_period: n,
            ..Default::default()
        })
        .collect()
}
impl Snapshot {
    pub fn total(&self) -> usize {
        self.markets
            .values()
            .map(|m| m.bars.len() - self.plan.warmup)
            .sum()
    }
    pub fn dataset(&self) -> String {
        hash(
            &json!({"venue":self.plan.venue,"environment":self.environment,"market_type":self.market_type,"timeframe":self.plan.timeframe,"markets":self.markets}),
        )
    }
    pub fn compatible(&self) -> bool {
        self.runtime == PYTHON
            && self.sdk == 1
            && self.indicator_version == indicators::VERSION
            && self.profiles == profiles(&self.dependencies)
            && self.model == MODEL
            && self.engine == VERSION
            && self.dataset() == self.dataset_hash
    }
    pub fn summary(&self) -> Value {
        let mut value = json!(self);
        for m in value["markets"].as_object_mut().unwrap().values_mut() {
            m.as_object_mut().unwrap().remove("bars");
        }
        value["total"] = json!(self.total());
        value
    }
    pub fn volumes(&self) -> Value {
        let mut markets = serde_json::Map::new();
        for (pair, market) in &self.markets {
            let mut base = domain::Decimal::ZERO;
            let mut quote = domain::Decimal::ZERO;
            for bar in &market.bars {
                base += bar.volume;
                quote += bar.quote_volume.unwrap_or_default();
            }
            markets.insert(
                pair.clone(),
                json!({"bars":market.bars.len(),"volume_base":base,"volume_quote":quote}),
            );
        }
        json!({"markets":markets})
    }
}
