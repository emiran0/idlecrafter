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
    // Quests with no unlock are open from the start (D31).
    assert!(
        s.quests
            .open
            .contains_key(&domain::ContentKey::new("main.001_a_real_tool").unwrap())
    );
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
    let done: Vec<&str> = report.claimed.iter().map(|(_, q, _)| q.as_str()).collect();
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

#[test]
fn deprecated_unlock_quests_count_as_met() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
    let (mut c, _) = content::load_dir(&dir).unwrap();
    let key = domain::ContentKey::new("main.015_clear_the_forest").unwrap();
    c.quests.get_mut(&key).unwrap().def.deprecated = true;
    let r = c.rules().unwrap();
    // The caves biome and the forest's elite difficulty were unlocked by main.015.
    let caves = &r.biomes[&domain::ContentKey::new("caves").unwrap()];
    assert_eq!(caves.unlock.quest, None);
    let forest = &r.biomes[&domain::ContentKey::new("forest").unwrap()];
    assert!(forest.difficulties.iter().all(|d| d.unlock.quest.is_none()));
    assert!(!r.quests.contains_key(&key));
}
