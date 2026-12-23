use super::VERSION;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MIN_PERIOD: usize = 2;
pub const MAX_PERIOD: usize = 200;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub revision: i64,
    pub sma_period: usize,
    pub volume_period: usize,
    pub bollinger_period: usize,
    pub bollinger_deviations: f64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            revision: 1,
            sma_period: 20,
            volume_period: 20,
            bollinger_period: 20,
            bollinger_deviations: 2.0,
        }
    }
}
fn period(value: usize) -> bool {
    (MIN_PERIOD..=MAX_PERIOD).contains(&value)
}
impl Config {
    /// Revision 0 is accepted only for a create request; stored profiles use `stored`.
    pub fn valid(self) -> bool {
        self.revision >= 0
            && period(self.sma_period)
            && period(self.volume_period)
            && period(self.bollinger_period)
            && self.bollinger_deviations.is_finite()
            && (0.1..=5.).contains(&self.bollinger_deviations)
    }
    pub fn stored(self) -> bool {
        self.revision > 0 && self.valid()
    }
    pub fn warmup(self) -> usize {
        self.sma_period
            .max(self.volume_period)
            .max(self.bollinger_period)
    }
    pub fn catalog(self) -> Value {
        let mut definitions = json!([
            {"indicator_id":"sma","label":"Moyenne mobile simple","family":"trend","source":"close",
             "outputs":["sma"],"unit":"price","placement":"overlay",
             "parameters":{"period":{"type":"integer","minimum":MIN_PERIOD,"maximum":MAX_PERIOD,"default":20,"value":self.sma_period}}},
            {"indicator_id":"bollinger","label":"Bandes de Bollinger","family":"volatility","source":"close",
             "variance":"population","outputs":["lower","middle","upper"],"unit":"price","placement":"overlay",
             "parameters":{
               "period":{"type":"integer","minimum":MIN_PERIOD,"maximum":MAX_PERIOD,"default":20,"value":self.bollinger_period},
               "deviations":{"type":"number","minimum":0.1,"maximum":5.0,"default":2.0,"value":self.bollinger_deviations}}},
            {"indicator_id":"volume_sma","label":"Volume moyen","family":"volume","source":"volume",
             "outputs":["volume_sma"],"unit":"base","placement":"volume",
             "parameters":{"period":{"type":"integer","minimum":MIN_PERIOD,"maximum":MAX_PERIOD,"default":20,"value":self.volume_period}}}
        ]);
        for def in definitions.as_array_mut().unwrap() {
            let lookback = match def["indicator_id"].as_str() {
                Some("volume_sma") => self.volume_period,
                Some("bollinger") => self.bollinger_period,
                _ => self.sma_period,
            };
            def["status"] = json!("IMPLEMENTED");
            def["version"] = json!(VERSION);
            def["lookback"] = json!(lookback);
            def["warmup"] = json!(lookback);
            def["gap"] = json!("reset");
        }
        super::common::extend(definitions.as_array_mut().unwrap(), self.sma_period);
        json!({"profile":self,"algorithm_version":VERSION,"input":"closed_ohlcv","warmup":self.warmup(),"gap":"reset","definitions":definitions})
    }
}
