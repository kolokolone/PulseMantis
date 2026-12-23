pub use rust_decimal::Decimal;
use serde::Serialize;
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct VenueId(pub String);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Mode {
    Backtest,
    Paper,
    Demo,
    Live,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Environment {
    Public,
    Demo,
    Testnet,
    ProductionPrivate,
}
#[derive(Clone, Debug, Serialize)]
pub struct Instrument {
    pub venue: VenueId,
    pub environment: Environment,
    pub symbol: String,
    pub base: String,
    pub quote: String,
}
pub struct Account {
    pub venue: VenueId,
    pub environment: Environment,
    pub id: String,
}
mod candles;
pub use candles::*;
pub enum Side {
    Buy,
    Sell,
}
pub struct Order {
    pub client_id: String,
    pub instrument: Instrument,
    pub side: Side,
    pub quantity: Decimal,
    pub limit: Option<Decimal>,
}
pub struct Fill {
    pub id: String,
    pub client_id: String,
    pub quantity: Decimal,
    pub price: Decimal,
    pub fee: Decimal,
    pub fee_asset: String,
    pub time_ms: i64,
}
pub struct Balance {
    pub asset: String,
    pub free: Decimal,
    pub reserved: Decimal,
}

#[derive(Serialize, Clone, Debug)]
pub struct Listing {
    pub instrument: Instrument,
    pub status: String,
    pub order_types: Vec<String>,
    pub rules: Vec<MarketRule>,
}
#[derive(Serialize, serde::Deserialize, Clone, Debug)]
pub struct MarketRule {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_minutes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_min: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_max: Option<bool>,
    pub min: Option<Decimal>,
    pub max: Option<Decimal>,
    pub increment: Option<Decimal>,
}
pub use rust_decimal::prelude::ToPrimitive;
