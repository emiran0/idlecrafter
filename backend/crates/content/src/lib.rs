//! Game content: TOML schemas, loading, validation, `content_version`, icon manifest, and the
//! `check` / `simulate` / `changelog` CLI.
//!
//! Must not touch the database.

use std::fmt;

/// A CLI subcommand of the `content` binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Validate everything under `content/`.
    Check,
}

/// Why the command line could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    Missing,
    Unknown(String),
}

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => write!(f, "missing subcommand"),
            Self::Unknown(cmd) => write!(f, "unknown subcommand `{cmd}`"),
        }
    }
}

impl std::error::Error for UsageError {}

/// Parses the arguments that follow the program name.
pub fn parse_args<I, S>(args: I) -> Result<Command, UsageError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = args.into_iter();
    match args.next() {
        None => Err(UsageError::Missing),
        Some(cmd) => match cmd.as_ref() {
            "check" => Ok(Command::Check),
            other => Err(UsageError::Unknown(other.to_owned())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_check() {
        assert_eq!(parse_args(["check"]), Ok(Command::Check));
    }

    #[test]
    fn rejects_missing_and_unknown() {
        assert_eq!(parse_args(Vec::<&str>::new()), Err(UsageError::Missing));
        assert_eq!(
            parse_args(["nope"]),
            Err(UsageError::Unknown("nope".to_owned()))
        );
    }
}
