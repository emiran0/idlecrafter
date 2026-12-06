//! The shipped `content/` must pass `content check --strict` (what CI runs).
#![allow(clippy::unwrap_used)] // test code

use std::path::Path;

#[test]
fn shipped_content_passes_strict_check() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
    let report = content::check_dir(&dir, true).unwrap();
    let all: Vec<String> = report.diagnostics.iter().map(ToString::to_string).collect();
    assert!(
        all.is_empty(),
        "content/ has diagnostics:\n{}",
        all.join("\n")
    );
    let c = report.content.unwrap();
    // Phase 1 scope (ROADMAP): the tutorial chain and the new systems exist.
    assert_eq!(
        c.quests.keys().filter(|k| k.namespace() == "main").count(),
        15
    );
    assert_eq!(c.biomes.len(), 2);
    assert!(c.biomes.values().all(|b| b.difficulties.len() == 3));
    assert_eq!(c.monsters.len(), 10);
    assert!(
        c.items
            .values()
            .filter(|i| i.tags.iter().any(|t| t == "meal"))
            .count()
            >= 8
    );
    assert!(c.achievements.len() >= 10);
}
