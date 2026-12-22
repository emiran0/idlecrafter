//! Game content: TOML schemas, loading, validation, `content_version`, icon manifest, and the
//! `check` / `simulate` / `changelog` CLI.
//!
//! Must not touch the database.

mod diag;
mod load;
mod raw;
mod rules;
pub mod schema;
pub mod sim;
mod source;
mod validate;
mod version;

use std::path::{Path, PathBuf};

pub use diag::{Diagnostic, ERROR_CODES, Severity, WARNING_CODES};
pub use load::{CONFIG_FILE, Content, Entry, IconOwner, IconRef, Map};
pub use raw::{RawEntry, raw_entries};
pub use source::{ART_FILE, ICON_DIR, SCENE_DIR, Sources};
pub use version::{content_version, image_manifest};

/// Result of loading and validating a content tree.
#[derive(Debug)]
pub struct Report {
    /// `None` when `config.toml` is missing or doesn't parse.
    pub content: Option<Content>,
    /// Sorted: errors first, then by file.
    pub diagnostics: Vec<Diagnostic>,
    pub version: String,
}

impl Report {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
    }

    pub fn is_ok(&self) -> bool {
        self.content.is_some() && self.errors().next().is_none()
    }
}

/// Loads and validates content held in memory. With `strict`, missing icons are errors
/// (CI); otherwise they are warnings (local development).
pub fn check(sources: &Sources, strict: bool) -> Report {
    let mut diags = diag::Diags::default();
    let content = load::load(sources, &mut diags);
    if let Some(c) = &content {
        validate::validate(c, sources, strict, &mut diags);
    }
    let mut diagnostics = diags.list;
    diagnostics.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.key.cmp(&b.key))
    });
    Report {
        content,
        diagnostics,
        version: content_version(sources),
    }
}

/// Reads `dir` and validates it.
pub fn check_dir(dir: &Path, strict: bool) -> std::io::Result<Report> {
    Ok(check(&Sources::from_dir(dir)?, strict))
}

/// Loads content that must be valid (used by tools such as `gen-icons`). Missing icons are
/// allowed; any error is returned as text.
pub fn load_dir(dir: &Path) -> Result<(Content, Sources), String> {
    let sources = Sources::from_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let report = check(&sources, false);
    let errors: Vec<String> = report.errors().map(ToString::to_string).collect();
    match report.content {
        Some(c) if errors.is_empty() => Ok((c, sources)),
        _ => Err(errors.join("\n")),
    }
}

/// The content directory: `--dir` flag, else `CONTENT_DIR`, else `./content`.
pub fn resolve_dir(flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| std::env::var_os("CONTENT_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("content"))
}
