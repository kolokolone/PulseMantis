use super::*;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Serialize)]
pub struct Descriptor {
    pub venue_id: VenueId,
    pub name: String,
    pub version: String,
    pub environments: Vec<Environment>,
    pub modes: Vec<Mode>,
    pub data: Vec<String>,
    pub order_types: Vec<String>,
    pub limits: Value,
    pub config_schema: Value,
    pub secret_fields: Vec<String>,
}
pub struct Providers {
    pub catalog: Option<Box<dyn InstrumentCatalog>>,
    pub market: Option<Box<dyn MarketDataProvider>>,
    pub history: Option<Box<dyn HistoricalDataProvider>>,
    pub account: Option<Box<dyn AccountProvider>>,
    pub execution: Option<Box<dyn ExecutionBroker>>,
}
pub trait Factory: Send + Sync {
    fn descriptor(&self) -> &Descriptor;
    fn build(&self, env: Environment, config: &Value) -> Result<Providers>;
}
#[derive(Default)]
pub struct ExchangeRegistry(BTreeMap<String, Box<dyn Factory>>);
impl ExchangeRegistry {
    pub fn supports_interval(&self, venue: &str, frame: &str) -> bool {
        self.0.get(venue).is_some_and(|factory| {
            let d = factory.descriptor();
            d.environments.contains(&Environment::Public)
                && d.data.iter().any(|k| k == "candles")
                && interval_ms(frame).is_some()
                && d.limits["timeframes"]
                    .as_array()
                    .is_some_and(|frames| frames.iter().any(|f| f == frame))
        })
    }
    pub fn register(&mut self, factory: Box<dyn Factory>) -> Result<()> {
        let key = &factory.descriptor().venue_id.0;
        if key.is_empty()
            || key.len() > 64
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || self.0.contains_key(key)
        {
            return Err(Error::InvalidConfiguration);
        }
        self.0.insert(key.clone(), factory);
        Ok(())
    }
    pub fn catalog(&self) -> Vec<&Descriptor> {
        self.0.values().map(|f| f.descriptor()).collect()
    }
    pub fn known(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }
    pub fn public_catalog(&self, id: &str) -> Result<Box<dyn InstrumentCatalog>> {
        self.public(id, "instruments")?
            .catalog
            .ok_or(Error::Unsupported)
    }
    pub fn public_market(&self, id: &str) -> Result<Box<dyn MarketDataProvider>> {
        self.public(id, "kline_stream")?
            .market
            .ok_or(Error::Unsupported)
    }
    pub fn public_history(&self, id: &str) -> Result<Box<dyn HistoricalDataProvider>> {
        self.public(id, "candles")?
            .history
            .ok_or(Error::Unsupported)
    }
    fn public(&self, id: &str, capability: &str) -> Result<Providers> {
        let f = self.0.get(id).ok_or(Error::Unsupported)?;
        let d = f.descriptor();
        if !d.environments.contains(&Environment::Public) || !d.data.iter().any(|k| k == capability)
        {
            return Err(Error::Unsupported);
        }
        let p = f.build(Environment::Public, &serde_json::json!({}))?;
        if p.execution.is_some() || p.account.is_some() {
            return Err(Error::InvalidConfiguration);
        }
        Ok(p)
    }
    pub fn resolve(
        &self,
        id: &VenueId,
        env: Environment,
        mode: Mode,
        config: &Value,
    ) -> Result<Providers> {
        let factory = self.0.get(&id.0).ok_or(Error::Unsupported)?;
        let d = factory.descriptor();
        if !d.environments.contains(&env)
            || !d.modes.contains(&mode)
            || !matches!(
                (mode, env),
                (Mode::Backtest | Mode::Paper, Environment::Public)
                    | (Mode::Demo, Environment::Demo)
                    | (Mode::Live, Environment::ProductionPrivate)
            )
        {
            return Err(Error::Unsupported);
        }
        let providers = factory.build(env, config)?;
        if env == Environment::Public
            && (providers.execution.is_some() || providers.account.is_some())
        {
            return Err(Error::InvalidConfiguration);
        }
        Ok(providers)
    }
}
