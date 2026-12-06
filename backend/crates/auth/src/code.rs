//! Six-digit email codes (verification, password reset): hashed, short-lived, few attempts.

use sha2::{Digest, Sha256};

use crate::{RngError, random_bytes};

/// Codes expire after 15 minutes.
pub const CODE_TTL_SECS: i64 = 15 * 60;
/// A code is dead after this many wrong guesses.
pub const MAX_ATTEMPTS: i32 = 5;
/// At most one code per purpose every minute…
pub const RESEND_INTERVAL_SECS: i64 = 60;
/// …and at most this many per hour.
pub const MAX_SENDS_PER_HOUR: i64 = 5;

const SPACE: u32 = 1_000_000;
/// Largest multiple of `SPACE` below `u32::MAX`, for unbiased sampling.
const ZONE: u32 = (u32::MAX / SPACE) * SPACE;

/// A uniformly random code `000000`–`999999`.
pub fn new_code() -> Result<String, RngError> {
    loop {
        let n = u32::from_le_bytes(random_bytes::<4>()?);
        if n < ZONE {
            return Ok(format!("{:06}", n % SPACE));
        }
    }
}

/// Hash bound to the code's row id, so equal codes never share a hash.
pub fn hash_code(code_id: &[u8], code: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"idlecrafter-email-code\0");
    h.update(code_id);
    h.update([0]);
    h.update(code.as_bytes());
    h.finalize().into()
}

/// Shape check for client input: exactly six ASCII digits.
pub fn is_well_formed(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_six_digits() {
        for _ in 0..200 {
            let c = new_code().unwrap();
            assert!(is_well_formed(&c), "{c}");
        }
    }

    #[test]
    fn hash_depends_on_id_and_code() {
        assert_ne!(hash_code(b"a", "123456"), hash_code(b"b", "123456"));
        assert_ne!(hash_code(b"a", "123456"), hash_code(b"a", "123457"));
        assert_eq!(hash_code(b"a", "123456"), hash_code(b"a", "123456"));
    }

    #[test]
    fn shape_check() {
        assert!(is_well_formed("012345"));
        assert!(!is_well_formed("12345"));
        assert!(!is_well_formed("12345a"));
        assert!(!is_well_formed("１２３４５６"));
    }
}
