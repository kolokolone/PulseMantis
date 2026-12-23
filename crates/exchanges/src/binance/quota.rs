use super::*;
use reqwest::header::HeaderMap;
use serde::Deserialize;
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("UTC")
        .as_secs()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Limit {
    rate_limit_type: String,
    interval: String,
    interval_num: u64,
    limit: u64,
}

struct Bucket {
    period: u64,
    limit: u64,
    used: u64,
    epoch: u64,
    header: Option<String>,
}
impl Bucket {
    fn roll(&mut self, now: u64) {
        let epoch = now / self.period;
        if epoch > self.epoch {
            self.epoch = epoch;
            self.used = 0;
        }
    }
    fn cost(&self, weight: u64) -> u64 {
        if self.header.is_some() { weight } else { 1 }
    }
}
pub(super) struct Budget {
    buckets: Vec<Bucket>,
    blocked_until: u64,
    sockets: VecDeque<u64>,
}
impl Default for Budget {
    fn default() -> Self {
        // Conservative local ceiling before the first exchangeInfo response.
        Self {
            buckets: vec![
                Bucket {
                    period: 300,
                    limit: 6000,
                    used: 0,
                    epoch: 0,
                    header: None,
                },
                Bucket {
                    period: 60,
                    limit: 1200,
                    used: 0,
                    epoch: 0,
                    header: Some("x-mbx-used-weight-1m".into()),
                },
            ],
            blocked_until: 0,
            sockets: VecDeque::new(),
        }
    }
}
impl Budget {
    pub fn configure(&mut self, limits: Vec<Limit>) -> Result<()> {
        let mut next = Vec::<Bucket>::new();
        for rule in limits {
            let weighted = match rule.rate_limit_type.as_str() {
                "REQUEST_WEIGHT" => true,
                "RAW_REQUESTS" => false,
                _ => continue,
            };
            let (unit, suffix) = match rule.interval.as_str() {
                "SECOND" => (1, "s"),
                "MINUTE" => (60, "m"),
                "HOUR" => (3600, "h"),
                "DAY" => (86400, "d"),
                _ => return Err(Error::InvalidResponse),
            };
            let period = rule
                .interval_num
                .checked_mul(unit)
                .filter(|p| *p > 0)
                .ok_or(Error::InvalidResponse)?;
            let header =
                weighted.then(|| format!("x-mbx-used-weight-{}{suffix}", rule.interval_num));
            let matches = |b: &Bucket| b.period == period && b.header == header;
            if rule.limit == 0 || next.iter().any(matches) {
                return Err(Error::InvalidResponse);
            }
            let old = self.buckets.iter().find(|b| matches(b));
            next.push(Bucket {
                period,
                limit: rule.limit,
                used: old.map_or(0, |b| b.used),
                epoch: old.map_or(0, |b| b.epoch),
                header,
            });
        }
        if !next.iter().any(|b| b.header.is_some()) {
            return Err(Error::InvalidResponse);
        }
        self.buckets = next;
        Ok(())
    }
    fn check(&self, now: u64) -> Result<()> {
        if self.blocked_until > now {
            return Err(Error::RateLimited(self.blocked_until - now));
        }
        Ok(())
    }
    pub fn socket(&mut self, now: u64) -> Result<()> {
        self.check(now)?;
        while self
            .sockets
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= 300)
        {
            self.sockets.pop_front();
        }
        if self.sockets.len() >= 300 {
            return Err(Error::RateLimited(
                300 - now.saturating_sub(self.sockets[0]),
            ));
        }
        self.sockets.push_back(now);
        Ok(())
    }
    // Reserve all windows atomically before sending. A transport error may still have cost weight.
    pub fn reserve(&mut self, weight: u64, now: u64) -> Result<()> {
        self.check(now)?;
        let mut wait = 0;
        for b in &mut self.buckets {
            b.roll(now);
            if b.cost(weight) > b.limit.saturating_sub(b.used) {
                wait = wait.max(b.period - now % b.period);
            }
        }
        if wait > 0 {
            return Err(Error::RateLimited(wait));
        }
        for b in &mut self.buckets {
            b.used += b.cost(weight);
        }
        Ok(())
    }
    pub fn observe(&mut self, status: u16, headers: &HeaderMap, now: u64) -> Result<()> {
        let number = |key: &str| headers.get(key)?.to_str().ok()?.parse::<u64>().ok();
        for b in &mut self.buckets {
            b.roll(now);
            if let Some(used) = b.header.as_deref().and_then(number) {
                b.used = b.used.max(used)
            }
        }
        if matches!(status, 418 | 429) {
            let seconds = number("retry-after").unwrap_or(300).max(1);
            self.blocked_until = self
                .blocked_until
                .max(now.saturating_add(seconds).saturating_add(1));
            return self.check(now);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_windows_are_atomic_and_refresh_does_not_reset_usage() {
        let limits = || {
            serde_json::from_value(json!([
            {"rateLimitType":"REQUEST_WEIGHT","interval":"MINUTE","intervalNum":1,"limit":25},
            {"rateLimitType":"RAW_REQUESTS","interval":"MINUTE","intervalNum":5,"limit":2}
            ]))
            .unwrap()
        };
        let mut b = Budget::default();
        b.configure(limits()).unwrap();
        b.reserve(20, 1).unwrap();
        let mut h = HeaderMap::new();
        h.insert("x-mbx-used-weight-1m", "24".parse().unwrap());
        b.observe(200, &h, 2).unwrap();
        b.configure(limits()).unwrap();
        assert_eq!(b.reserve(2, 3), Err(Error::RateLimited(57)));
        b.reserve(1, 3).unwrap();
        assert_eq!(b.reserve(1, 61), Err(Error::RateLimited(239)));
        b.reserve(2, 300).unwrap();
    }
    #[test]
    fn bans_cover_all_providers_but_not_other_factories() {
        let factory = Binance::new().unwrap();
        let other = Binance::new().unwrap();
        let spot = factory.spot.clone();
        let mut h = HeaderMap::new();
        h.insert("retry-after", "600".parse().unwrap());
        assert_eq!(
            spot.quota.lock().unwrap().observe(418, &h, 10),
            Err(Error::RateLimited(601))
        );
        let mut b = factory.spot.quota.lock().unwrap();
        assert_eq!(
            b.observe(429, &HeaderMap::new(), 11),
            Err(Error::RateLimited(600))
        );
        assert_eq!(b.reserve(1, 12), Err(Error::RateLimited(599)));
        assert_eq!(b.socket(610), Err(Error::RateLimited(1)));
        other.spot.quota.lock().unwrap().reserve(20, 12).unwrap();
        b.socket(611).unwrap();
    }
    #[test]
    fn parallel_reservations_cannot_overspend() {
        let spot = Binance::new().unwrap().spot;
        spot.quota.lock().unwrap().reserve(1190, 1).unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(12));
        let threads: Vec<_> = (0..12)
            .map(|_| {
                let spot = spot.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    spot.quota.lock().unwrap().reserve(2, 1).is_ok()
                })
            })
            .collect();
        assert_eq!(
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .filter(|ok| *ok)
                .count(),
            5
        );
    }
    #[test]
    fn rolling_socket_limit() {
        let mut b = Budget::default();
        for _ in 0..300 {
            b.socket(9).unwrap();
        }
        assert_eq!(b.socket(308), Err(Error::RateLimited(1)));
        b.socket(309).unwrap();
    }
    #[test]
    fn limit_changes_preserve_accounting_under_concurrent_reservations() {
        let spot = Binance::new().unwrap().spot;
        let limits = |limit: u64| {
            serde_json::from_value(json!([
                {"rateLimitType":"REQUEST_WEIGHT","interval":"MINUTE","intervalNum":1,"limit":limit}
            ]))
            .unwrap()
        };
        {
            let mut b = spot.quota.lock().unwrap();
            b.configure(limits(20)).unwrap();
            b.reserve(18, 1).unwrap();
        }
        let barrier = Arc::new(std::sync::Barrier::new(9));
        let successes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let spot = spot.clone();
                let barrier = barrier.clone();
                let successes = successes.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    if spot.quota.lock().unwrap().reserve(2, 1).is_ok() {
                        successes.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                })
            })
            .collect();
        barrier.wait();
        {
            let mut b = spot.quota.lock().unwrap();
            b.configure(limits(20)).unwrap();
            assert_eq!(b.reserve(3, 1), Err(Error::RateLimited(59)));
            b.configure(limits(30)).unwrap();
        }
        for thread in threads {
            thread.join().unwrap();
        }
        let mut total = successes.load(std::sync::atomic::Ordering::Relaxed);
        let mut b = spot.quota.lock().unwrap();
        while b.reserve(2, 1).is_ok() {
            total += 1;
        }
        assert_eq!(total, 6);
        assert_eq!(b.buckets[0].used, 30);
        assert_eq!(b.reserve(1, 1), Err(Error::RateLimited(59)));
        assert_eq!(b.reserve(1, 61), Ok(()));
    }
    #[test]
    fn ban_under_concurrent_reservations_isolates_other_factory() {
        let banned = Binance::new().unwrap();
        let other = Binance::new().unwrap();
        let mut quota = banned.spot.quota.lock().unwrap();
        let threads: Vec<_> = (0..6)
            .map(|_| {
                let spot = banned.spot.clone();
                std::thread::spawn(move || {
                    (0..50)
                        .filter(|_| spot.quota.lock().unwrap().reserve(5, 100).is_err())
                        .count()
                })
            })
            .collect();
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", "60".parse().unwrap());
        assert_eq!(
            quota.observe(418, &headers, 100),
            Err(Error::RateLimited(61))
        );
        drop(quota);
        for thread in threads {
            assert_eq!(thread.join().unwrap(), 50);
        }
        other.spot.quota.lock().unwrap().reserve(200, 100).unwrap();
        assert!(other.spot.quota.lock().unwrap().reserve(1100, 100).is_err());
    }
}
