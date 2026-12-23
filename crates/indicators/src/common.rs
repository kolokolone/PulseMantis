//! Finite window variants. Rebuilding the last n bars is sufficient even after a gap.
use domain::{Candle, ToPrimitive};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
pub const DEFINITIONS: &[(&str, &str, &str, &str)] = &[
    ("ema", "EMA · fenêtre finie", "trend", "price"),
    ("wma", "Moyenne pondérée", "trend", "price"),
    ("vwma", "Moyenne pondérée par volume", "volume", "price"),
    ("vwap", "VWAP roulant HLC3", "volume", "price"),
    (
        "rsi",
        "RSI de Cutler · n−1 variations",
        "momentum",
        "percent",
    ),
    ("roc", "Variation entre bornes", "momentum", "percent"),
    (
        "stochastic",
        "Stochastique rapide %K",
        "momentum",
        "percent",
    ),
    ("williams_r", "Williams %R", "momentum", "percent"),
    ("atr", "True range moyen", "volatility", "price_delta"),
    (
        "stddev",
        "Écart type population",
        "volatility",
        "price_delta",
    ),
    ("donchian_high", "Donchian haut", "channel", "price"),
    ("donchian_low", "Donchian bas", "channel", "price"),
    (
        "macd",
        "MACD fenêtré · rapide 12n/26",
        "oscillator",
        "price_delta",
    ),
    (
        "macd_signal",
        "Signal EMA 9 du MACD fenêtré",
        "oscillator",
        "price_delta",
    ),
    (
        "macd_hist",
        "Histogramme MACD fenêtré",
        "oscillator",
        "price_delta",
    ),
    ("obv", "OBV relatif au début de fenêtre", "volume", "base"),
    ("cmf", "Chaikin Money Flow", "volume", "ratio"),
    ("efficiency", "Efficacité de Kaufman", "regime", "ratio"),
    ("zscore", "Score standardisé", "statistics", "ratio"),
    ("drawdown", "Repli depuis le maximum", "risk", "ratio"),
    ("slope", "Pente de régression", "statistics", "price_delta"),
    (
        "log_return",
        "Log-rendement une barre",
        "transform",
        "ratio",
    ),
];
pub fn known(name: &str) -> bool {
    matches!(name, "sma" | "middle" | "upper" | "lower" | "volume_sma")
        || DEFINITIONS.iter().any(|d| d.0 == name)
}
pub fn extend(defs: &mut Vec<Value>, n: usize) {
    for &(name, label, family, unit) in DEFINITIONS {
        defs.push(json!({"indicator_id":name,"label":label,"family":family,"unit":unit,"outputs":[name],"source":"closed_ohlcv","placement":if unit=="price"{"overlay"}else{"panel"},"lookback":n,"warmup":n,"gap":"reset","status":"IMPLEMENTED","version":1,"parameters":{"period":{"type":"integer","minimum":2,"maximum":200,"default":20,"value":n}}}));
    }
}
#[derive(Default)]
pub struct Window(VecDeque<[f64; 4]>);
pub type Extra = BTreeMap<&'static str, Option<f64>>;
impl Window {
    pub fn push(&mut self, c: &Candle, n: usize, reset: bool) -> Option<Extra> {
        if reset {
            self.0.clear();
        }
        if self.0.len() == n {
            self.0.pop_front();
        }
        self.0.push_back([
            c.high.to_f64()?,
            c.low.to_f64()?,
            c.close.to_f64()?,
            c.volume.to_f64()?,
        ]);
        let mut values: Extra = DEFINITIONS.iter().map(|d| (d.0, None)).collect();
        if self.0.len() < n {
            return Some(values);
        }
        let first = self.0[0][2];
        let last = self.0[n - 1][2];
        let k = n as f64;
        let mut prev = first;
        let (mut slow, mut fast, mut signal) = (first, first, 0.);
        let (mut gain, mut loss, mut tr, mut volume, mut pv, mut typical, mut obv, mut flow) =
            (0., 0., 0., 0., 0., 0., 0., 0.);
        let (mut high, mut low, mut peak) = (first, first, first);
        let (mut sum, mut weighted) = (0., 0.);
        for (i, &[h, l, x, v]) in self.0.iter().enumerate() {
            let delta = x - prev;
            high = high.max(h);
            low = low.min(l);
            peak = peak.max(x);
            if i > 0 {
                tr += h.max(prev) - l.min(prev);
            }
            gain += delta.max(0.);
            loss += (-delta).max(0.);
            if delta != 0. {
                obv += v * delta.signum();
            }
            if h > l {
                flow += v * (2. * x - h - l) / (h - l);
            }
            prev = x;
            slow += (x - slow) * 2. / (k + 1.);
            fast += (x - fast) * 2. / ((k * 12. / 26.).round() + 1.);
            signal += (fast - slow - signal) * 0.2;
            sum += x;
            weighted += (i + 1) as f64 * x;
            volume += v;
            pv += x * v;
            typical += (h + l + x) * v / 3.;
        }
        let mean = sum / k;
        let std = (self.0.iter().map(|b| (b[2] - mean).powi(2)).sum::<f64>() / k).sqrt();
        for (key, val) in [
            ("ema", slow),
            ("wma", weighted * 2. / (k * (k + 1.))),
            ("vwma", pv / volume),
            ("vwap", typical / volume),
            ("rsi", 100. * gain / (gain + loss)),
            ("roc", 100. * (last / first - 1.)),
            ("stochastic", 100. * (last - low) / (high - low)),
            ("williams_r", -100. * (high - last) / (high - low)),
            ("atr", tr / (k - 1.)),
            ("stddev", std),
            ("donchian_high", high),
            ("donchian_low", low),
            ("macd", fast - slow),
            ("macd_signal", signal),
            ("macd_hist", fast - slow - signal),
            ("obv", obv),
            ("cmf", flow / volume),
            ("efficiency", (last - first).abs() / (gain + loss)),
            ("zscore", (last - mean) / std),
            ("drawdown", 1. - last / peak),
            (
                "slope",
                (weighted - (k + 1.) * sum / 2.) * 12. / (k * (k * k - 1.)),
            ),
            ("log_return", (last / self.0[n - 2][2]).ln()),
        ] {
            values.insert(key, val.is_finite().then_some(val));
        }
        Some(values)
    }
}
