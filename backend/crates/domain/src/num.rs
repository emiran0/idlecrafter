//! The only place floats meet integers. Chances and multipliers are `f64`; everything a player
//! owns is an integer, so results are floored (never rounded up into gold or items).

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

/// `n` as a float (exact up to 2^53, which covers every real count).
pub fn f(n: u64) -> f64 {
    n as f64
}

/// Floors a non-negative float into `u64`. NaN and negatives give 0; huge values saturate.
pub fn floor_u64(x: f64) -> u64 {
    if x.is_nan() || x <= 0.0 {
        0
    } else {
        x.floor() as u64
    }
}

/// Ceils a non-negative float into `u64` (costs and durations round against the player).
pub fn ceil_u64(x: f64) -> u64 {
    if x.is_nan() || x <= 0.0 {
        0
    } else {
        x.ceil() as u64
    }
}

/// Rounds half away from zero (upgrade costs, CONTENT §3).
pub fn round_u64(x: f64) -> u64 {
    if x.is_nan() || x <= 0.0 {
        0
    } else {
        x.round() as u64
    }
}

/// A uniform float in `[0, 1)` from 53 random bits.
pub fn unit(bits: u64) -> f64 {
    (bits >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        assert_eq!(floor_u64(2.9), 2);
        assert_eq!(floor_u64(-1.0), 0);
        assert_eq!(floor_u64(f64::NAN), 0);
        assert_eq!(floor_u64(1e30), u64::MAX);
        assert_eq!(ceil_u64(2.1), 3);
        assert_eq!(ceil_u64(f64::NAN), 0);
        assert_eq!(round_u64(2.5), 3);
        assert_eq!(round_u64(-2.5), 0);
        assert!((f(3) - 3.0).abs() < f64::EPSILON);
        assert!(unit(0) == 0.0 && unit(u64::MAX) < 1.0);
    }
}
