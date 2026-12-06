//! The request clock (ARCHITECTURE §7). `SystemClock` is the only place that reads the
//! wall clock; tests use `FakeClock`.

use time::OffsetDateTime;

pub trait Clock: Send + Sync + 'static {
    /// Current UTC time, truncated to microseconds (Postgres `timestamptz` precision) so
    /// values round-trip through the database unchanged.
    fn now(&self) -> OffsetDateTime;
}

fn to_micros(t: OffsetDateTime) -> OffsetDateTime {
    let micros = t.microsecond();
    t.replace_microsecond(micros).unwrap_or(t)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[allow(clippy::disallowed_methods)]
    fn now(&self) -> OffsetDateTime {
        to_micros(OffsetDateTime::now_utc())
    }
}

/// A manually advanced clock for tests.
#[derive(Debug)]
pub struct FakeClock(std::sync::Mutex<OffsetDateTime>);

impl FakeClock {
    pub fn new(start: OffsetDateTime) -> Self {
        Self(std::sync::Mutex::new(to_micros(start)))
    }

    pub fn advance(&self, by: time::Duration) {
        let mut t = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *t += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> OffsetDateTime {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_clock_advances_and_truncates() {
        let start = time::macros::datetime!(2026-01-01 00:00:00.123_456_789 UTC);
        let c = FakeClock::new(start);
        assert_eq!(c.now().nanosecond(), 123_456_000);
        c.advance(time::Duration::seconds(5));
        assert_eq!(c.now().unix_timestamp(), start.unix_timestamp() + 5);
        assert_eq!(SystemClock.now().nanosecond() % 1000, 0);
    }
}
