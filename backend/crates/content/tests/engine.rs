//! The real content runs on the real engine: it converts to `domain::Rules`, a new player gets
//! the starting kit, and the greedy bot finishes the tutorial chain (main 001–015).
#![allow(clippy::unwrap_used)] // test code

use std::path::Path;

use content::sim::{Options, simulate};
use domain::{PlayerState, Timestamp};

fn rules(dir: &str) -> domain::Rules {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let (c, _) = content::load_dir(&dir).unwrap();
    c.rules().unwrap()
}

#[test]
fn starting_kit_from_real_content() {
    let r = rules("../../../content");
    let s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
    let kit = &r.config.starting_kit;
    assert_eq!(s.gold, kit.gold);
    assert_eq!(s.equipment.len(), kit.equipment.len());
    assert!(s.quests.active.contains_key(&kit.first_quest));
    for (item, q) in &kit.items {
        assert_eq!(s.qty(item), *q);
    }
}

#[test]
fn bot_finishes_the_tutorial_in_a_day() {
    let r = rules("../../../content");
    let report = simulate(
        &r,
        Options {
            days: 1,
            seed: 1,
            step_secs: 120,
        },
    )
    .unwrap();
    let done: Vec<&str> = report.main_quests.iter().map(|(q, _)| q.as_str()).collect();
    assert!(
        done.contains(&"main.015_clear_the_forest"),
        "tutorial not finished:\n{report}"
    );
    // Same seed, same report.
    let again = simulate(
        &r,
        Options {
            days: 1,
            seed: 1,
            step_secs: 120,
        },
    )
    .unwrap();
    assert_eq!(report, again);
    assert!(report.to_string().contains("# Balance report: 1 days"));
}

#[test]
fn valid_fixture_converts() {
    let r = rules("tests/fixtures/valid");
    assert!(!r.items.is_empty());
    PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
    simulate(
        &r,
        Options {
            days: 1,
            seed: 2,
            step_secs: 3_600,
        },
    )
    .unwrap();
}
