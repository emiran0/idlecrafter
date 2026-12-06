//! Event subscribers (ARCHITECTURE §6, D28): pure functions `(&state, &event, &rules) ->
//! Vec<Change>`. One applier turns changes into state and follow-up events; the worklist runs
//! until nothing new happens, so achievement XP → level-up → rank all land in one pass.

use crate::ContentKey;
use crate::events::Event;
use crate::progression::{grant_xp, total_level, total_xp};
use crate::rules::{Objective, Rules};
use crate::state::{PlayerState, Rank};
use crate::types::Timestamp;

/// Tag that makes a consumable count as a meal (`meals_eaten`, CONTENT §3.1).
pub const MEAL_TAG: &str = "meal";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Stat { stat: String, by: u64 },
    QuestProgress { quest: ContentKey, by: u64 },
    Achievement { key: ContentKey, tier: u32 },
    Rank,
}

type Subscriber = fn(&PlayerState, &Event, &Rules) -> Vec<Change>;

/// Order matters only for readability: every change is applied before the next event.
const SUBSCRIBERS: [Subscriber; 4] = [stats, quests, achievements, rank];

/// Lifetime counters (GAME_DESIGN §9).
pub fn stats(_: &PlayerState, e: &Event, rules: &Rules) -> Vec<Change> {
    let mut c = Vec::new();
    let mut add = |stat: String, by: u64| {
        if by > 0 {
            c.push(Change::Stat { stat, by });
        }
    };
    match e {
        Event::ItemProduced { item, qty, .. } => {
            add(format!("produced:{item}"), *qty);
            if let Some(def) = rules.items.get(item) {
                for t in &def.tags {
                    add(format!("produced_tag:{t}"), *qty);
                }
                add(format!("produced_category:{}", def.category), *qty);
            }
        }
        Event::ItemCrafted { item, qty, .. } => {
            add(format!("crafted:{item}"), *qty);
            if let Some(def) = rules.items.get(item) {
                add(format!("crafted_category:{}", def.category), *qty);
            }
        }
        Event::EquipmentCrafted { equipment, .. } => {
            add(format!("crafted:{equipment}"), 1);
            if let Some(cat) = rules
                .equipment
                .get(equipment)
                .and_then(|e| e.category.as_ref())
            {
                add(format!("crafted_category:{cat}"), 1);
            }
        }
        Event::MonsterDefeated { monster } => add(format!("defeated:{monster}"), 1),
        Event::BattleWon { .. } => add("battles_won".into(), 1),
        Event::ItemUsed { item, qty } => {
            add(format!("used:{item}"), *qty);
            if rules
                .items
                .get(item)
                .is_some_and(|d| d.tags.contains(MEAL_TAG))
            {
                add("meals_eaten".into(), *qty);
            }
        }
        Event::ItemSold { qty, gold, .. } => {
            add("items_sold".into(), *qty);
            add("gold_earned".into(), u64::try_from(gold.get()).unwrap_or(0));
        }
        Event::GoldGained { amount, .. } => {
            add(
                "gold_earned".into(),
                u64::try_from(amount.get()).unwrap_or(0),
            );
        }
        Event::QuestCompleted { .. } => add("quests_completed".into(), 1),
        _ => {}
    }
    c
}

/// How much an event advances an event-counted objective.
fn counts(o: &Objective, e: &Event) -> u64 {
    match (o, e) {
        (Objective::ProduceItems { item, .. }, Event::ItemProduced { item: i, qty, .. })
        | (Objective::CraftItems { item, .. }, Event::ItemCrafted { item: i, qty, .. })
        | (Objective::SellItems { item, .. }, Event::ItemSold { item: i, qty, .. })
        | (Objective::UseItems { item, .. }, Event::ItemUsed { item: i, qty })
            if item == i =>
        {
            *qty
        }
        (Objective::CraftItems { item, .. }, Event::EquipmentCrafted { equipment, .. })
            if item == equipment =>
        {
            1
        }
        (Objective::DefeatMonsters { monster, .. }, Event::MonsterDefeated { monster: m })
            if monster == m =>
        {
            1
        }
        (
            Objective::ClearBiome {
                biome, difficulty, ..
            },
            Event::BattleWon {
                biome: b,
                difficulty: d,
                ..
            },
        ) if biome == b && difficulty == d => 1,
        _ => 0,
    }
}

/// Quest progress, counted from acceptance (GAME_DESIGN §8).
pub fn quests(s: &PlayerState, e: &Event, rules: &Rules) -> Vec<Change> {
    s.quests
        .active
        .keys()
        .filter_map(|key| {
            let q = rules.quests.get(key)?;
            let by = counts(&q.objective, e);
            (by > 0).then(|| Change::QuestProgress {
                quest: key.clone(),
                by,
            })
        })
        .collect()
}

/// Achievement tiers reached by a changed stat. Granted automatically (GAME_DESIGN §9).
pub fn achievements(s: &PlayerState, e: &Event, rules: &Rules) -> Vec<Change> {
    let Event::StatChanged { stat, value } = e else {
        return Vec::new();
    };
    let mut c = Vec::new();
    for (key, a) in &rules.achievements {
        if &a.stat != stat {
            continue;
        }
        let have = s.achievements.get(key).copied().unwrap_or(0);
        let reached = a.tiers.iter().take_while(|(at, _)| at <= value).count();
        let reached = u32::try_from(reached).unwrap_or(u32::MAX);
        for tier in have + 1..=reached {
            c.push(Change::Achievement {
                key: key.clone(),
                tier,
            });
        }
    }
    c
}

/// Leaderboard key, updated in the same pass as XP (GAME_DESIGN §10).
pub fn rank(_: &PlayerState, e: &Event, _: &Rules) -> Vec<Change> {
    if matches!(e, Event::XpGained { .. }) {
        vec![Change::Rank]
    } else {
        Vec::new()
    }
}

fn apply_change(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    c: Change,
    out: &mut Vec<Event>,
) {
    match c {
        Change::Stat { stat, by } => {
            let value = s.bump_stat(&stat, by);
            out.push(Event::StatChanged { stat, value });
        }
        Change::QuestProgress { quest, by } => {
            let target = rules
                .quests
                .get(&quest)
                .and_then(|q| q.objective.counted_target())
                .unwrap_or(0);
            if let Some(p) = s.quests.active.get_mut(&quest) {
                *p = p.saturating_add(by);
                out.push(Event::QuestProgressed {
                    quest,
                    progress: *p,
                    target,
                });
            }
        }
        Change::Achievement { key, tier } => {
            let have = s.achievements.get(&key).copied().unwrap_or(0);
            let Some(a) = rules.achievements.get(&key) else {
                return;
            };
            if tier <= have {
                return;
            }
            s.achievements.insert(key.clone(), tier);
            out.push(Event::AchievementUnlocked {
                achievement: key,
                tier,
            });
            let i = usize::try_from(tier - 1).unwrap_or(usize::MAX);
            if let Some((_, xp)) = a.tiers.get(i) {
                grant_xp(s, rules, &a.category, *xp, out);
            }
        }
        Change::Rank => {
            let total_level = total_level(rules, &s.xp);
            let total_xp = total_xp(&s.xp);
            if (total_level, total_xp) != (s.rank.total_level, s.rank.total_xp) {
                s.rank = Rank {
                    total_level,
                    total_xp,
                    reached_at: now,
                };
                out.push(Event::RankChanged {
                    total_level,
                    total_xp,
                });
            }
        }
    }
}

/// Runs every subscriber over `events` (and over the events they cause), appending those.
///
/// Always terminates, without a cap: changes only emit `StatChanged`, `QuestProgressed`,
/// `AchievementUnlocked`, `XpGained`, `LevelUp` and `RankChanged`. Of those, only
/// `StatChanged` (→ achievement tiers, which only go up and are finite) and `XpGained`
/// (→ one rank update) cause further changes, and none of the follow-ups is an event the
/// `stats` subscriber counts.
pub fn run(s: &mut PlayerState, rules: &Rules, now: Timestamp, events: &mut Vec<Event>) {
    let mut i = 0;
    while i < events.len() {
        let e = events[i].clone();
        for sub in SUBSCRIBERS {
            for c in sub(s, &e, rules) {
                let mut new = Vec::new();
                apply_change(s, rules, now, c, &mut new);
                events.extend(new);
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Source;
    use crate::test_fixture::{g, k, rules};
    use crate::types::InstanceId;

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn stats_achievements_xp_and_rank() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let mut ev = vec![Event::ItemProduced {
            instance: InstanceId(1),
            item: k("ore"),
            qty: 60,
        }];
        run(&mut s, &r, ts(7), &mut ev);
        assert_eq!(s.stats["produced:ore"], 60);
        assert_eq!(s.stats["produced_tag:ore"], 60);
        assert_eq!(s.stats["produced_category:mining"], 60);
        assert_eq!(s.achievements[&k("miner")], 2);
        // 10 + 20 achievement XP.
        assert_eq!(s.xp[&k("mining")], 30);
        assert_eq!(s.rank.total_level, 5);
        assert_eq!(s.rank.reached_at, ts(7));
        assert!(ev.iter().any(|e| matches!(e, Event::RankChanged { .. })));
        // Re-running the same stat value unlocks nothing new.
        let n = ev.len();
        let mut again = vec![Event::StatChanged {
            stat: "produced_tag:ore".into(),
            value: 60,
        }];
        run(&mut s, &r, ts(8), &mut again);
        assert_eq!(again.len(), 1);
        assert!(n > 1);
    }

    #[test]
    fn quest_counting() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        for q in ["side.sell", "side.rat", "side.clear", "side.eat", "q.two"] {
            s.quests.active.insert(k(q), 0);
        }
        let mut ev = vec![
            Event::EquipmentCrafted {
                instance: InstanceId(5),
                equipment: k("pick"),
                tier: 1,
            },
            Event::EquipmentTierUp {
                instance: InstanceId(5),
                equipment: k("pick"),
                tier: 2,
            },
            Event::ItemSold {
                item: k("ore"),
                qty: 2,
                gold: g(4),
            },
            Event::MonsterDefeated { monster: k("rat") },
            Event::BattleWon {
                biome: k("forest"),
                difficulty: k("normal"),
                monster: k("rat"),
            },
            Event::ItemUsed {
                item: k("meal"),
                qty: 1,
            },
            Event::ItemProduced {
                instance: InstanceId(1),
                item: k("bar"),
                qty: 1,
            },
            Event::ItemCrafted {
                station: InstanceId(2),
                recipe: k("smelt"),
                item: k("bar"),
                qty: 3,
            },
            Event::GoldGained {
                source: Source::Loot,
                amount: g(3),
            },
            Event::QuestCompleted { quest: k("x") },
        ];
        run(&mut s, &r, ts(0), &mut ev);
        for q in ["q.one", "side.sell", "side.rat", "side.clear", "side.eat"] {
            assert!(s.quests.active[&k(q)] >= 1, "{q}");
        }
        assert_eq!(s.quests.active[&k("q.two")], 0);
        assert_eq!(s.stats["gold_earned"], 7);
        assert_eq!(s.stats["meals_eaten"], 1);
        assert_eq!(s.stats["crafted:pick"], 1);
        assert_eq!(s.stats["crafted_category:mining"], 4);
        assert_eq!(s.stats["battles_won"], 1);
        assert_eq!(s.stats["quests_completed"], 1);
        assert_eq!(s.achievements[&k("fighter")], 1);
        assert_eq!(s.xp[&k("combat")], 5);
    }

    #[test]
    fn stale_changes_are_ignored() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let mut out = Vec::new();
        apply_change(
            &mut s,
            &r,
            ts(0),
            Change::QuestProgress {
                quest: k("side.rat"),
                by: 1,
            },
            &mut out,
        );
        apply_change(
            &mut s,
            &r,
            ts(0),
            Change::Achievement {
                key: k("ghost"),
                tier: 1,
            },
            &mut out,
        );
        s.achievements.insert(k("miner"), 2);
        apply_change(
            &mut s,
            &r,
            ts(0),
            Change::Achievement {
                key: k("miner"),
                tier: 1,
            },
            &mut out,
        );
        apply_change(&mut s, &r, ts(0), Change::Rank, &mut out);
        assert_eq!(out, vec![]);
    }
}
