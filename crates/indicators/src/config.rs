use super::VERSION;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub revision: i64,
    pub period: usize,
    pub deviations: f64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            revision: 1,
            period: 20,
            deviations: 2.0,
        }
    }
}
impl Config {
    pub fn valid(self) -> bool {
        self.revision > 0
            && (2..=200).contains(&self.period)
            && (0.1..=5.).contains(&self.deviations)
    }
    pub fn catalog(self) -> Value {
        let mut definitions = json!([
 {"indicator_id":"sma","label":"Moyenne mobile simple","family":"trend","source":"close","outputs":["sma"],"unit":"price","placement":"overlay"},
 {"indicator_id":"bollinger","label":"Bandes de Bollinger","family":"volatility","source":"close","deviations":self.deviations,"variance":"population","outputs":["lower","sma","upper"],"unit":"price","placement":"overlay"},
 {"indicator_id":"volume_sma","label":"Volume moyen","family":"volume","source":"volume","outputs":["volume_sma"],"unit":"base","placement":"volume"}]);
        for def in definitions.as_array_mut().unwrap() {
            def["status"] = json!("IMPLEMENTED");
            def["version"] = json!(VERSION);
            def["lookback"] = json!(self.period);
            def["warmup"] = json!(self.period);
            def["gap"] = json!("reset");
            def["parameters"] = json!({"period":{"type":"integer","minimum":2,"maximum":200,"default":20,"value":self.period}});
            if def["indicator_id"] == "bollinger" {
                def["parameters"]["deviations"] = json!({"type":"number","minimum":0.1,"maximum":5.0,"default":2.0,"value":self.deviations});
            }
        }
        json!({"profile":self,"algorithm_version":VERSION,"input":"closed_ohlcv","period":self.period,"warmup":self.period,"gap":"reset","definitions":definitions})
    }
}
