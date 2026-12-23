//! A frame contains only closed bars. Identical runs can share it without sharing money or Python state.
use super::*;
use series::Series;

pub struct Frame {
    series: Series,
    pub prices: Prices,
    pub time: i64,
    pub index: usize,
}
impl Frame {
    pub fn new(s: &Snapshot) -> Result<Self> {
        let mut series = Series::new(s)?;
        let bars = &s.markets.first_key_value().ok_or("EMPTY_DATASET")?.1.bars;
        let index = bars.len().checked_sub(1).ok_or("DATA_GAP")?;
        let mut prices = Prices::new();
        for i in 0..=index {
            prices = series.push(&s.markets, i)?;
        }
        Ok(Self {
            series,
            prices,
            time: bars[index].close_ms + 1,
            index,
        })
    }
    pub fn readings(&self) -> &[Value] {
        &self.series.readings
    }
    pub fn ready(&self) -> bool {
        self.readings().iter().all(|v| v["status"] == "READY")
    }
    pub fn bars(&self) -> Value {
        Value::Object(
            self.prices
                .keys()
                .map(|k| (k.clone(), self.series.history(k).back().unwrap().clone()))
                .collect(),
        )
    }
    pub fn settle(
        &self,
        s: &Snapshot,
        book: &mut Book,
        previous: &Prices,
    ) -> (Vec<Value>, Option<&'static str>) {
        let fills = book.settle(&s.markets, self.index, previous);
        let stop = book.close(&self.prices, self.time);
        (fills, stop)
    }
    pub fn callbacks(&self, first: bool, fills: Vec<Value>) -> Vec<Value> {
        let mut list = vec![];
        let event = |callback: &str, pair: &str, data: Value| json!({"callback":callback,"now_ms":self.time,"history":self.series.history(pair),"data":data,"series":self.readings()});
        if first {
            list.push(event(
                "on_start",
                self.prices.first_key_value().unwrap().0,
                Value::Null,
            ));
        }
        for fill in fills {
            list.push(event(
                "on_fill",
                fill["instrument"].as_str().unwrap(),
                fill.clone(),
            ));
        }
        if !first {
            for pair in self.prices.keys() {
                list.push(event(
                    "on_bar",
                    pair,
                    self.series.history(pair).back().unwrap().clone(),
                ));
            }
        }
        list
    }
}
