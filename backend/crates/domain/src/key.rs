use std::fmt;

use serde::{Deserialize, Serialize};

/// Longest key we accept. Keys end up in URLs, DB columns and icon file names.
const MAX_LEN: usize = 96;

/// Identifier of a content entry, e.g. `mining.copper_ore`, `main.001_first_stones`, `forest`.
///
/// Lowercase ASCII letters, digits and `_`, in one or more non-empty segments joined by `.`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ContentKey(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "invalid content key `{0}`: use lowercase letters, digits and `_` in dot-separated segments"
)]
pub struct ContentKeyError(pub String);

impl ContentKey {
    pub fn new(key: impl Into<String>) -> Result<Self, ContentKeyError> {
        let key = key.into();
        if is_valid(&key) {
            Ok(Self(key))
        } else {
            Err(ContentKeyError(key))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part before the first `.` (the whole key when there is no dot).
    pub fn namespace(&self) -> &str {
        self.0.split('.').next().unwrap_or(&self.0)
    }
}

fn is_valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_LEN
        && key.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// A placeholder (`unset`) so rule structs can derive `Default`; real rules always set it.
impl Default for ContentKey {
    fn default() -> Self {
        Self("unset".to_owned())
    }
}

impl TryFrom<String> for ContentKey {
    type Error = ContentKeyError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ContentKey> for String {
    fn from(key: ContentKey) -> Self {
        key.0
    }
}

impl fmt::Display for ContentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for ContentKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_keys() {
        for k in [
            "forest",
            "mining.copper_ore",
            "main.001_first_stones",
            "a.b.c",
        ] {
            assert!(ContentKey::new(k).is_ok(), "{k}");
        }
    }

    #[test]
    fn rejects_invalid_keys() {
        let long = "a".repeat(MAX_LEN + 1);
        for k in [
            "",
            "Mining.ore",
            "mining..ore",
            ".x",
            "x.",
            "a-b",
            "a b",
            "ü",
            long.as_str(),
        ] {
            assert!(ContentKey::new(k).is_err(), "{k:?}");
        }
    }

    #[test]
    fn namespace_is_first_segment() {
        assert_eq!(
            ContentKey::new("mining.copper_ore").unwrap().namespace(),
            "mining"
        );
        assert_eq!(ContentKey::new("forest").unwrap().namespace(), "forest");
    }

    #[test]
    fn deserializes_with_validation() {
        #[derive(Deserialize)]
        struct W {
            k: ContentKey,
        }
        assert_eq!(
            toml::from_str::<W>("k = \"ok.key\"").unwrap().k.as_str(),
            "ok.key"
        );
        let err = toml::from_str::<W>("k = \"Bad Key\"").err().unwrap();
        assert!(err.to_string().contains("invalid content key"));
    }
}
