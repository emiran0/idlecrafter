//! A single fight (GAME_DESIGN §7, D16, D17): pay energy, pick a monster, simulate, loot.

use serde::{Deserialize, Serialize};

use crate::combat::{BattleLog, monster_stats, player_stats, simulate};
use crate::events::{Event, Source};
use crate::modifiers::{Ctx, factor};
use crate::num;
use crate::progression::grant_xp;
use crate::rng::GameRng;
use crate::rules::{LootTable, ModifierStat, Rules, Unlock};
use crate::state::PlayerState;
use crate::types::{QtyMap, Timestamp};
use crate::{ActionError, ContentKey, Gold};

/// What the app needs to show and animate a fight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattleReport {
    pub biome: ContentKey,
    pub difficulty: ContentKey,
    pub monster: ContentKey,
    pub seed: u64,
    pub energy_spent: u32,
    pub gold: Gold,
    pub items: QtyMap,
    pub xp: u64,
    pub log: BattleLog,
}

pub fn unlocked(s: &PlayerState, rules: &Rules, u: &Unlock) -> bool {
    s.meets_levels(rules, &u.level)
        && u.quest
            .as_ref()
            .is_none_or(|q| s.quests.completed.contains(q))
}

/// Energy a fight costs right now: `ceil(difficulty.energy × energy_cost modifiers)`.
pub fn energy_cost(
    s: &PlayerState,
    rules: &Rules,
    biome: &ContentKey,
    base: u32,
    now: Timestamp,
) -> u32 {
    let ctx = Ctx {
        categories: [Some(&rules.config.combat.category), None],
        biome: Some(biome),
        ..Ctx::default()
    };
    let f = factor(rules, &s.effects, ModifierStat::EnergyCost, &ctx, now);
    u32::try_from(num::ceil_u64(f64::from(base) * f)).unwrap_or(u32::MAX)
}

/// Picks a monster by weight.
fn pick_monster<'a>(
    pool: &'a [(ContentKey, u32)],
    rng: &mut GameRng,
) -> Result<&'a ContentKey, ActionError> {
    let total: u64 = pool.iter().map(|(_, w)| u64::from(*w)).sum();
    if total == 0 {
        return Err(ActionError::UnknownContent);
    }
    let mut pick = rng.range(0, total - 1);
    for (m, w) in pool {
        if pick < u64::from(*w) {
            return Ok(m);
        }
        pick -= u64::from(*w);
    }
    Err(ActionError::UnknownContent)
}

/// Gold and drops from a loot table. Drop chances are fixed; `loot_mult` scales gold and
/// quantities (D27).
fn roll_loot(
    table: &LootTable,
    loot_mult: f64,
    rng: &mut GameRng,
) -> Result<(Gold, QtyMap), ActionError> {
    let mut gold = Gold::ZERO;
    if let Some((lo, hi)) = table.gold {
        let lo = u64::try_from(lo.get()).unwrap_or(0);
        let hi = u64::try_from(hi.get()).unwrap_or(0);
        let g = num::floor_u64(num::f(rng.range(lo, hi)) * loot_mult);
        gold = Gold::new(i64::try_from(g).map_err(|_| ActionError::Overflow)?)?;
    }
    let mut items = QtyMap::new();
    for d in &table.drops {
        if rng.chance(d.chance) {
            let q = num::floor_u64(num::f(rng.range(d.min, d.max)) * loot_mult);
            if q > 0 {
                let e = items.entry(d.item.clone()).or_default();
                *e = e.checked_add(q).ok_or(ActionError::Overflow)?;
            }
        }
    }
    Ok((gold, items))
}

pub fn fight(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    biome_key: &ContentKey,
    difficulty: &ContentKey,
    seed: u64,
) -> Result<(Vec<Event>, BattleReport), ActionError> {
    let biome = rules
        .biomes
        .get(biome_key)
        .ok_or(ActionError::UnknownContent)?;
    let diff = biome
        .difficulties
        .iter()
        .find(|d| &d.key == difficulty)
        .ok_or(ActionError::UnknownContent)?;
    if !unlocked(s, rules, &biome.unlock) || !unlocked(s, rules, &diff.unlock) {
        return Err(ActionError::Locked);
    }
    let cost = energy_cost(s, rules, biome_key, diff.energy, now);
    if s.energy < cost {
        return Err(ActionError::NotEnoughEnergy);
    }

    let mut rng = GameRng::new(seed, 0);
    let chosen = pick_monster(&biome.monsters, &mut rng)?;
    let monster = rules
        .monsters
        .get(chosen)
        .ok_or(ActionError::UnknownContent)?;

    let log = simulate(
        &rules.config.combat,
        player_stats(s, rules, now),
        monster_stats(monster, diff.stat_mult),
        &monster.powers,
        &mut rng,
    );

    let from = s.energy;
    s.energy = from - cost;
    let mut ev = vec![Event::EnergyChanged {
        from,
        to: s.energy,
        wasted: 0,
    }];
    let mut report = BattleReport {
        biome: biome_key.clone(),
        difficulty: difficulty.clone(),
        monster: chosen.clone(),
        seed,
        energy_spent: cost,
        gold: Gold::ZERO,
        items: QtyMap::new(),
        xp: 0,
        log,
    };
    if !report.log.won {
        ev.push(Event::BattleLost {
            biome: biome_key.clone(),
            difficulty: difficulty.clone(),
            monster: chosen.clone(),
        });
        return Ok((ev, report));
    }

    let combat = &rules.config.combat.category;
    let ctx = Ctx {
        categories: [Some(combat), None],
        biome: Some(biome_key),
        ..Ctx::default()
    };
    let loot_mult = diff.loot_mult * factor(rules, &s.effects, ModifierStat::LootMult, &ctx, now);
    if let Some(table) = rules.loot_tables.get(&monster.loot) {
        (report.gold, report.items) = roll_loot(table, loot_mult, &mut rng)?;
    }
    s.gold = s.gold.checked_add(report.gold)?;
    s.give_items(&report.items)?;
    let xp_f = factor(rules, &s.effects, ModifierStat::XpGain, &ctx, now);
    report.xp = num::floor_u64(num::f(monster.xp) * diff.xp_mult * xp_f);

    ev.push(Event::BattleWon {
        biome: biome_key.clone(),
        difficulty: difficulty.clone(),
        monster: chosen.clone(),
    });
    ev.push(Event::MonsterDefeated {
        monster: chosen.clone(),
    });
    if report.gold > Gold::ZERO {
        ev.push(Event::GoldGained {
            source: Source::Loot,
            amount: report.gold,
        });
    }
    if !report.items.is_empty() {
        ev.push(Event::ItemsGained {
            source: Source::Loot,
            items: report.items.clone(),
        });
    }
    grant_xp(s, rules, combat, report.xp, &mut ev);
    Ok((ev, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn wins_and_losses_pay_energy() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.energy = 100;
        let (mut wins, mut losses) = (0, 0);
        for seed in 0..20 {
            let before = s.clone();
            let (ev, rep) = fight(&mut s, &r, ts(0), &k("forest"), &k("normal"), seed).unwrap();
            assert_eq!(s.energy, before.energy - 5);
            if rep.log.won {
                wins += 1;
                assert!(ev.iter().any(|e| matches!(e, Event::BattleWon { .. })));
                assert!(rep.xp > 0);
                assert_eq!(s.gold.get() - before.gold.get(), rep.gold.get());
            } else {
                losses += 1;
                // D16: only the energy.
                assert_eq!((s.gold, &s.inventory), (before.gold, &before.inventory));
            }
            if s.energy < 5 {
                s.energy = 100;
            }
        }
        assert!(wins > 0, "{wins} wins / {losses} losses");
    }

    #[test]
    fn locks_and_costs() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let f = |s: &mut PlayerState, b: &str, d: &str| {
            fight(s, &r, ts(0), &k(b), &k(d), 1).map(|_| ())
        };
        assert_eq!(
            f(&mut s, "nope", "normal"),
            Err(ActionError::UnknownContent)
        );
        assert_eq!(
            f(&mut s, "forest", "nope"),
            Err(ActionError::UnknownContent)
        );
        assert_eq!(f(&mut s, "forest", "hard"), Err(ActionError::Locked));
        assert_eq!(f(&mut s, "cave", "normal"), Err(ActionError::Locked));
        s.energy = 4;
        assert_eq!(
            f(&mut s, "forest", "normal"),
            Err(ActionError::NotEnoughEnergy)
        );
        s.energy = 50;
        s.quests.completed.insert(k("q.two"));
        assert!(f(&mut s, "cave", "normal").is_ok());
        s.xp.insert(k("combat"), 50);
        assert!(f(&mut s, "forest", "hard").is_ok());
        let mut empty = r.clone();
        empty.biomes.get_mut(&k("forest")).unwrap().monsters = vec![(k("rat"), 0)];
        assert_eq!(
            fight(&mut s, &empty, ts(0), &k("forest"), &k("normal"), 1).map(|_| ()),
            Err(ActionError::UnknownContent)
        );
        empty.biomes.get_mut(&k("forest")).unwrap().monsters = vec![(k("ghost"), 1)];
        assert_eq!(
            fight(&mut s, &empty, ts(0), &k("forest"), &k("normal"), 1).map(|_| ()),
            Err(ActionError::UnknownContent)
        );
    }
}
