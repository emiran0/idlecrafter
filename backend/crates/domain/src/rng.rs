//! Counter-based randomness (ARCHITECTURE §7). Every random draw comes from a `ChaCha8Rng`
//! keyed by a stored seed plus a counter, so replaying the same inputs gives the same result
//! and settling in steps equals settling once.

use rand_chacha::ChaCha8Rng;
use rand_core::{Rng, SeedableRng};

use crate::num;

/// A small wrapper so the rest of the engine never touches `rand_core` traits directly.
#[derive(Debug, Clone)]
pub struct GameRng(ChaCha8Rng);

impl GameRng {
    /// Stream `stream` of the generator keyed by `seed`.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut r = ChaCha8Rng::seed_from_u64(seed);
        r.set_stream(stream);
        Self(r)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        num::unit(self.next_u64())
    }

    /// `true` with probability `p` (clamped to `[0, 1]`).
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// Uniform integer in `[lo, hi]` (inclusive); `lo` when the range is empty.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        if hi <= lo {
            return lo;
        }
        let span = hi - lo;
        if span == u64::MAX {
            return self.next_u64();
        }
        // Multiply-shift: unbiased enough for game rolls and branch-free.
        let r = u128::from(self.next_u64()) * u128::from(span + 1);
        lo + u64::try_from(r >> 64).unwrap_or(0)
    }

    /// Uniform float in `[lo, hi)`.
    pub fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// Derives a child seed (instance `slot_seed`s) from a parent seed and a counter (D29).
pub fn derive_seed(seed: u64, counter: u64) -> u64 {
    GameRng::new(seed, counter).next_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_stream_separated() {
        let a: Vec<u64> = (0..4).map(|_| GameRng::new(7, 1).next_u64()).collect();
        assert!(a.windows(2).all(|w| w[0] == w[1]));
        assert_ne!(GameRng::new(7, 1).next_u64(), GameRng::new(7, 2).next_u64());
        assert_ne!(GameRng::new(7, 1).next_u64(), GameRng::new(8, 1).next_u64());
        assert_eq!(derive_seed(1, 2), derive_seed(1, 2));
    }

    #[test]
    fn ranges() {
        let mut r = GameRng::new(1, 0);
        for _ in 0..1000 {
            let v = r.range(3, 5);
            assert!((3..=5).contains(&v));
            let u = r.uniform(0.9, 1.1);
            assert!((0.9..1.1).contains(&u));
        }
        assert_eq!(r.range(4, 4), 4);
        assert_eq!(r.range(5, 1), 5);
        let _ = r.range(0, u64::MAX);
        assert!(!r.chance(0.0));
        assert!(r.chance(1.0));
    }
}
