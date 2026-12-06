//! In-memory throttles (D32). Time is Unix seconds passed in by the caller.
//!
//! - [`RateLimiter`]: at most `limit` hits per key in a fixed window.
//! - [`FailureBackoff`]: after `free` consecutive failures, each further failure locks the key
//!   for an exponentially growing time.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// Entries are pruned once a map holds this many keys.
const PRUNE_AT: usize = 10_000;

/// The caller must wait this many seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryAfter(pub u64);

#[derive(Debug, Clone, Copy)]
struct Window {
    start: i64,
    count: u32,
}

#[derive(Debug)]
pub struct RateLimiter {
    limit: u32,
    window_secs: i64,
    map: Mutex<HashMap<String, Window>>,
}

impl RateLimiter {
    /// `limit` hits per `window_secs`. A `limit` of 0 disables the limiter.
    pub fn new(limit: u32, window_secs: u32) -> Self {
        Self {
            limit,
            window_secs: i64::from(window_secs.max(1)),
            map: Mutex::new(HashMap::new()),
        }
    }

    /// `Err` if `key`'s window is full, without counting a hit.
    pub fn check(&self, key: &str, now: i64) -> Result<(), RetryAfter> {
        if self.limit == 0 {
            return Ok(());
        }
        let map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        match map.get(key) {
            Some(w)
                if now - w.start < self.window_secs && now >= w.start && w.count >= self.limit =>
            {
                let wait = w.start + self.window_secs - now;
                Err(RetryAfter(u64::try_from(wait.max(1)).unwrap_or(1)))
            }
            _ => Ok(()),
        }
    }

    /// Counts a hit for `key`; refuses it if the window is full.
    pub fn hit(&self, key: &str, now: i64) -> Result<(), RetryAfter> {
        if self.limit == 0 {
            return Ok(());
        }
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() >= PRUNE_AT {
            let w = self.window_secs;
            map.retain(|_, v| now - v.start < w);
        }
        let entry = map.entry(key.to_owned()).or_insert(Window {
            start: now,
            count: 0,
        });
        if now - entry.start >= self.window_secs || now < entry.start {
            *entry = Window {
                start: now,
                count: 0,
            };
        }
        if entry.count >= self.limit {
            let wait = entry.start + self.window_secs - now;
            return Err(RetryAfter(u64::try_from(wait.max(1)).unwrap_or(1)));
        }
        entry.count += 1;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
struct Failures {
    count: u32,
    last: i64,
}

#[derive(Debug)]
pub struct FailureBackoff {
    free: u32,
    base_secs: i64,
    max_secs: i64,
    forget_after_secs: i64,
    map: Mutex<HashMap<String, Failures>>,
}

impl FailureBackoff {
    /// After `free` failures, the n-th extra failure locks for `base_secs · 2^(n-1)`, capped
    /// at `max_secs`. A key with no failure for `forget_after_secs` starts over.
    pub fn new(free: u32, base_secs: u32, max_secs: u32, forget_after_secs: u32) -> Self {
        Self {
            free,
            base_secs: i64::from(base_secs),
            max_secs: i64::from(max_secs),
            forget_after_secs: i64::from(forget_after_secs),
            map: Mutex::new(HashMap::new()),
        }
    }

    fn lock_secs(&self, count: u32) -> i64 {
        if count <= self.free {
            return 0;
        }
        let exp = (count - self.free - 1).min(30);
        self.base_secs.saturating_mul(1 << exp).min(self.max_secs)
    }

    /// `Err` while `key` is locked out.
    pub fn check(&self, key: &str, now: i64) -> Result<(), RetryAfter> {
        let map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(f) = map.get(key) else {
            return Ok(());
        };
        let until = f.last + self.lock_secs(f.count);
        if now < until {
            Err(RetryAfter(u64::try_from(until - now).unwrap_or(1)))
        } else {
            Ok(())
        }
    }

    pub fn record_failure(&self, key: &str, now: i64) {
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() >= PRUNE_AT {
            let forget = self.forget_after_secs;
            map.retain(|_, v| now - v.last < forget);
        }
        let f = map.entry(key.to_owned()).or_insert(Failures {
            count: 0,
            last: now,
        });
        if now - f.last >= self.forget_after_secs {
            f.count = 0;
        }
        f.count = f.count.saturating_add(1);
        f.last = now;
    }

    pub fn reset(&self, key: &str) {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_window() {
        let r = RateLimiter::new(3, 60);
        for _ in 0..3 {
            r.hit("a", 100).unwrap();
        }
        assert_eq!(r.hit("a", 110), Err(RetryAfter(50)));
        r.hit("b", 110).unwrap();
        assert_eq!(r.check("a", 110), Err(RetryAfter(50)));
        r.check("c", 110).unwrap();
        r.check("a", 160).unwrap();
        r.hit("a", 160).unwrap();
    }

    #[test]
    fn zero_limit_disables() {
        let r = RateLimiter::new(0, 60);
        for _ in 0..100 {
            r.hit("a", 0).unwrap();
        }
    }

    #[test]
    fn backoff_grows_and_resets() {
        let b = FailureBackoff::new(2, 1, 8, 3600);
        b.record_failure("k", 0);
        b.record_failure("k", 0);
        b.check("k", 0).unwrap();
        b.record_failure("k", 0); // 3rd: 1 s
        assert_eq!(b.check("k", 0), Err(RetryAfter(1)));
        b.check("k", 1).unwrap();
        b.record_failure("k", 1); // 4th: 2 s
        assert_eq!(b.check("k", 1), Err(RetryAfter(2)));
        for _ in 0..10 {
            b.record_failure("k", 10);
        }
        assert_eq!(b.check("k", 10), Err(RetryAfter(8)), "capped");
        b.reset("k");
        b.check("k", 10).unwrap();
        // Forgotten after an idle hour.
        for _ in 0..5 {
            b.record_failure("j", 0);
        }
        b.record_failure("j", 4000);
        b.check("j", 4000).unwrap();
    }
}
