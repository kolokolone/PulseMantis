mod registry;
use async_trait::async_trait;
use domain::*;
pub use registry::*;
#[derive(Debug, PartialEq)]
pub enum Error {
    Unsupported,
    InvalidResponse,
    Unavailable,
    Ambiguous,
    RateLimited(u64),
    InvalidConfiguration,
}
pub type Result<T> = std::result::Result<T, Error>;
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}
pub enum MarketEvent {
    Bar {
        bar: Candle,
        closed: bool,
        event_ms: i64,
    },
    Quote {
        bid: Decimal,
        ask: Decimal,
        time_ms: i64,
    },
}
#[async_trait]
pub trait MarketDataProvider: Send + Sync {
    async fn subscribe(
        &self,
        instrument: &Instrument,
        timeframe: &str,
    ) -> Result<Box<dyn Subscription>>;
    async fn server_time_ms(&self) -> Result<i64>;
}
#[async_trait]
pub trait Subscription: Send {
    async fn next(&mut self) -> Result<MarketEvent>;
}
#[async_trait]
pub trait HistoricalDataProvider: Send + Sync {
    async fn server_time_ms(&self) -> Result<i64>;
    async fn candles(
        &self,
        instrument: &Instrument,
        timeframe: &str,
        from_ms: i64,
        to_ms: i64,
        cursor: Option<&str>,
    ) -> Result<Page<Candle>>;
}
#[async_trait]
pub trait InstrumentCatalog: Send + Sync {
    async fn instruments(&self) -> Result<Vec<Listing>>;
}
#[async_trait]
pub trait AccountProvider: Send + Sync {
    async fn balances(&self, account: &Account) -> Result<Vec<Balance>>;
}
pub enum OrderStatus {
    Open,
    Partial,
    Filled,
    Cancelled,
    Rejected,
    Unknown,
}
#[async_trait]
pub trait ExecutionBroker: Send + Sync {
    async fn submit(&self, account: &Account, order: &Order) -> Result<OrderStatus>;
    async fn cancel(&self, account: &Account, order: &Order) -> Result<OrderStatus>;
    async fn status(&self, account: &Account, order: &Order) -> Result<OrderStatus>;
    async fn fills(&self, account: &Account, order: &Order) -> Result<Vec<Fill>>;
}

pub mod binance;
#[cfg(test)]
mod tests;
