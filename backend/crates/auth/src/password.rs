//! Argon2id password hashing and the password policy (SECURITY §2).

use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};

use crate::random_bytes;

pub const MIN_LEN: usize = 10;
pub const MAX_LEN: usize = 128;

/// OWASP baseline: m = 19 MiB, t = 2, p = 1.
const M_COST_KIB: u32 = 19 * 1024;
const T_COST: u32 = 2;
const P_COST: u32 = 1;

const COMMON: &str = include_str!("common_passwords.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PolicyError {
    #[error("password must be at least {MIN_LEN} characters")]
    TooShort,
    #[error("password must be at most {MAX_LEN} characters")]
    TooLong,
    #[error("this password is too common")]
    TooCommon,
}

/// Checks a new password against the policy: 10–128 characters, not on the common list.
pub fn check_policy(password: &str) -> Result<(), PolicyError> {
    let n = password.chars().count();
    if n < MIN_LEN {
        return Err(PolicyError::TooShort);
    }
    if n > MAX_LEN {
        return Err(PolicyError::TooLong);
    }
    let lower = password.to_lowercase();
    if COMMON.lines().map(str::trim).any(|c| c == lower) {
        return Err(PolicyError::TooCommon);
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum HashError {
    #[error("OS random generator failed")]
    Rng(#[from] crate::RngError),
    #[error("argon2: {0}")]
    Argon2(String),
}

/// Hashes and verifies passwords. Holds a precomputed hash for timing-safe misses.
pub struct Hasher {
    argon: Argon2<'static>,
    dummy: String,
}

impl std::fmt::Debug for Hasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hasher")
    }
}

impl Hasher {
    pub fn new() -> Result<Self, HashError> {
        let params = Params::new(M_COST_KIB, T_COST, P_COST, None)
            .map_err(|e| HashError::Argon2(e.to_string()))?;
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut h = Self {
            argon,
            dummy: String::new(),
        };
        h.dummy = h.hash("dummy password for timing")?;
        Ok(h)
    }

    /// PHC string (`$argon2id$v=19$m=19456,t=2,p=1$…`) with a fresh 16-byte salt.
    pub fn hash(&self, password: &str) -> Result<String, HashError> {
        let salt = random_bytes::<16>()?;
        self.argon
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| HashError::Argon2(e.to_string()))
    }

    /// `true` if `password` matches `phc`. A malformed hash is a mismatch.
    pub fn verify(&self, password: &str, phc: &str) -> bool {
        self.argon.verify_password(password.as_bytes(), phc).is_ok()
    }

    /// Spends the same time as a real verification and returns `false`, so an unknown
    /// account takes as long as a wrong password.
    pub fn dummy_verify(&self, password: &str) -> bool {
        let _ = self.verify(password, &self.dummy);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy() {
        assert_eq!(check_policy("short"), Err(PolicyError::TooShort));
        assert_eq!(check_policy(&"x".repeat(129)), Err(PolicyError::TooLong));
        assert_eq!(check_policy("Password123"), Err(PolicyError::TooCommon));
        assert_eq!(check_policy("1234567890"), Err(PolicyError::TooCommon));
        assert!(check_policy("correct horse battery").is_ok());
        // Length is in characters, not bytes.
        assert!(check_policy("ççççççççç").is_err());
        assert!(check_policy("çççççççççç").is_ok());
    }

    #[test]
    fn common_list_is_clean() {
        for line in COMMON.lines() {
            assert_eq!(line, line.trim().to_lowercase(), "{line:?}");
            assert!(
                line.chars().count() >= MIN_LEN,
                "{line:?} can never be chosen"
            );
        }
    }

    #[test]
    fn hash_and_verify() {
        let h = Hasher::new().unwrap();
        let phc = h.hash("correct horse battery").unwrap();
        assert!(phc.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(h.verify("correct horse battery", &phc));
        assert!(!h.verify("wrong horse battery", &phc));
        assert!(!h.verify("anything", "not a phc string"));
        assert_ne!(phc, h.hash("correct horse battery").unwrap(), "salted");
        assert!(!h.dummy_verify("correct horse battery"));
    }
}
