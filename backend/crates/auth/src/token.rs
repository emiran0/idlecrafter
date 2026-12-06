//! Opaque session tokens: 32 random bytes, base64url. Only SHA-256 hashes are stored.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::{RngError, random_bytes};

/// Access tokens live about an hour (D3).
pub const ACCESS_TTL_SECS: i64 = 60 * 60;
/// Refresh tokens live 30 days (D3).
pub const REFRESH_TTL_SECS: i64 = 30 * 24 * 60 * 60;
/// Longest token string accepted from a client (43 chars for 32 bytes).
pub const MAX_TOKEN_LEN: usize = 64;

pub type TokenHash = [u8; 32];

/// A freshly minted token: the secret for the client and the hash for the database.
pub struct Token {
    pub secret: String,
    pub hash: TokenHash,
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(..)")
    }
}

pub fn new_token() -> Result<Token, RngError> {
    let bytes = random_bytes::<32>()?;
    let secret = URL_SAFE_NO_PAD.encode(bytes);
    let hash = hash_token(&secret);
    Ok(Token { secret, hash })
}

pub fn hash_token(secret: &str) -> TokenHash {
    Sha256::digest(secret.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_unique_base64url_and_hash_matches() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_ne!(a.secret, b.secret);
        assert_eq!(a.secret.len(), 43);
        assert!(
            a.secret
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_eq!(a.hash, hash_token(&a.secret));
        assert_eq!(format!("{a:?}"), "Token(..)");
    }
}
