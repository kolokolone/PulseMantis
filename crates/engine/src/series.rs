use super::*;
use indicators::Profile;
use std::collections::{BTreeMap, VecDeque};

pub(super) struct Series {
    histories: BTreeMap<String, VecDeque<Value>>,
    profiles: BTreeMap<(String, usize), Profile>,
    pub readings: Vec<Value>,
    history: usize,
    frame: String,
    deps: Vec<Dependency>,
}
impl Series {
    pub fn new(s: &Snapshot) -> Result<Self> {
        let mut profiles = BTreeMap::new();
        for pair in s.markets.keys() {
            for &config in &s.profiles {
                profiles.insert(
                    (pair.clone(), config.sma_period),
                    Profile::new(config).ok_or("INDICATOR_CONFIG")?,
                );
            }
        }
        Ok(Self {
            histories: BTreeMap::new(),
            profiles,
            history: s.history,
            readings: vec![],
            frame: s.plan.timeframe.clone(),
            deps: s.dependencies.clone(),
        })
    }
    pub fn push(&mut self, markets: &Markets, index: usize) -> Result<Prices> {
        let mut prices = Prices::new();
        self.readings.clear();
        for (pair, m) in markets {
            let b = &m.bars[index];
            prices.insert(pair.clone(), b.close);
            let mut bar = json!(b);
            bar["instrument"] = json!(pair);
            bar["timeframe"] = json!(self.frame);
            let history = self.histories.entry(pair.clone()).or_default();
            if history.len() == self.history {
                history.pop_front();
            }
            history.push_back(bar);
            let mut outputs = BTreeMap::new();
            for d in &self.deps {
                if let std::collections::btree_map::Entry::Vacant(slot) = outputs.entry(d.period) {
                    let v = self
                        .profiles
                        .get_mut(&(pair.clone(), d.period))
                        .ok_or("INDICATOR_CONFIG")?
                        .push(b)
                        .ok_or("INDICATOR_ERROR")?;
                    slot.insert(json!(v));
                }
                let value = &outputs[&d.period][&d.name];

                self.readings.push(json!({"name":d.name,"period":d.period,"instrument":pair,"timeframe":self.frame,"timestamp_ms":b.close_ms+1,"status":if value.is_number(){"READY"}else if outputs[&d.period]["status"]=="READY"{"UNAVAILABLE"}else{"WARMING_UP"},"value":value}));
            }
        }
        Ok(prices)
    }
    pub fn history(&self, pair: &str) -> &VecDeque<Value> {
        &self.histories[pair]
    }
}
