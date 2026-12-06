//! Usernames, emails and login identifiers (SECURITY §2).

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdentityError {
    #[error("username must be 3-20 characters: a-z, 0-9 or _")]
    InvalidUsername,
    #[error("this username is reserved")]
    ReservedUsername,
    #[error("invalid email address")]
    InvalidEmail,
}

/// Names that could impersonate staff or the system.
const RESERVED: &[&str] = &[
    "admin",
    "administrator",
    "root",
    "system",
    "sys",
    "support",
    "staff",
    "moderator",
    "mod",
    "official",
    "idlecrafter",
    "server",
    "null",
    "undefined",
    "anonymous",
    "deleted",
    "help",
    "security",
    "owner",
    "team",
    "bot",
];

/// A valid username, lowercased. Matches `^[a-z0-9_]{3,20}$`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Username(String);

impl Username {
    pub fn parse(raw: &str) -> Result<Self, IdentityError> {
        let name = raw.trim().to_ascii_lowercase();
        let ok = (3..=20).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !ok {
            return Err(IdentityError::InvalidUsername);
        }
        if RESERVED.contains(&name.as_str()) {
            return Err(IdentityError::ReservedUsername);
        }
        Ok(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Username {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A plausible email address (trimmed). Real validation is the verification code.
#[derive(Clone, PartialEq, Eq)]
pub struct Email(String);

/// Longest address accepted (RFC 5321 path limit).
pub const MAX_EMAIL_LEN: usize = 254;

impl Email {
    pub fn parse(raw: &str) -> Result<Self, IdentityError> {
        let s = raw.trim();
        let Some((local, domain)) = s.split_once('@') else {
            return Err(IdentityError::InvalidEmail);
        };
        let ok = s.len() <= MAX_EMAIL_LEN
            && (1..=64).contains(&local.len())
            && !domain.contains('@')
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !domain.contains("..")
            && s.chars().all(|c| c.is_ascii_graphic());
        if ok {
            Ok(Self(s.to_owned()))
        } else {
            Err(IdentityError::InvalidEmail)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Never print an address (SECURITY §1: emails never in logs).
impl fmt::Debug for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Email(..)")
    }
}

/// What the user typed in the login field: an email if it contains `@`, else a username.
/// Not validated beyond length, so bad input simply fails to match (`invalid_credentials`).
#[derive(Clone, PartialEq, Eq)]
pub enum Identifier {
    Email(String),
    Username(String),
}

impl Identifier {
    /// `None` when empty or longer than any valid identifier.
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.is_empty() || s.len() > MAX_EMAIL_LEN {
            return None;
        }
        Some(if s.contains('@') {
            Self::Email(s.to_owned())
        } else {
            Self::Username(s.to_ascii_lowercase())
        })
    }

    /// Key for per-identifier throttling (case-insensitive, like the lookups).
    pub fn throttle_key(&self) -> String {
        match self {
            Self::Email(e) => format!("e:{}", e.to_lowercase()),
            Self::Username(u) => format!("u:{u}"),
        }
    }
}

impl fmt::Debug for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Identifier(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert_eq!(Username::parse("  Alice_99 ").unwrap().as_str(), "alice_99");
        assert_eq!(Username::parse("ab"), Err(IdentityError::InvalidUsername));
        assert_eq!(
            Username::parse(&"a".repeat(21)),
            Err(IdentityError::InvalidUsername)
        );
        assert_eq!(Username::parse("a@b"), Err(IdentityError::InvalidUsername));
        assert_eq!(
            Username::parse("bob-1"),
            Err(IdentityError::InvalidUsername)
        );
        assert_eq!(
            Username::parse("ålice"),
            Err(IdentityError::InvalidUsername)
        );
        assert_eq!(
            Username::parse("Admin"),
            Err(IdentityError::ReservedUsername)
        );
        assert!(Username::parse("abc").is_ok());
        assert!(Username::parse(&"a".repeat(20)).is_ok());
    }

    #[test]
    fn emails() {
        assert_eq!(Email::parse(" a@b.co ").unwrap().as_str(), "a@b.co");
        for bad in [
            "", "a", "a@b", "@b.co", "a@@b.co", "a@b@c.co", "a b@c.co", "a@.co", "a@b.", "a@b..co",
        ] {
            assert!(Email::parse(bad).is_err(), "{bad}");
        }
        let long = format!("{}@{}.co", "a".repeat(64), "b".repeat(200));
        assert!(Email::parse(&long).is_err());
        assert_eq!(
            format!("{:?}", Email::parse("a@b.co").unwrap()),
            "Email(..)"
        );
    }

    #[test]
    fn identifiers() {
        assert_eq!(
            Identifier::parse("Bob"),
            Some(Identifier::Username("bob".into()))
        );
        assert_eq!(
            Identifier::parse("Bob@X.io"),
            Some(Identifier::Email("Bob@X.io".into()))
        );
        assert_eq!(Identifier::parse("  "), None);
        assert_eq!(Identifier::parse(&"a".repeat(300)), None);
        assert_eq!(
            Identifier::parse("Bob@X.io").unwrap().throttle_key(),
            Identifier::parse("bob@x.io").unwrap().throttle_key()
        );
    }
}
