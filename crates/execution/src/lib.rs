//! Spot simulation. No exchange client, clock or database in this crate.
mod ledger;
mod risk;
mod simulator;
use domain::{Candle, Decimal as D, MarketRule};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use simulator::Book;
use std::collections::{BTreeMap, VecDeque};
pub type Prices = BTreeMap<String, D>;
pub type Markets = BTreeMap<String, Market>;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Market {
    pub symbol: String,
    pub order_types: Vec<String>,
    pub rules: Vec<MarketRule>,
    pub bars: Vec<Candle>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub capital: D,
    pub maker_bps: D,
    pub taker_bps: D,
    pub spread_bps: D,
    pub slippage_bps: D,
    pub max_order: D,
    pub max_exposure: D,
    pub max_open: u32,
    pub max_per_hour: u32,
    pub max_loss: D,
    pub max_drawdown: D,
    pub participation: D,
}
pub fn bounded(d: D) -> bool {
    d > D::ZERO && d <= D::from(1_000_000_000) && d.scale() <= 12
}
impl Policy {
    pub fn valid(&self) -> bool {
        [
            self.capital,
            self.max_order,
            self.max_exposure,
            self.max_loss,
            self.max_drawdown,
            self.participation,
        ]
        .into_iter()
        .all(bounded)
            && self.max_drawdown <= D::ONE
            && self.participation <= D::ONE
            && (1..=64).contains(&self.max_open)
            && (1..=10000).contains(&self.max_per_hour)
            && [
                self.maker_bps,
                self.taker_bps,
                self.spread_bps,
                self.slippage_bps,
            ]
            .iter()
            .all(|d| *d >= D::ZERO && *d <= D::from(1000) && d.scale() <= 6)
    }
    fn rate(&self, market: bool) -> D {
        (if market {
            self.taker_bps
        } else {
            self.maker_bps
        }) / D::from(10000)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub instrument: String,
    pub side: String,
    pub kind: String,
    pub quantity: Option<String>,
    pub amount: Option<String>,
    pub limit: Option<String>,
    pub reason: String,
}
impl Intent {
    pub fn valid(&self) -> bool {
        let valid = |s: &String| {
            s.len() <= 30
                && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                && D::from_str_exact(s).is_ok_and(|d| d > D::ZERO)
        };
        matches!(self.side.as_str(), "BUY" | "SELL")
            && !self.reason.trim().is_empty()
            && self.reason.len() <= 256
            && matches!((&self.quantity,&self.amount),(Some(q),None)|(None,Some(q)) if valid(q))
            && match self.kind.as_str() {
                "MARKET" => self.limit.is_none(),
                "LIMIT" => self.limit.as_ref().is_some_and(valid),
                _ => false,
            }
    }
    fn buy(&self) -> bool {
        self.side == "BUY"
    }
    fn market(&self) -> bool {
        self.kind == "MARKET"
    }
}
#[derive(Serialize, Deserialize)]
struct Order {
    id: usize,
    intent: Intent,
    qty: D,
    price: D,
    reserve: D,
}
fn up(d: D) -> D {
    (d * D::from(1_000_000_000_000i64)).ceil() / D::from(1_000_000_000_000i64)
}
fn fee(gross: D, rate: D) -> D {
    up(gross * rate)
}
pub fn event(events: &mut Vec<Value>, kind: &str, time: i64, payload: Value) {
    events.push(json!({"seq":events.len()+1,"type":kind,"timestamp_ms":time,"payload":payload}));
}
