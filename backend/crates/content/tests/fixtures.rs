//! The valid fixture must pass with zero diagnostics; every broken fixture must fail with its
//! expected code and message. Every error code needs at least one broken fixture.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test code

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use content::{ERROR_CODES, ICON_DIR, Severity, Sources, check};
use serde::Deserialize;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Smallest byte string `content check` accepts as a PNG of the given size (signature +
/// IHDR header). Real icons are covered by `real_content.rs`.
fn png_header(w: u32, h: u32) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    v.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    v
}

/// The valid fixture plus a stand-in icon for every entry.
fn valid_sources() -> Sources {
    let mut s = Sources::from_dir(&fixtures().join("valid")).unwrap();
    let report = check(&s, false);
    let content = report.content.expect("valid fixture must load");
    for r in content.icon_refs() {
        s.insert(&format!("{ICON_DIR}{}.png", r.icon), png_header(32, 32));
    }
    s
}

#[test]
fn valid_fixture_has_no_diagnostics() {
    let report = check(&valid_sources(), true);
    let all: Vec<String> = report.diagnostics.iter().map(ToString::to_string).collect();
    assert!(
        all.is_empty(),
        "unexpected diagnostics:\n{}",
        all.join("\n")
    );
    assert!(report.is_ok());
}

#[test]
fn valid_fixture_without_icons_only_warns() {
    let s = Sources::from_dir(&fixtures().join("valid")).unwrap();
    let report = check(&s, false);
    assert!(report.is_ok());
    assert!(report.warnings().all(|d| d.code == "missing-icon"));
    assert!(report.warnings().count() > 0);
    // …and the same tree fails in strict mode (CI).
    assert!(!check(&s, true).is_ok());
}

#[test]
fn underscore_files_outside_icons_are_loaded() {
    let mut s = valid_sources();
    s.insert(
        "items/_shared.toml",
        "[[item]]\nkey = \"mining.gravel\"\nname = \"Gravel\"\ncategory = \"mining\"\ngold_value = 1\n",
    );
    let report = check(&s, false);
    let content = report.content.unwrap();
    assert!(content.items.keys().any(|k| k.as_str() == "mining.gravel"));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expect {
    code: String,
    contains: String,
    #[serde(default = "yes")]
    strict: bool,
    #[serde(default)]
    delete: Vec<String>,
}

fn yes() -> bool {
    true
}

#[test]
fn every_broken_fixture_fails_with_its_code() {
    let mut covered = BTreeSet::new();
    let mut failures = Vec::new();
    let mut cases: Vec<_> = fs::read_dir(fixtures().join("broken"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    cases.sort();
    assert!(
        cases.len() >= ERROR_CODES.len(),
        "expected one broken case per error code"
    );

    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let expect: Expect =
            toml::from_str(&fs::read_to_string(case.join("expect.toml")).unwrap()).unwrap();
        let mut overlay = Sources::from_dir(&case).unwrap();
        overlay.files.remove("expect.toml");

        let mut sources = valid_sources();
        for path in &expect.delete {
            assert!(
                sources.files.remove(path).is_some(),
                "{name}: nothing to delete at {path}"
            );
        }
        sources.overlay(overlay);
        let report = check(&sources, expect.strict);

        let hit = report.diagnostics.iter().any(|d| {
            d.severity == Severity::Error
                && d.code == expect.code
                && d.to_string().contains(&expect.contains)
        });
        if hit {
            covered.insert(expect.code.clone());
        } else {
            let got: Vec<String> = report.diagnostics.iter().map(ToString::to_string).collect();
            failures.push(format!(
                "{name}: expected error[{}] containing {:?}, got:\n  {}",
                expect.code,
                expect.contains,
                got.join("\n  ")
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));

    let missing: Vec<_> = ERROR_CODES
        .iter()
        .filter(|c| !covered.contains(**c))
        .collect();
    assert!(
        missing.is_empty(),
        "error codes without a broken fixture: {missing:?}"
    );
}

#[test]
fn image_manifest_hashes_each_icon() {
    let s = valid_sources();
    let report = check(&s, true);
    let content = report.content.unwrap();
    let manifest = content::image_manifest(&content, &s);
    assert_eq!(manifest.len(), content.icons.len());
    assert!(manifest.values().all(|h| h.len() == 16));
}
