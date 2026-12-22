//! Authentication primitives: Argon2id hashing, identity validation, opaque tokens, email
//! codes, Sign in with Apple tokens, throttling and client-IP handling (docs/SECURITY.md §2).
//!
//! Must not know about game features. Has no database and no clock: callers pass `now`
//! (Unix seconds) and persist through the `db` crate.

pub mod apple;
pub mod code;
pub mod identity;
pub mod ip;
pub mod password;
pub mod throttle;
pub mod token;

/// The OS random generator failed. Callers treat this as an internal error.
#[derive(Debug, thiserror::Error)]
#[error("OS random generator failed")]
pub struct RngError;

pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N], RngError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|_| RngError)?;
    Ok(buf)
}

/// Constant-time equality for secrets of equal length.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_eq_compares_content_and_length() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }
}
