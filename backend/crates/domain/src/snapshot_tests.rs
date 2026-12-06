//! Battle-log snapshots (BACKEND §8). A change in combat rules shows up as a snapshot diff.

use crate::combat::{monster_stats, player_stats, simulate};
use crate::rng::GameRng;
use crate::test_fixture::{k, rules};
use crate::types::Timestamp;
use crate::{Action, PlayerState, apply};

fn battle(monster: &str, mult: f64, seed: u64, level_xp: u64) -> String {
    let r = rules();
    let now = Timestamp::from_unix(0);
    let mut s = PlayerState::new(&r, 1, now).unwrap();
    s.xp.insert(k("combat"), level_xp);
    let m = &r.monsters[&k(monster)];
    simulate(
        &r.config.combat,
        player_stats(&s, &r, now),
        monster_stats(m, mult),
        &m.powers,
        &mut GameRng::new(seed, 0),
    )
    .render()
}

#[test]
fn rat_normal() {
    insta::assert_snapshot!(battle("rat", 1.0, 1, 0));
}

#[test]
fn wolf_with_powers() {
    insta::assert_snapshot!(battle("wolf", 1.0, 3, 0));
}

#[test]
fn wolf_hard_strong_player() {
    insta::assert_snapshot!(battle("wolf", 2.0, 11, 400));
}

#[test]
fn full_fight_report() {
    let r = rules();
    let now = Timestamp::from_unix(0);
    let mut s = PlayerState::new(&r, 1, now).unwrap();
    let out = apply(
        &mut s,
        &r,
        now,
        &Action::Fight {
            biome: k("forest"),
            difficulty: k("normal"),
            seed: 42,
        },
    )
    .unwrap();
    let b = out.battle.unwrap();
    insta::assert_snapshot!(format!(
        "monster {} gold {} items {:?} xp {} energy {}\n{}",
        b.monster,
        b.gold,
        b.items,
        b.xp,
        b.energy_spent,
        b.log.render()
    ));
}
