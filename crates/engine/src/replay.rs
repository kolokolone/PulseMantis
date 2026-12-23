use super::*;
use series::Series;
use std::time::Instant;

#[derive(Default, Serialize)]
pub struct Timing {
    pub indicators_us: u128,
    pub python_us: u128,
    pub simulation_us: u128,
    pub callbacks: usize,
}
pub struct Outcome {
    pub metrics: Value,
    pub events: Vec<Value>,
    pub timing: Timing,
}

pub trait Driver {
    fn invoke(&mut self, event: Value) -> impl Future<Output = Result<Vec<Intent>>> + Send;
    fn checkpoint(&mut self, done: usize) -> impl Future<Output = Result<()>> + Send;
}
struct Replay<'a> {
    snapshot: &'a Snapshot,
    series: Series,
    prices: Prices,
    book: Book,
    time: i64,
    timing: Timing,
}
impl Replay<'_> {
    async fn call(
        &mut self,
        driver: &mut impl Driver,
        callback: &str,
        pair: &str,
        data: Value,
        blocked: Option<&str>,
    ) -> Result<()> {
        let before = Instant::now();
        let event = json!({"callback":callback,"now_ms":self.time,"history":self.series.history(pair),"data":data,"positions":self.book.positions(),"budget":self.book.available(),"series":self.series.readings});
        let intents = driver.invoke(event).await?;
        self.timing.python_us += before.elapsed().as_micros();
        self.timing.callbacks += 1;
        let before = Instant::now();
        for i in intents {
            self.book
                .decide(i, &self.snapshot.markets, &self.prices, self.time, blocked);
            if self.book.events.len() > 40000 {
                return Err("EVENT_LIMIT");
            }
        }
        self.timing.simulation_us += before.elapsed().as_micros();
        Ok(())
    }
    fn advance(&mut self, index: usize) -> Result<()> {
        let start = Instant::now();
        self.prices = self.series.push(&self.snapshot.markets, index)?;
        self.timing.indicators_us += start.elapsed().as_micros();
        Ok(())
    }
}
pub async fn run(s: &Snapshot, driver: &mut impl Driver) -> Result<Outcome> {
    run_with_id(s, driver, "replay").await
}
pub async fn run_with_id(s: &Snapshot, driver: &mut impl Driver, run_id: &str) -> Result<Outcome> {
    let (pair, first) = s.markets.first_key_value().ok_or("EMPTY_DATASET")?;
    let mut r = Replay {
        snapshot: s,
        series: Series::new(s)?,
        prices: Prices::new(),
        book: Book::with_run_id(
            s.plan.risk.clone(),
            s.plan.currency.clone(),
            run_id.to_string(),
        ),
        time: s.plan.from_ms,
        timing: Timing::default(),
    };
    for index in 0..s.plan.warmup {
        r.advance(index)?;
    }
    driver.checkpoint(0).await?;
    r.call(driver, "on_start", pair, Value::Null, Some("START"))
        .await?;
    let mut stopped = None;
    let mut processed = 0;
    for index in s.plan.warmup..first.bars.len() {
        driver.checkpoint(processed).await?;
        r.time = first.bars[index].close_ms + 1;
        let start = Instant::now();
        let fills = r.book.settle(&s.markets, index, &r.prices);
        r.timing.simulation_us += start.elapsed().as_micros();
        r.advance(index)?;
        let start = Instant::now();
        stopped = r.book.close(&r.prices, r.time);
        // Keep the chart and the Python callback on the same Rust readings.
        let equity = r.book.events.last_mut().ok_or("INVALID_RESULT")?;
        equity["payload"]["indicators"] = json!(
            r.series
                .readings
                .iter()
                .map(|reading| { reading["value"].as_f64().map(|v| v.to_string()) })
                .collect::<Vec<_>>()
        );
        r.timing.simulation_us += start.elapsed().as_micros();
        let blocked = stopped.or((index + 1 == first.bars.len()).then_some("END_OF_DATA"));
        for fill in fills {
            let symbol = fill["instrument"]
                .as_str()
                .ok_or("INVALID_FILL")?
                .to_owned();
            r.call(driver, "on_fill", &symbol, fill, blocked).await?;
        }
        for symbol in s.markets.keys() {
            let bar = r.series.history(symbol).back().ok_or("DATA_GAP")?.clone();
            r.call(driver, "on_bar", symbol, bar, blocked).await?;
            processed += 1;
        }
        if r.book.events.len() > 40000 {
            return Err("EVENT_LIMIT");
        }
        if stopped.is_some() {
            break;
        }
    }
    driver.checkpoint(processed).await?;
    r.call(driver, "on_stop", pair, Value::Null, Some("STOP"))
        .await?;
    if !r.book.reconciled(&r.prices) {
        return Err("LEDGER_MISMATCH");
    }
    let mut metrics = r.book.metrics();
    statistics::append(
        &mut metrics,
        &r.book.events,
        s.plan.risk.capital,
        first.bars[0].close_ms + 1 - first.bars[0].open_ms,
    )?;
    metrics["benchmark"] = if s.plan.benchmark {
        r.book
            .benchmark(&s.markets, s.plan.warmup, &r.prices)
            .unwrap_or_default()
    } else {
        Value::Null
    };
    metrics["benchmark_reason"] = if !s.plan.benchmark {
        json!("DISABLED")
    } else if s.markets.len() != 1 {
        json!("MULTI_INSTRUMENT")
    } else if metrics["benchmark"].is_null() {
        json!("FILTERS_OR_LIQUIDITY")
    } else {
        Value::Null
    };
    metrics["processed"] = json!(processed);
    metrics["stop_reason"] = json!(stopped);
    metrics["currency"] = json!(s.plan.currency);
    Ok(Outcome {
        metrics,
        events: r.book.events,
        timing: r.timing,
    })
}
