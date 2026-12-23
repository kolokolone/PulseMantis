use super::*;
use ledger::Ledger;
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize)]
pub struct Book {
    paper: bool,
    pub(super) policy: Policy,
    pub(super) ledger: Ledger,
    pub(super) pending: Vec<Order>,
    pub(super) recent: VecDeque<i64>,
    next: usize,
    pub events: Vec<Value>,
    currency: String,
    run_id: String,
}
impl Book {
    pub fn new(policy: Policy, currency: String) -> Self {
        Self::with_run_id(policy, currency, "benchmark".into())
    }
    pub fn with_run_id(policy: Policy, currency: String, run_id: String) -> Self {
        Self {
            paper: false,
            ledger: Ledger::new(policy.capital),
            policy,
            pending: vec![],
            recent: VecDeque::new(),
            next: 0,
            events: vec![],
            currency,
            run_id,
        }
    }
    pub fn paper(policy: Policy, currency: String, id: String) -> Self {
        Self {
            paper: true,
            ..Self::with_run_id(policy, currency, id)
        }
    }
    pub fn cancel(&mut self, time: i64, reason: &str) {
        for o in self.pending.drain(..) {
            event(
                &mut self.events,
                "orders",
                time,
                json!({"id":o.id,"status":"CANCELLED","instrument":o.intent.instrument,"reason":reason}),
            );
        }
    }
    pub fn check(&self, prices: &Prices) -> bool {
        self.available() >= D::ZERO && self.ledger.reconciled(self.policy.capital, prices)
    }
    pub fn account(&self) -> Value {
        let mut m = self.metrics();
        m["available"] = json!(self.available());
        m["reserved"] = json!(self.ledger.cash - self.available());
        m["lots"] = self.ledger.lots();
        m["open_orders"] = json!(self.pending);
        m
    }
    pub fn available(&self) -> D {
        self.ledger.cash - self.pending.iter().map(|o| o.reserve).sum::<D>()
    }
    pub fn positions(&self) -> &Prices {
        &self.ledger.positions
    }
    pub fn decide(
        &mut self,
        i: Intent,
        markets: &Markets,
        prices: &Prices,
        time: i64,
        blocked: Option<&str>,
    ) {
        self.next += 1;
        let id = self.next;
        event(
            &mut self.events,
            "signals",
            time,
            json!({"id":id,"intent":i}),
        );
        while self.recent.front().is_some_and(|t| time - *t >= 3600000) {
            self.recent.pop_front();
        }
        let candidate = if let Some(reason) = blocked {
            Err(reason)
        } else if !i.valid() {
            Err("INVALID_INTENT")
        } else if let (Some(m), Some(price)) =
            (markets.get(&i.instrument), prices.get(&i.instrument))
        {
            self.reserve(id, i.clone(), m, *price)
        } else {
            Err("UNKNOWN_INSTRUMENT")
        };
        let reason = candidate.as_ref().err().copied();
        tracing::debug!(
            run_id = %self.run_id,
            mode = if self.paper {"PAPER"} else {"BACKTEST"},
            order_id = id,
            instrument = %i.instrument,
            accepted = reason.is_none(),
            reason = ?reason,
            "simulated strategy decision"
        );
        event(
            &mut self.events,
            "risk",
            time,
            json!({"id":id,"accepted":reason.is_none(),"reason":reason}),
        );
        if let Ok(o) = candidate {
            self.recent.push_back(time);
            event(
                &mut self.events,
                "orders",
                time,
                json!({"id":id,"status":"OPEN","instrument":i.instrument,"side":i.side,"kind":i.kind,"price":o.price,"quantity":o.qty,"cash_reserved":o.reserve,"inventory_reserved":if i.buy(){D::ZERO}else{o.qty}}),
            );
            self.pending.push(o);
        }
    }
    pub fn settle(&mut self, markets: &Markets, index: usize, previous: &Prices) -> Vec<Value> {
        let mut used = Prices::new();
        let mut fills = vec![];
        let mut crossed = BTreeSet::new();
        let touches = |o: &Order| {
            let bar = &markets[&o.intent.instrument].bars[index];
            !o.intent.market()
                && if o.intent.buy() {
                    bar.low < o.price
                } else {
                    bar.high > o.price
                }
        };
        for o in &self.pending {
            if touches(o) {
                crossed.insert((o.intent.instrument.clone(), o.intent.buy()));
            }
        }
        for o in std::mem::take(&mut self.pending) {
            let pair = &o.intent.instrument;
            let market = &markets[pair];
            let bar = &market.bars[index];
            let time = bar.close_ms + 1;
            let volume = used.entry(pair.clone()).or_default();
            let result = if !o.intent.market() && !touches(&o) {
                Err("EXPIRED")
            } else if !o.intent.market() && crossed.contains(&(pair.clone(), !o.intent.buy())) {
                Err("AMBIGUOUS_LIMITS")
            } else {
                self.executable(&o, market, bar, previous[pair], *volume)
            };
            tracing::debug!(
                run_id = %self.run_id,
                mode = if self.paper {"PAPER"} else {"BACKTEST"},
                order_id = o.id,
                instrument = %pair,
                filled = result.is_ok(),
                reason = ?result.as_ref().err(),
                "simulated order"
            );
            event(
                &mut self.events,
                "orders",
                time,
                json!({"id":o.id,"instrument":pair,"status":if result.is_ok(){"FILLED"}else{"EXPIRED"},"reason":result.as_ref().err()}),
            );
            if let Ok((price, fees)) = result {
                *volume += o.qty;
                let fill = json!({"id":o.id,"order_id":o.id,"instrument":pair,"side":o.intent.side,"price":price,"quantity":o.qty,"fee":fees,"fee_asset":self.currency,"timestamp_ms":time});
                event(&mut self.events, "fills", time, fill.clone());
                self.ledger.apply(&o, price, fees, time, &mut self.events);
                fills.push(fill);
            }
        }
        fills
    }
    pub fn close(&mut self, prices: &Prices, time: i64) -> Option<&'static str> {
        self.ledger.mark(prices);
        event(
            &mut self.events,
            "equity",
            time,
            json!({"equity":self.ledger.equity,"cash":self.ledger.cash,"drawdown":self.ledger.dd,"positions":self.ledger.positions,"prices":prices}),
        );
        if self.policy.capital - self.ledger.equity >= self.policy.max_loss {
            Some("MAX_LOSS")
        } else if self.ledger.dd >= self.policy.max_drawdown {
            Some("MAX_DRAWDOWN")
        } else {
            None
        }
    }
    pub fn reconciled(&self, prices: &Prices) -> bool {
        self.pending.is_empty() && self.ledger.reconciled(self.policy.capital, prices)
    }
    pub fn metrics(&self) -> Value {
        self.ledger.metrics(self.policy.capital)
    }
    /// Passive control portfolio, with the same market filters and fee model.
    pub fn benchmark(&self, markets: &Markets, index: usize, last: &Prices) -> Option<Value> {
        if markets.len() != 1 {
            return None;
        }
        let (pair, m) = markets.first_key_value()?;
        let bar = &m.bars[index];
        let mut p = self.policy.clone();
        let rate = p.rate(true);
        p.max_order = p.capital;
        p.max_exposure = p.capital;
        let step = m.increment("quantity")?;
        let price = m.market_price(bar.open, true, &p);
        if !bounded(price) {
            return None;
        }
        let mut qty = (p.capital / (D::ONE + rate) / price)
            .checked_div(step)?
            .floor()
            * step;
        if qty * price + fee(qty * price, rate) > p.capital {
            qty -= step
        }
        let mut other = Self::with_run_id(p, self.currency.clone(), "benchmark".into());
        let intent = Intent {
            instrument: pair.clone(),
            side: "BUY".into(),
            kind: "MARKET".into(),
            reason: "buy_and_hold".into(),
            quantity: Some(qty.normalize().to_string()),
            amount: None,
            limit: None,
        };
        let order = other.reserve(1, intent, m, bar.open).ok()?;
        other.pending.push(order);
        other
            .settle(markets, index, &Prices::from([(pair.clone(), bar.open)]))
            .first()?;
        other.ledger.mark(last);
        Some(other.metrics())
    }
}
#[cfg(test)]
mod tests;
