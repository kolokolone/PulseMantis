use super::*;
#[derive(Serialize, Deserialize)]
struct Lot {
    opened_ms: i64,
    qty: D,
    cost: D,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Ledger {
    pub cash: D,
    pub positions: Prices,
    lots: BTreeMap<String, VecDeque<Lot>>,
    fees: D,
    realized: D,
    wins: u32,
    trades: u32,
    gains: D,
    losses: D,
    turnover: D,
    peak: D,
    max_dd: D,
    pub equity: D,
    pub dd: D,
}
impl Ledger {
    pub fn new(cash: D) -> Self {
        Self {
            cash,
            positions: Prices::new(),
            lots: BTreeMap::new(),
            fees: D::ZERO,
            realized: D::ZERO,
            wins: 0,
            trades: 0,
            gains: D::ZERO,
            losses: D::ZERO,
            turnover: D::ZERO,
            peak: cash,
            max_dd: D::ZERO,
            equity: cash,
            dd: D::ZERO,
        }
    }
    /// An order is consumed once by the simulator. Reservations preclude short positions.
    pub fn apply(&mut self, order: &Order, price: D, fees: D, time: i64, events: &mut Vec<Value>) {
        let pair = &order.intent.instrument;
        let lots = self.lots.entry(pair.clone()).or_default();
        let pos = self.positions.entry(pair.clone()).or_default();
        let gross = order.qty * price;
        self.turnover += gross;
        self.fees += fees;
        let delta = if order.intent.buy() {
            *pos += order.qty;
            lots.push_back(Lot {
                opened_ms: time,
                qty: order.qty,
                cost: gross + fees,
            });
            -(gross + fees)
        } else {
            *pos -= order.qty;
            let mut left = order.qty;
            let mut cost = D::ZERO;
            let mut duration = D::ZERO;
            while left > D::ZERO {
                let lot = lots.front_mut().expect("reserved inventory");
                let take = left.min(lot.qty);
                let share = if take == lot.qty {
                    lot.cost
                } else {
                    (lot.cost * (take / lot.qty)).round_dp(12).min(lot.cost)
                };
                cost += share;
                duration += take * D::from(time - lot.opened_ms);
                lot.qty -= take;
                lot.cost -= share;
                left -= take;
                if lot.qty.is_zero() {
                    lots.pop_front();
                }
            }
            let pnl = gross - fees - cost;
            self.realized += pnl;
            self.trades += 1;
            if pnl > D::ZERO {
                self.wins += 1;
                self.gains += pnl
            } else {
                self.losses -= pnl
            }
            event(
                events,
                "trades",
                time,
                json!({"order_id":order.id,"instrument":pair,"quantity":order.qty,"cost":cost,"net_pnl":pnl,"duration_ms":duration/order.qty}),
            );
            gross - fees
        };
        self.cash += delta;
        event(
            events,
            "ledger",
            time,
            json!({"order_id":order.id,"instrument":pair,"cash_delta":delta,"cash":self.cash,"position":pos,"fee":fees}),
        );
    }
    pub fn mark(&mut self, prices: &Prices) {
        self.equity = self.cash
            + self
                .positions
                .iter()
                .map(|(s, q)| *q * prices[s])
                .sum::<D>();
        self.peak = self.peak.max(self.equity);
        self.dd = (self.peak - self.equity) / self.peak;
        self.max_dd = self.max_dd.max(self.dd);
    }
    // Independent check against remaining FIFO lots before publishing a result.
    pub fn reconciled(&self, capital: D, prices: &Prices) -> bool {
        let mut unrealized = D::ZERO;
        for (pair, lots) in &self.lots {
            let quantity = lots.iter().map(|lot| lot.qty).sum::<D>();
            if self.positions.get(pair) != Some(&quantity) {
                return false;
            }
            unrealized += quantity * prices[pair] - lots.iter().map(|lot| lot.cost).sum::<D>();
        }
        self.cash >= D::ZERO
            && (self.equity - capital - self.realized - unrealized)
                .round_dp(12)
                .is_zero()
    }
    pub fn lots(&self) -> Value {
        json!(self.lots)
    }
    pub fn metrics(&self, capital: D) -> Value {
        let pnl = self.equity - capital;
        json!({"capital":capital,"cash":self.cash,"positions":self.positions,"equity":self.equity,"realized":self.realized,"unrealized":pnl-self.realized,"pnl":pnl,"return":pnl/capital,"max_drawdown":self.max_dd,"fees":self.fees,"turnover":self.turnover,"trades":self.trades,"wins":self.wins,"win_rate":D::from(self.wins).checked_div(D::from(self.trades)),"profit_factor":self.gains.checked_div(self.losses)})
    }
}
