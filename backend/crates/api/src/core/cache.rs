//! A tiny TTL cache for hot, read-mostly responses (e.g. the leaderboard's first page).
//! Time comes from the injected clock, so tests control expiry.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use serde_json::Value;
use time::{Duration, OffsetDateTime};

#[derive(Debug, Default)]
pub struct TtlCache(Mutex<HashMap<String, (OffsetDateTime, Value)>>);

impl TtlCache {
    /// The cached value for `key`, if still fresh at `now`.
    pub fn get(&self, key: &str, now: OffsetDateTime) -> Option<Value> {
        let map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(key)
            .filter(|(expires, _)| now < *expires)
            .map(|(_, v)| v.clone())
    }

    pub fn put(&self, key: String, value: Value, now: OffsetDateTime, ttl: Duration) {
        let mut map = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() >= 256 {
            map.retain(|_, (expires, _)| now < *expires);
        }
        map.insert(key, (now + ttl, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires() {
        let c = TtlCache::default();
        let t = time::macros::datetime!(2027-01-01 00:00 UTC);
        c.put("a".into(), Value::from(1), t, Duration::seconds(30));
        assert_eq!(c.get("a", t + Duration::seconds(29)), Some(Value::from(1)));
        assert_eq!(c.get("a", t + Duration::seconds(30)), None);
        assert_eq!(c.get("b", t), None);
    }
}
