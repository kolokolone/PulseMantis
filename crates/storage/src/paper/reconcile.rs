//! Recover cash and inventory from confirmed events independently of the checkpoint.
use super::*;
use std::collections::BTreeMap;
#[derive(Default)]
pub(super) struct Journal {
    cash: Decimal,
    fees: Decimal,
    positions: BTreeMap<String, Decimal>,
    pending: Option<Value>,
    opened: BTreeMap<u64, String>,
}
fn amount(v: &Value) -> Option<Decimal> {
    Decimal::from_str_exact(v.as_str()?).ok()
}
impl Journal {
    pub fn new(r: &Record) -> Self {
        Self {
            cash: amount(&r.body["config"]["risk"]["capital"]).unwrap_or_default(),
            ..Default::default()
        }
    }
    pub fn accept(&mut self, e: &Value) -> Option<()> {
        let p = &e["payload"];
        match e["type"].as_str()? {
            "orders" => {
                let id = p["id"].as_u64()?;
                if p["status"] == "OPEN" {
                    self.opened.insert(id, p["instrument"].as_str()?.into());
                } else if self.opened.remove(&id).as_deref() != p["instrument"].as_str() {
                    return None;
                }
            }
            "fills" => {
                if self.pending.is_some() {
                    return None;
                }
                self.pending = Some(p.clone());
            }
            "ledger" => {
                let fill = self.pending.take()?;
                if fill["order_id"] != p["order_id"]
                    || fill["instrument"] != p["instrument"]
                    || fill["fee"] != p["fee"]
                {
                    return None;
                }
                let qty = amount(&fill["quantity"])?;
                let gross = amount(&fill["price"])?.checked_mul(qty)?;
                let fee = amount(&fill["fee"])?;
                let buy = fill["side"] == "BUY";
                let delta = if buy {
                    Decimal::ZERO.checked_sub(gross)?
                } else {
                    gross
                }
                .checked_sub(fee)?;
                self.cash = self.cash.checked_add(delta)?;
                self.fees = self.fees.checked_add(fee)?;
                let held = self
                    .positions
                    .entry(p["instrument"].as_str()?.into())
                    .or_default();
                *held = if buy {
                    held.checked_add(qty)?
                } else {
                    held.checked_sub(qty)?
                };
                if self.cash != amount(&p["cash"])?
                    || delta != amount(&p["cash_delta"])?
                    || *held != amount(&p["position"])?
                    || *held < Decimal::ZERO
                    || self.cash < Decimal::ZERO
                {
                    return None;
                }
            }
            _ => {}
        }
        Some(())
    }
    pub fn matches(&self, r: &Record) -> bool {
        let a = &r.body["account"];
        self.pending.is_none()
            && Some(self.cash) == amount(&a["cash"])
            && Some(self.fees) == amount(&a["fees"])
            && a["positions"].as_object().is_some_and(|p| {
                p.len() == self.positions.len()
                    && self
                        .positions
                        .iter()
                        .all(|(k, v)| amount(&a["positions"][k]) == Some(*v))
            })
            && a["open_orders"].as_array().is_some_and(|orders| {
                orders.len() == self.opened.len()
                    && orders.iter().all(|o| {
                        o["id"]
                            .as_u64()
                            .and_then(|id| self.opened.get(&id))
                            .is_some_and(|pair| o["intent"]["instrument"] == *pair)
                    })
            })
    }
}
