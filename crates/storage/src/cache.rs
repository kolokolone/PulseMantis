use domain::Candle;
use indicators::Values;
use std::collections::HashMap;

/// Bounded cache of computed indicator series. Any candle write bumps the generation,
/// so a read that started before the commit can never reinsert stale values.
pub(super) const CAPACITY: usize = 32;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub profile: String,
    pub revision: i64,
    pub instrument: i64,
    pub timeframe: String,
    pub from_ms: i64,
    pub to_ms: i64,
}

#[derive(Clone)]
pub(super) struct Series {
    pub bars: Vec<Candle>,
    pub points: Vec<Values>,
}

#[derive(Default)]
pub(super) struct Cache {
    generation: u64,
    entries: HashMap<Key, Series>,
}

impl Cache {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn get(&self, key: &Key, generation: u64) -> Option<Series> {
        (self.generation == generation)
            .then(|| self.entries.get(key).cloned())
            .flatten()
    }
    pub fn insert(&mut self, key: Key, generation: u64, series: Series) {
        if self.generation != generation {
            return;
        }
        if self.entries.len() >= CAPACITY && !self.entries.contains_key(&key) {
            self.entries.clear();
        }
        self.entries.insert(key, series);
    }
    pub fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: i64) -> Key {
        Key {
            profile: "standard".into(),
            revision: 1,
            instrument: n,
            timeframe: "1m".into(),
            from_ms: 0,
            to_ms: 1,
        }
    }
    fn series() -> Series {
        Series {
            bars: vec![],
            points: vec![],
        }
    }
    #[test]
    fn entries_are_scoped_to_generation_and_invalidated() {
        let mut cache = Cache::default();
        let generation = cache.generation();
        cache.insert(key(1), generation, series());
        assert!(cache.get(&key(1), generation).is_some());
        assert!(cache.get(&key(1), generation + 1).is_none());
        cache.invalidate();
        assert!(cache.get(&key(1), generation).is_none());
        assert!(cache.entries.is_empty());
    }
    #[test]
    fn capacity_stays_bounded() {
        let mut cache = Cache::default();
        let generation = cache.generation();
        for n in 0..(CAPACITY as i64 + 4) {
            cache.insert(key(n), generation, series());
            assert!(cache.entries.len() <= CAPACITY);
        }
        assert!(cache.get(&key(CAPACITY as i64 + 3), generation).is_some());
    }
    #[test]
    fn stale_generation_insert_is_ignored() {
        let mut cache = Cache::default();
        let generation = cache.generation();
        cache.invalidate();
        cache.insert(key(1), generation, series());
        assert!(cache.entries.is_empty());
    }
}
