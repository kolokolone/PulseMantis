use crate::Decimal;
use serde::{Deserialize, Serialize};

pub const INTERVALS: [(&str, i64); 12] = [
    ("1m", 1),
    ("3m", 3),
    ("5m", 5),
    ("15m", 15),
    ("30m", 30),
    ("1h", 60),
    ("2h", 120),
    ("4h", 240),
    ("6h", 360),
    ("8h", 480),
    ("12h", 720),
    ("1d", 1440),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Candle {
    pub open_ms: i64,
    pub close_ms: i64,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
    pub quote_volume: Option<Decimal>,
    pub trades: Option<u64>,
    pub taker_base: Option<Decimal>,
    pub taker_quote: Option<Decimal>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub from_ms: i64,
    pub to_ms: i64,
}
pub fn interval_ms(frame: &str) -> Option<i64> {
    Some(INTERVALS.iter().find(|(k, _)| *k == frame)?.1 * 60000)
}
impl Window {
    /// UTC, inclusive open and exclusive end. The caller supplies the latest known market time.
    pub fn step(&self, now: i64, max: i64) -> Option<i64> {
        let step = interval_ms(&self.timeframe)?;
        (self.from_ms >= 0
            && self.from_ms < self.to_ms
            && self.to_ms <= now
            && self.from_ms % step == 0
            && self.to_ms % step == 0
            && (self.to_ms - self.from_ms) / step <= max
            && !self.venue.is_empty()
            && self.venue.len() <= 64
            && !self.symbol.is_empty()
            && self.symbol.len() <= 100)
            .then_some(step)
    }
}
impl Candle {
    pub fn valid(&self, step: i64) -> bool {
        step > 0
            && self.open_ms >= 0
            && self.open_ms % step == 0
            && self.open_ms.checked_add(step - 1) == Some(self.close_ms)
            && self.low > Decimal::ZERO
            && self.low <= self.open.min(self.close)
            && self.high >= self.open.max(self.close)
            && self.volume >= Decimal::ZERO
            && self.quote_volume.is_none_or(|v| v >= Decimal::ZERO)
            && self
                .taker_base
                .is_none_or(|v| v >= Decimal::ZERO && v <= self.volume)
            && self
                .taker_quote
                .is_none_or(|v| v >= Decimal::ZERO && self.quote_volume.is_none_or(|q| v <= q))
    }
}
