use super::*;
type Check<T> = Result<T, &'static str>;
impl Market {
    pub fn increment(&self, kind: &str) -> Option<D> {
        self.rules
            .iter()
            .filter(|r| r.kind == kind)
            .filter_map(|r| r.increment)
            .find(|d| bounded(*d))
    }
    pub fn market_price(&self, price: D, buy: bool, p: &Policy) -> D {
        let adjustment = (p.spread_bps / D::TWO + p.slippage_bps) / D::from(10000);
        let tick = self.increment("price").expect("checked tick");
        if buy {
            (price * (D::ONE + adjustment) / tick).ceil() * tick
        } else {
            (price * (D::ONE - adjustment) / tick).floor() * tick
        }
    }
    fn filters(&self, i: &Intent, price: D, qty: D, reference: D) -> Check<()> {
        if !bounded(price) || !bounded(qty) {
            return Err("RANGE");
        }
        for r in &self.rules {
            let value = match r.kind.as_str() {
                "price" => price,
                "quantity" => qty,
                "market_quantity" if i.market() => qty,
                "notional" => price * qty,
                "price_multiplier" => price / reference,
                "bid_multiplier" if i.buy() => price / reference,
                "ask_multiplier" if !i.buy() => price / reference,
                _ => continue,
            };
            let market = i.market() && r.kind == "notional";
            if r.min.is_some_and(|m| value < m) && (!market || r.market_min != Some(false))
                || r.max.is_some_and(|m| m > D::ZERO && value > m)
                    && (!market || r.market_max != Some(false))
                || r.increment
                    .is_some_and(|step| step > D::ZERO && value % step != D::ZERO)
            {
                return Err(match r.kind.as_str() {
                    "notional" => "NOTIONAL",
                    "quantity" | "market_quantity" => "LOT_SIZE",
                    _ => "PRICE_FILTER",
                });
            }
        }
        Ok(())
    }
}
impl Book {
    pub(super) fn reserve(
        &self,
        id: usize,
        i: Intent,
        market: &Market,
        reference: D,
    ) -> Check<Order> {
        let p = &self.policy;
        if !market.order_types.contains(&i.kind) {
            return Err("UNSUPPORTED_TYPE");
        }
        if self.pending.len() >= p.max_open as usize {
            return Err("OPEN_LIMIT");
        }
        if self.recent.len() >= p.max_per_hour as usize {
            return Err("FREQUENCY");
        }
        let parse = |s: &str| {
            D::from_str_exact(s)
                .ok()
                .filter(|d| bounded(*d))
                .ok_or("RANGE")
        };
        let price = match i.limit.as_deref() {
            Some(s) => parse(s)?,
            None => market.market_price(reference, i.buy(), p),
        };
        if !bounded(price) {
            return Err("PRICE_FILTER");
        }
        let qty = match (&i.quantity, &i.amount) {
            (Some(q), None) => parse(q)?,
            (None, Some(a)) => {
                let step = market.increment("quantity").ok_or("LOT_SIZE")?;
                let amount = parse(a)?;
                let units = amount
                    .checked_div(price)
                    .and_then(|v| v.checked_div(step))
                    .ok_or("RANGE")?;
                let qty = units.floor() * step;
                if qty * price > amount {
                    return Err("RANGE");
                }
                qty
            }
            _ => return Err("INVALID_INTENT"),
        };
        market.filters(&i, price, qty, reference)?;
        let gross = price * qty;
        if gross > p.max_order {
            return Err("ORDER_SIZE");
        }
        let held = self
            .ledger
            .positions
            .get(&i.instrument)
            .copied()
            .unwrap_or_default();
        let same = || {
            self.pending
                .iter()
                .filter(|o| o.intent.instrument == i.instrument)
        };
        let total = held + same().filter(|o| o.intent.buy()).map(|o| o.qty).sum::<D>() + qty;
        for rule in &market.rules {
            if rule.kind == "max_position"
                && i.buy()
                && rule.max.is_some_and(|m| m > D::ZERO && total > m)
            {
                return Err("POSITION_LIMIT");
            }
            if rule.kind == "max_orders"
                && rule
                    .max
                    .is_some_and(|m| D::from(same().count() as u32) >= m)
            {
                return Err("OPEN_LIMIT");
            }
        }
        let reserve = if i.buy() {
            if total * price.max(reference) > p.max_exposure {
                return Err("EXPOSURE");
            }
            let cost = gross + fee(gross, p.rate(i.market()));
            if cost > self.available() {
                return Err("BUDGET");
            }
            cost
        } else {
            let locked = same().filter(|o| !o.intent.buy()).map(|o| o.qty).sum::<D>();
            if qty + locked > held {
                return Err("INVENTORY");
            }
            D::ZERO
        };
        Ok(Order {
            id,
            intent: i,
            price,
            qty,
            reserve,
        })
    }
    pub(super) fn executable(
        &self,
        o: &Order,
        market: &Market,
        bar: &Candle,
        reference: D,
        used: D,
    ) -> Check<(D, D)> {
        let i = &o.intent;
        let price = if i.market() {
            market.market_price(bar.open, i.buy(), &self.policy)
        } else {
            o.price
        };
        market.filters(i, price, o.qty, reference)?;
        if used + o.qty > bar.volume * self.policy.participation {
            return Err("LIQUIDITY");
        }
        let gross = o.qty * price;
        if gross > self.policy.max_order {
            return Err("ORDER_SIZE");
        }
        let fees = fee(gross, self.policy.rate(i.market()));
        if i.buy() {
            if gross + fees > o.reserve {
                return Err("GAP_BUDGET");
            }
            let held = self
                .ledger
                .positions
                .get(&i.instrument)
                .copied()
                .unwrap_or_default();
            if (held + o.qty) * price > self.policy.max_exposure {
                return Err("EXPOSURE");
            }
        } else if fees >= gross {
            return Err("DUST");
        }
        Ok((price, fees))
    }
}
