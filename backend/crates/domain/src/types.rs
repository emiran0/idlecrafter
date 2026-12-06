//! Domain newtypes (golden rule 4: no raw numbers at boundaries).

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{ActionError, ContentKey};

/// A point in time: whole seconds since the Unix epoch, UTC. Injected by the caller (rule 2).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Timestamp(i64);

impl Timestamp {
    pub const fn from_unix(secs: i64) -> Self {
        Self(secs)
    }

    pub const fn unix(self) -> i64 {
        self.0
    }

    /// `self + secs`, saturating.
    #[must_use]
    pub fn plus(self, secs: u64) -> Self {
        Self(
            self.0
                .saturating_add(i64::try_from(secs).unwrap_or(i64::MAX)),
        )
    }

    /// Seconds from `earlier` to `self`; 0 when `earlier` is later.
    pub fn since(self, earlier: Self) -> u64 {
        u64::try_from(self.0.saturating_sub(earlier.0)).unwrap_or(0)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A count of a stackable item. Never negative and at most `i64::MAX`, so it always fits a
/// Postgres `bigint`.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(try_from = "u64", into = "u64")]
pub struct Quantity(u64);

/// `i64::MAX` as `u64`.
const QTY_MAX: u64 = 9_223_372_036_854_775_807;

impl Quantity {
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(QTY_MAX);

    pub fn new(n: u64) -> Result<Self, ActionError> {
        if n > QTY_MAX {
            Err(ActionError::Overflow)
        } else {
            Ok(Self(n))
        }
    }

    /// A quantity a player asked for: must be at least 1.
    pub fn positive(n: u64) -> Result<Self, ActionError> {
        if n == 0 {
            return Err(ActionError::InvalidQuantity);
        }
        Self::new(n)
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn checked_add(self, other: u64) -> Result<Self, ActionError> {
        Self::new(self.0.checked_add(other).ok_or(ActionError::Overflow)?)
    }

    pub fn checked_sub(self, other: u64) -> Result<Self, ActionError> {
        self.0
            .checked_sub(other)
            .map(Self)
            .ok_or(ActionError::InsufficientItems)
    }

    pub fn checked_mul(self, factor: u64) -> Result<Self, ActionError> {
        Self::new(self.0.checked_mul(factor).ok_or(ActionError::Overflow)?)
    }
}

impl TryFrom<u64> for Quantity {
    type Error = ActionError;
    fn try_from(v: u64) -> Result<Self, ActionError> {
        Self::new(v)
    }
}

impl From<Quantity> for u64 {
    fn from(q: Quantity) -> Self {
        q.0
    }
}

/// Unique id of an equipment instance or a station job within one player.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct InstanceId(pub u64);

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// `item key → quantity` in content rules and events.
pub type QtyMap = BTreeMap<ContentKey, u64>;

/// `stat name → value` (player and monster stats, `config.stats`).
pub type Stats = BTreeMap<String, f64>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_math() {
        let t = Timestamp::from_unix(100);
        assert_eq!(t.plus(5).unix(), 105);
        assert_eq!(t.plus(u64::MAX).unix(), i64::MAX);
        assert_eq!(t.plus(5).since(t), 5);
        assert_eq!(t.since(t.plus(5)), 0);
        assert_eq!(t.to_string(), "100");
    }

    #[test]
    fn quantity_bounds() {
        assert_eq!(Quantity::positive(0), Err(ActionError::InvalidQuantity));
        assert_eq!(Quantity::new(QTY_MAX + 1), Err(ActionError::Overflow));
        let q = Quantity::new(5).unwrap();
        assert_eq!(q.checked_add(2).unwrap().get(), 7);
        assert_eq!(q.checked_sub(6), Err(ActionError::InsufficientItems));
        assert_eq!(q.checked_mul(3).unwrap().get(), 15);
        assert_eq!(Quantity::MAX.checked_add(1), Err(ActionError::Overflow));
        assert_eq!(Quantity::MAX.checked_mul(2), Err(ActionError::Overflow));
        assert_eq!(u64::from(q), 5);
        assert_eq!(Quantity::try_from(QTY_MAX).unwrap(), Quantity::MAX);
        assert_eq!(InstanceId(3).to_string(), "#3");
    }
}
