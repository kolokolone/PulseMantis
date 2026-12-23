use domain::{Candle, ToPrimitive};
use serde::Serialize;
mod common;
mod config;
pub use common::{DEFINITIONS, known};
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
    #[serde(flatten)]
    pub extra: common::Extra,
}
#[derive(Default)]
pub struct Profile {
    config: Config,
    common: common::Window,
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
        let extra = self
            .common
            .push(candle, self.config.sma_period, self.next != Some(t))?;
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
            extra,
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
    fn common_reference_values() {
        // Three bars with a gap up in price, then a loss, and increasing volume.
        let mut profile = Profile::new(Config {
            sma_period: 3,
            ..Default::default()
        })
        .unwrap();
        let mut actual = None;
        for (i, (low, high, close)) in [(9, 11, 10), (13, 16, 14), (10, 13, 12)]
            .into_iter()
            .enumerate()
        {
            let bar = Candle {
                open: Decimal::from(close),
                close: Decimal::from(close),
                high: Decimal::from(high),
                low: Decimal::from(low),
                volume: Decimal::from(i + 1),
                ..sample(i as i64)
            };
            actual = Some(profile.push(&bar).unwrap().extra);
        }
        let actual = actual.unwrap();
        let expected = [
            ("ema", 12.),
            ("wma", 37. / 3.),
            ("vwma", 37. / 3.),
            ("vwap", 221. / 18.),
            ("rsi", 200. / 3.),
            ("roc", 20.),
            ("stochastic", 300. / 7.),
            ("williams_r", -400. / 7.),
            ("atr", 5.),
            ("stddev", (8_f64 / 3.).sqrt()),
            ("donchian_high", 16.),
            ("donchian_low", 9.),
            ("macd", 0.),
            ("macd_signal", 0.32),
            ("macd_hist", -0.32),
            ("obv", -1.),
            ("cmf", 1. / 18.),
            ("efficiency", 1. / 3.),
            ("zscore", 0.),
            ("drawdown", 1. / 7.),
            ("slope", 1.),
            ("log_return", (6_f64 / 7.).ln()),
        ];
        assert_eq!(expected.len(), DEFINITIONS.len());
        for (key, value) in expected {
            assert!((actual[key].unwrap() - value).abs() < 1e-12, "{key}");
        }
    }

    #[test]
    fn common_batch_stream_restart_and_gap() {
        let config = Config {
            sma_period: 3,
            ..Default::default()
        };
        let mut stream = Profile::new(config).unwrap();
        for i in 0..10 {
            stream.push(&sample(i)).unwrap();
        }
        let v = stream.push(&sample(10)).unwrap();
        let mut batch = Profile::new(config).unwrap();
        let expected = (8..=10)
            .map(|i| batch.push(&sample(i)).unwrap())
            .last()
            .unwrap();
        assert_eq!(v.extra, expected.extra);
        assert_eq!(v.extra.len(), DEFINITIONS.len());
        for (key, value) in [
            ("ema", 10.25),
            ("rsi", 100.),
            ("atr", 1.),
            ("slope", 1.),
            ("stochastic", 100.),
            ("donchian_low", 9.),
        ] {
            assert_eq!(v.extra[key], Some(value));
        }
        assert_eq!(v.extra["vwap"], None);
        assert!(
            stream
                .push(&sample(12))
                .unwrap()
                .extra
                .values()
                .all(Option::is_none)
        );
        for i in 13..=15 {
            let mut c = sample(i);
            c.close = Decimal::ONE;
            c.high = c.close;
            c.low = c.close;
            let row = stream.push(&c).unwrap();
            if i == 15 {
                assert!(row.extra["rsi"].is_none() && row.extra["zscore"].is_none());
            }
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
