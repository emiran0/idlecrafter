use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// One finding from loading or validating content. `code` is stable: tests and CI rely on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    /// Path relative to the content root, e.g. `recipes/furnace.toml`.
    pub file: String,
    /// The entry the finding is about, when there is one.
    pub key: Option<String>,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{sev}[{}] {}: ", self.code, self.file)?;
        if let Some(key) = &self.key {
            write!(f, "{key}: ")?;
        }
        f.write_str(&self.message)
    }
}

/// Every code `content check` can report as an error. Each one has a broken fixture.
pub const ERROR_CODES: &[&str] = &[
    "parse",
    "stray-file",
    "wrong-section",
    "duplicate-key",
    "bad-key",
    "dangling-ref",
    "chance-range",
    "non-positive-duration",
    "empty-outputs",
    "non-positive-cost",
    "level-curve",
    "tier-gap",
    "unreachable-input",
    "quest-cycle",
    "quest-unreachable",
    "untradable",
    "meal-without-energy",
    "achievement",
    "deprecated-produced",
    "bad-slot",
    "bad-value",
    "modifier-window",
    "missing-icon",
    "bad-icon",
    "missing-scene",
    "bad-scene",
];

/// Codes that are warnings (`missing-icon` and `missing-scene` become errors with `--strict`).
pub const WARNING_CODES: &[&str] = &[
    "missing-icon",
    "missing-scene",
    "never-produced",
    "unused-icon",
    "unused-scene",
];

#[derive(Debug, Default)]
pub(crate) struct Diags {
    pub list: Vec<Diagnostic>,
}

impl Diags {
    pub fn error(
        &mut self,
        code: &'static str,
        file: &str,
        key: Option<&str>,
        msg: impl Into<String>,
    ) {
        self.push(Severity::Error, code, file, key, msg);
    }

    pub fn warn(
        &mut self,
        code: &'static str,
        file: &str,
        key: Option<&str>,
        msg: impl Into<String>,
    ) {
        self.push(Severity::Warning, code, file, key, msg);
    }

    fn push(
        &mut self,
        severity: Severity,
        code: &'static str,
        file: &str,
        key: Option<&str>,
        msg: impl Into<String>,
    ) {
        self.list.push(Diagnostic {
            severity,
            code,
            file: file.to_owned(),
            key: key.map(str::to_owned),
            message: msg.into(),
        });
    }
}
