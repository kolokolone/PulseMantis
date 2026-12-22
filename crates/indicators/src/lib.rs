use domain::{Candle, ToPrimitive};
use serde::Serialize;
mod config;
pub use config::Config;
use std::collections::VecDeque;

pub const VERSION: i64 = 1;
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Values {
    pub revision: i64,
    pub open_ms: i64,
    pub status: &'static str,
    pub samples: usize,
    pub sma: Option<f64>,
    pub upper: Option<f64>,
    pub lower: Option<f64>,
    pub volume_sma: Option<f64>,
}
#[derive(Default)]
pub struct Profile {
    config: Config,
    samples: VecDeque<(f64, f64)>,
    next: Option<i64>,
}
impl Profile {
    pub fn new(config: Config) -> Option<Self> {
        config.valid().then(|| Self {
            config,
            ..Self::default()
        })
    }
    /// A gap starts a fresh warmup. Duplicate and out-of-order inputs never advance state.
    pub fn push(&mut self, candle: &Candle) -> Option<Values> {
        let t = candle.open_ms;
        if self.next.is_some_and(|n| t < n) {
            return None;
        }
        let close = candle.close.to_f64()?;
        let volume = candle.volume.to_f64()?;
        let next = candle.close_ms.checked_add(1)?;
        if self.next != Some(t) {
            self.samples.clear()
        }
        self.next = Some(next);
        if self.samples.len() == self.config.period {
            self.samples.pop_front();
        }
        self.samples.push_back((close, volume));
        let mut output = Values {
            revision: self.config.revision,
            open_ms: t,
            status: "WARMING_UP",
            samples: self.samples.len(),
            sma: None,
            upper: None,
            lower: None,
            volume_sma: None,
        };
        if self.samples.len() == self.config.period {
            // Fixed order over the window keeps replays independent of query boundaries.
            let (sum, vol) = self
                .samples
                .iter()
                .fold((0., 0.), |(p, v), (price, qty)| (p + price, v + qty));
            let avg = sum / self.config.period as f64;
            let variance = self
                .samples
                .iter()
                .map(|(p, _)| (p - avg).powi(2))
                .sum::<f64>()
                / self.config.period as f64;
            let offset = self.config.deviations * variance.sqrt();
            output.status = "READY";
            output.sma = Some(avg);
            output.volume_sma = Some(vol / self.config.period as f64);
            output.upper = Some(avg + offset);
            output.lower = Some(avg - offset);
        }
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Decimal;
    fn sample(i: i64) -> Candle {
        let p = Decimal::new(i + 1, 0);
        Candle {
            open_ms: i * 60000,
            close_ms: (i + 1) * 60000 - 1,
            open: p,
            low: p,
            high: p,
            close: p,
            volume: Decimal::ZERO,
            trades: None,
            quote_volume: None,
            taker_quote: None,
            taker_base: None,
        }
    }
    #[test]
    fn custom_window_and_parameter_bounds() {
        let config = Config {
            revision: 2,
            period: 2,
            deviations: 1.5,
        };
        for period in [0, 1, 201] {
            assert!(Profile::new(Config { period, ..config }).is_none())
        }
        for deviations in [0., -1., 5.1, f64::NAN, f64::INFINITY] {
            assert!(
                Profile::new(Config {
                    deviations,
                    ..config
                })
                .is_none()
            )
        }
        let mut p = Profile::new(config).unwrap();
        assert_eq!(p.push(&sample(0)).unwrap().status, "WARMING_UP");
        let row = p.push(&sample(1)).unwrap();
        assert_eq!(
            (row.revision, row.sma, row.lower, row.upper),
            (2, Some(1.5), Some(0.75), Some(2.25))
        );
        assert_eq!(p.push(&sample(2)).unwrap().sma, Some(2.5));
        assert_eq!(p.push(&sample(4)).unwrap().sma, None);
    }
    #[test]
    fn reference_restart_and_gap() {
        let mut p = Profile::default();
        for i in 0..19 {
            assert!(p.push(&sample(i)).unwrap().sma.is_none())
        }
        let row = p.push(&sample(19)).unwrap();
        assert_eq!(row.sma, Some(10.5));
        assert!((row.upper.unwrap() - (10.5 + 2. * 33.25_f64.sqrt())).abs() < 1e-12);
        assert_eq!(row.volume_sma, Some(0.));
        assert!(p.push(&sample(19)).is_none());
        let mut replay = Profile::default();
        for i in 1..20 {
            replay.push(&sample(i));
        }
        assert_eq!(p.push(&sample(20)), replay.push(&sample(20)));
        let gap = p.push(&sample(22)).unwrap();
        assert_eq!(gap.samples, 1);
        assert!(gap.lower.is_none());
    }
}
