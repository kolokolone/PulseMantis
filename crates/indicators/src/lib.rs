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
    pub volume_sma: Option<f64>,
    pub lower: Option<f64>,
    pub middle: Option<f64>,
    pub upper: Option<f64>,
}
#[derive(Default)]
pub struct Profile {
    config: Config,
    samples: VecDeque<(f64, f64)>,
    next: Option<i64>,
}
impl Profile {
    pub fn new(config: Config) -> Option<Self> {
        config.stored().then(|| Self {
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
        if self.samples.len() == self.config.warmup() {
            self.samples.pop_front();
        }
        self.samples.push_back((close, volume));
        let len = self.samples.len();
        let tail = |k: usize| self.samples.iter().skip(len - k);
        let sma = (len >= self.config.sma_period).then(|| {
            tail(self.config.sma_period)
                .map(|(price, _)| price)
                .sum::<f64>()
                / self.config.sma_period as f64
        });
        let volume_sma = (len >= self.config.volume_period).then(|| {
            tail(self.config.volume_period)
                .map(|(_, qty)| qty)
                .sum::<f64>()
                / self.config.volume_period as f64
        });
        let (lower, middle, upper) = if len >= self.config.bollinger_period {
            let k = self.config.bollinger_period;
            let mean = tail(k).map(|(price, _)| price).sum::<f64>() / k as f64;
            let variance = tail(k)
                .map(|(price, _)| (price - mean).powi(2))
                .sum::<f64>()
                / k as f64;
            let offset = self.config.bollinger_deviations * variance.sqrt();
            (Some(mean - offset), Some(mean), Some(mean + offset))
        } else {
            (None, None, None)
        };
        let status = if sma.is_some() && volume_sma.is_some() && middle.is_some() {
            "READY"
        } else {
            "WARMING_UP"
        };
        Some(Values {
            revision: self.config.revision,
            open_ms: t,
            status,
            samples: len,
            sma,
            volume_sma,
            lower,
            middle,
            upper,
        })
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
            sma_period: 2,
            volume_period: 2,
            bollinger_period: 2,
            bollinger_deviations: 1.5,
        };
        for period in [0, 1, 201] {
            assert!(
                Profile::new(Config {
                    sma_period: period,
                    ..config
                })
                .is_none()
            );
            assert!(
                Profile::new(Config {
                    volume_period: period,
                    ..config
                })
                .is_none()
            );
            assert!(
                Profile::new(Config {
                    bollinger_period: period,
                    ..config
                })
                .is_none()
            );
        }
        for deviations in [0., -1., 5.1, f64::NAN, f64::INFINITY] {
            assert!(
                Profile::new(Config {
                    bollinger_deviations: deviations,
                    ..config
                })
                .is_none()
            )
        }
        assert!(
            Profile::new(Config {
                revision: 0,
                ..config
            })
            .is_none()
        );
        let mut p = Profile::new(config).unwrap();
        assert_eq!(p.push(&sample(0)).unwrap().status, "WARMING_UP");
        let row = p.push(&sample(1)).unwrap();
        assert_eq!(
            (row.revision, row.sma, row.middle, row.lower, row.upper),
            (2, Some(1.5), Some(1.5), Some(0.75), Some(2.25))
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
        assert_eq!(row.middle, Some(10.5));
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
    #[test]
    fn independent_indicator_windows() {
        let config = Config {
            revision: 3,
            sma_period: 2,
            volume_period: 3,
            bollinger_period: 4,
            bollinger_deviations: 1.,
        };
        let mut p = Profile::new(config).unwrap();
        let bar = |i: u64| {
            let price = Decimal::new((i + 1) as i64, 0);
            Candle {
                volume: price,
                ..sample(i as i64)
            }
        };
        let row = p.push(&bar(0)).unwrap();
        assert_eq!((row.status, row.samples), ("WARMING_UP", 1));
        assert!(row.sma.is_none() && row.volume_sma.is_none() && row.middle.is_none());
        let row = p.push(&bar(1)).unwrap();
        assert_eq!(
            (row.status, row.sma, row.volume_sma, row.middle),
            ("WARMING_UP", Some(1.5), None, None)
        );
        let row = p.push(&bar(2)).unwrap();
        assert_eq!(
            (row.status, row.volume_sma, row.middle),
            ("WARMING_UP", Some(2.), None)
        );
        let row = p.push(&bar(3)).unwrap();
        assert_eq!(
            (row.status, row.sma, row.volume_sma, row.middle),
            ("READY", Some(3.5), Some(3.), Some(2.5))
        );
        let offset = 1.25_f64.sqrt();
        assert!((row.upper.unwrap() - (2.5 + offset)).abs() < 1e-12);
        assert!((row.lower.unwrap() - (2.5 - offset)).abs() < 1e-12);
        let row = p.push(&bar(4)).unwrap();
        assert_eq!((row.sma, row.middle), (Some(4.5), Some(3.5)));
    }
}
