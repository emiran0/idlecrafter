use std::fmt;

use serde::{Deserialize, Serialize};

/// An amount of gold. Never negative; arithmetic is checked (golden rule 4).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(try_from = "i64", into = "i64")]
pub struct Gold(i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GoldError {
    #[error("gold cannot be negative (got {0})")]
    Negative(i64),
    #[error("gold arithmetic overflowed")]
    Overflow,
    #[error("not enough gold")]
    Insufficient,
}

impl Gold {
    pub const ZERO: Self = Self(0);

    pub fn new(amount: i64) -> Result<Self, GoldError> {
        if amount < 0 {
            Err(GoldError::Negative(amount))
        } else {
            Ok(Self(amount))
        }
    }

    pub fn get(self) -> i64 {
        self.0
    }

    pub fn checked_add(self, other: Self) -> Result<Self, GoldError> {
        self.0
            .checked_add(other.0)
            .map(Self)
            .ok_or(GoldError::Overflow)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, GoldError> {
        if other.0 > self.0 {
            return Err(GoldError::Insufficient);
        }
        Ok(Self(self.0 - other.0))
    }

    pub fn checked_mul(self, factor: i64) -> Result<Self, GoldError> {
        let v = self.0.checked_mul(factor).ok_or(GoldError::Overflow)?;
        Self::new(v)
    }
}

impl TryFrom<i64> for Gold {
    type Error = GoldError;
    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Gold> for i64 {
    fn from(g: Gold) -> Self {
        g.0
    }
}

impl fmt::Display for Gold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_negative() {
        assert_eq!(Gold::new(-1), Err(GoldError::Negative(-1)));
        assert_eq!(Gold::new(0), Ok(Gold::ZERO));
    }

    #[test]
    fn checked_math() {
        let a = Gold::new(10).unwrap();
        let b = Gold::new(3).unwrap();
        assert_eq!(a.checked_add(b).unwrap().get(), 13);
        assert_eq!(a.checked_sub(b).unwrap().get(), 7);
        assert_eq!(b.checked_sub(a), Err(GoldError::Insufficient));
        assert_eq!(
            Gold::new(i64::MAX).unwrap().checked_add(b),
            Err(GoldError::Overflow)
        );
        assert_eq!(a.checked_mul(-1), Err(GoldError::Negative(-10)));
        assert_eq!(
            Gold::new(i64::MAX).unwrap().checked_mul(2),
            Err(GoldError::Overflow)
        );
    }

    #[test]
    fn deserialize_rejects_negative() {
        #[derive(Deserialize)]
        struct W {
            #[allow(dead_code)]
            g: Gold,
        }
        assert!(toml::from_str::<W>("g = 5").is_ok());
        assert!(toml::from_str::<W>("g = -5").is_err());
    }
}
