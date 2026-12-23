mod catalog;
mod history;
mod quota;
mod stream;
use std::sync::{Arc, Mutex};
#[derive(Clone)]
struct Spot {
    client: reqwest::Client,
    quota: Arc<Mutex<quota::Budget>>,
}
impl Spot {
    async fn fetch(
        &self,
        request: reqwest::RequestBuilder,
        max: usize,
        weight: u64,
    ) -> Result<Vec<u8>> {
        self.quota.lock().unwrap().reserve(weight, quota::clock())?;
        let mut response = request.send().await.map_err(|_| Error::Unavailable)?;
        let status = response.status().as_u16();
        self.quota
            .lock()
            .unwrap()
            .observe(status, response.headers(), quota::clock())?;
        if status != 200 {
            return Err(Error::Unavailable);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
            if bytes.len() + chunk.len() > max {
                return Err(Error::InvalidResponse);
            }
            bytes.extend_from_slice(&chunk)
        }
        Ok(bytes)
    }
}
use super::*;
use serde_json::{Value, json};
use std::time::Duration;

const VENUE: &str = "binance";
pub struct Binance {
    descriptor: Descriptor,
    spot: Spot,
}
impl Binance {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(25))
            .build()
            .map_err(|_| Error::InvalidConfiguration)?;
        let descriptor = Descriptor {
            venue_id: VenueId(VENUE.into()),
            name: "Binance Spot".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            environments: vec![Environment::Public],
            modes: vec![Mode::Backtest, Mode::Paper],
            data: vec![
                "instruments".into(),
                "candles".into(),
                "kline_stream".into(),
            ],
            order_types: vec![],
            limits: json!({"catalog_refresh_seconds":60,"timeframes":domain::INTERVALS.iter().map(|(key,_)|key).collect::<Vec<_>>()}),
            config_schema: json!({"type":"object","additionalProperties":false}),
            secret_fields: vec![],
        };
        Ok(Self {
            descriptor,
            spot: Spot {
                client,
                quota: Arc::default(),
            },
        })
    }
}
impl Factory for Binance {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }
    fn build(&self, env: Environment, config: &Value) -> Result<Providers> {
        if env != Environment::Public || config != &json!({}) {
            return Err(Error::InvalidConfiguration);
        }
        Ok(Providers {
            catalog: Some(Box::new(self.spot.clone())),
            market: Some(Box::new(self.spot.clone())),
            history: Some(Box::new(self.spot.clone())),
            account: None,
            execution: None,
        })
    }
}
