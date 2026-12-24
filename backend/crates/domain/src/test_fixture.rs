//! A tiny hand-built rule set for unit and property tests. Numbers here are test data, not
//! game balance (real numbers live in `content/`).

#![allow(clippy::too_many_lines, clippy::type_complexity)]

use std::collections::{BTreeMap, BTreeSet};

use crate::rules::{
    Achievement, Biome, Category, CombatConfig, Config, CountMode, Craft, Difficulty, Drop, Effect,
    Equipment, EquipmentKind, EquipmentTier, Item, LevelCurve, LootTable, MaterialGrowth,
    ModifierStat, Monster, Objective, Op, Power, Producer, ProducerOutput, Quest, QuestUnlock,
    Recipe, Rewards, Rules, StartingKit, StatRef, Target, Trigger, Unlock, UpgradeTable,
};
use crate::types::{QtyMap, Stats};
use crate::{ContentKey, Gold};

pub fn k(s: &str) -> ContentKey {
    ContentKey::new(s).unwrap()
}

pub fn g(n: i64) -> Gold {
    Gold::new(n).unwrap()
}

pub fn qty(pairs: &[(&str, u64)]) -> QtyMap {
    pairs.iter().map(|(s, q)| (k(s), *q)).collect()
}

pub fn stats(pairs: &[(&str, f64)]) -> Stats {
    pairs.iter().map(|(s, v)| ((*s).to_owned(), *v)).collect()
}

fn item(cat: &str, gold: i64, xp: u64, tags: &[&str], untradable: bool) -> Item {
    Item {
        category: k(cat),
        gold_value: g(gold),
        xp,
        tags: tags
            .iter()
            .map(|t| (*t).to_owned())
            .collect::<BTreeSet<_>>(),
        untradable,
    }
}

fn tier(
    level_req: u32,
    craft: Option<(&[(&str, u64)], i64, u64)>,
    st: Stats,
    queue: u32,
) -> EquipmentTier {
    EquipmentTier {
        level_req,
        craft: craft.map(|(inputs, gold, seconds)| Craft {
            inputs: qty(inputs),
            gold: g(gold),
            seconds,
        }),
        stats: st,
        queue_slots: queue,
    }
}

fn equipment(
    kind: EquipmentKind,
    cat: Option<&str>,
    slot: Option<&str>,
    max: u32,
    tiers: Vec<EquipmentTier>,
    upgrade: Option<&str>,
) -> Equipment {
    Equipment {
        kind,
        category: cat.map(k),
        slot: slot.map(str::to_owned),
        max_instances: max,
        tiers,
        upgrade_table: upgrade.map(k),
        untradable: false,
    }
}

fn quest(
    group: &str,
    after: &[&str],
    objectives: Vec<Objective>,
    count: CountMode,
    rewards: Rewards,
) -> Quest {
    Quest {
        group: k(group),
        unlock: QuestUnlock {
            quests: after.iter().map(|s| k(s)).collect(),
            ..QuestUnlock::default()
        },
        objectives,
        count,
        rewards,
    }
}

fn unlock(level: &[(&str, u32)], quest: Option<&str>) -> Unlock {
    Unlock {
        level: level.iter().map(|(c, l)| (k(c), *l)).collect(),
        quest: quest.map(k),
    }
}

fn difficulty(key: &str, energy: u32, mult: f64, unlock: Unlock) -> Difficulty {
    Difficulty {
        key: k(key),
        energy,
        stat_mult: mult,
        loot_mult: mult,
        xp_mult: mult,
        unlock,
    }
}

pub fn rules() -> Rules {
    use EquipmentKind::{Armour, Station, Tool, Weapon};
    let table = || Category {
        level_curve: LevelCurve::Table(vec![0, 10, 30]),
    };
    let mut r = Rules {
        config: Config {
            offline_cap_secs: 3_600,
            energy_max: 100,
            energy_regen_per_minute: 0,
            quick_sell_mult: 1.0,
            market: crate::rules::MarketConfig {
                fee_pct: 5,
                listing_secs: 3_600,
                max_unit_price: g(1_000_000),
            },
            combat: CombatConfig {
                max_turns: 30,
                defence_factor: 0.5,
                damage_roll: (0.9, 1.1),
                category: k("combat"),
                base: stats(&[
                    ("hp", 50.0),
                    ("attack", 6.0),
                    ("defence", 2.0),
                    ("speed", 3.0),
                    ("crit_chance", 0.1),
                    ("crit_mult", 1.5),
                ]),
                per_level: stats(&[("hp", 5.0), ("attack", 1.0)]),
            },
            starting_kit: StartingKit {
                gold: g(100),
                energy: 20,
                items: qty(&[("ore", 10)]),
                equipment: vec![k("hands")],
            },
        },
        ..Rules::default()
    };
    r.categories.insert(k("mining"), table());
    r.categories.insert(k("cooking"), table());
    r.categories.insert(
        k("combat"),
        Category {
            level_curve: LevelCurve::Geometric {
                first: 50,
                ratio: 2.0,
                max_level: 5,
            },
        },
    );

    r.items
        .insert(k("ore"), item("mining", 2, 1, &["ore"], false));
    r.items
        .insert(k("bar"), item("mining", 10, 2, &["bar"], false));
    r.items
        .insert(k("meal"), item("cooking", 5, 1, &["meal"], false));
    r.items
        .insert(k("potion"), item("cooking", 3, 0, &["potion"], false));
    r.items
        .insert(k("relic"), item("mining", 0, 0, &["quest_material"], true));
    r.items
        .insert(k("pelt"), item("combat", 4, 0, &["pelt"], false));

    r.equipment.insert(
        k("hands"),
        equipment(
            Tool,
            None,
            None,
            1,
            vec![tier(1, None, Stats::new(), 0)],
            None,
        ),
    );
    r.equipment.insert(
        k("pick"),
        equipment(
            Tool,
            Some("mining"),
            None,
            2,
            vec![
                tier(1, Some((&[("ore", 5)], 0, 10)), Stats::new(), 0),
                tier(2, Some((&[("bar", 2)], 20, 0)), Stats::new(), 0),
            ],
            Some("std"),
        ),
    );
    r.equipment.insert(
        k("furnace"),
        equipment(
            Station,
            Some("mining"),
            None,
            1,
            vec![
                tier(1, Some((&[("ore", 5)], 0, 0)), Stats::new(), 2),
                tier(1, Some((&[("bar", 1)], 0, 0)), Stats::new(), 3),
            ],
            None,
        ),
    );
    r.equipment.insert(
        k("sword"),
        equipment(
            Weapon,
            Some("combat"),
            Some("weapon"),
            3,
            vec![tier(
                1,
                Some((&[("bar", 2)], 0, 0)),
                stats(&[("attack", 4.0)]),
                0,
            )],
            Some("std"),
        ),
    );
    r.equipment.insert(
        k("helm"),
        equipment(
            Armour,
            Some("combat"),
            Some("head"),
            1,
            vec![tier(1, None, stats(&[("defence", 2.0), ("hp", 10.0)]), 0)],
            None,
        ),
    );

    let out = |item: &str, chance: f64, q: u64| ProducerOutput {
        item: k(item),
        chance,
        qty: q,
    };
    r.producers.insert(
        (k("hands"), 1),
        Producer {
            tick_seconds: 10,
            storage_cap: None,
            inputs: QtyMap::new(),
            outputs: vec![out("ore", 0.5, 1)],
        },
    );
    r.producers.insert(
        (k("pick"), 1),
        Producer {
            tick_seconds: 5,
            storage_cap: None,
            inputs: QtyMap::new(),
            outputs: vec![out("ore", 0.8, 1)],
        },
    );
    r.producers.insert(
        (k("pick"), 2),
        Producer {
            tick_seconds: 5,
            storage_cap: Some(1_000),
            inputs: QtyMap::new(),
            outputs: vec![out("ore", 1.0, 2)],
        },
    );

    r.recipes.insert(
        k("smelt"),
        Recipe {
            station: k("furnace"),
            min_station_tier: 1,
            level_req: BTreeMap::new(),
            inputs: qty(&[("ore", 2)]),
            outputs: qty(&[("bar", 1)]),
            seconds: 10,
        },
    );
    r.recipes.insert(
        k("cook"),
        Recipe {
            station: k("furnace"),
            min_station_tier: 1,
            level_req: [(k("mining"), 1)].into_iter().collect(),
            inputs: qty(&[("ore", 1)]),
            outputs: qty(&[("meal", 1)]),
            seconds: 5,
        },
    );
    r.recipes.insert(
        k("feast"),
        Recipe {
            station: k("furnace"),
            min_station_tier: 2,
            level_req: [(k("cooking"), 2)].into_iter().collect(),
            inputs: qty(&[("bar", 1)]),
            outputs: qty(&[("meal", 3)]),
            seconds: 5,
        },
    );

    r.consumables.insert(
        k("meal"),
        vec![
            Effect::RestoreEnergy { amount: 15 },
            Effect::StatMod {
                stat: StatRef::Combat("attack".into()),
                op: Op::Mul,
                value: 1.5,
                duration_seconds: Some(600),
                turns: None,
            },
            Effect::Heal { amount: 5 },
        ],
    );
    r.consumables.insert(
        k("potion"),
        vec![Effect::StatMod {
            stat: StatRef::Modifier(
                ModifierStat::ProductionChance,
                Target::Category(k("mining")),
            ),
            op: Op::Mul,
            value: 2.0,
            duration_seconds: Some(600),
            turns: None,
        }],
    );

    r.upgrade_tables.insert(
        k("std"),
        UpgradeTable {
            max_level: 3,
            gold_base: g(10),
            gold_growth: 2.0,
            materials: vec![MaterialGrowth {
                item: k("bar"),
                base: 1,
                growth: 2.0,
            }],
            stat_growth_pct_per_level: 10.0,
            special: [(3, qty(&[("relic", 1)]))].into_iter().collect(),
        },
    );

    r.monsters.insert(
        k("rat"),
        Monster {
            level: 1,
            stats: stats(&[
                ("hp", 20.0),
                ("attack", 4.0),
                ("defence", 1.0),
                ("speed", 2.0),
                ("crit_chance", 0.05),
                ("crit_mult", 1.5),
            ]),
            buffs: vec![],
            powers: vec![],
            xp: 30,
            loot: k("rat"),
        },
    );
    r.monsters.insert(
        k("wolf"),
        Monster {
            level: 3,
            stats: stats(&[
                ("hp", 60.0),
                ("attack", 9.0),
                ("defence", 3.0),
                ("speed", 5.0),
                ("crit_chance", 0.1),
                ("crit_mult", 2.0),
            ]),
            buffs: vec![crate::rules::Buff {
                stat: "speed".into(),
                op: Op::Add,
                value: 1.0,
            }],
            powers: vec![
                Power {
                    trigger: Trigger::OnStart,
                    effect: Effect::Shield {
                        amount: 5,
                        turns: Some(2),
                    },
                },
                Power {
                    trigger: Trigger::EveryNTurns(3),
                    effect: Effect::DamageOverTime {
                        per_turn: 2,
                        turns: 2,
                    },
                },
                Power {
                    trigger: Trigger::BelowHpPct(50),
                    effect: Effect::Heal { amount: 10 },
                },
                Power {
                    trigger: Trigger::EveryNTurns(4),
                    effect: Effect::Stun { turns: 1 },
                },
                Power {
                    trigger: Trigger::EveryNTurns(2),
                    effect: Effect::StatMod {
                        stat: StatRef::Combat("attack".into()),
                        op: Op::Add,
                        value: 1.0,
                        duration_seconds: None,
                        turns: Some(1),
                    },
                },
            ],
            xp: 80,
            loot: k("wolf"),
        },
    );

    r.biomes.insert(
        k("forest"),
        Biome {
            unlock: Unlock::default(),
            difficulties: vec![
                difficulty("normal", 5, 1.0, Unlock::default()),
                difficulty("hard", 8, 2.0, unlock(&[("combat", 2)], None)),
            ],
            monsters: vec![(k("rat"), 70), (k("wolf"), 30)],
        },
    );
    r.biomes.insert(
        k("cave"),
        Biome {
            unlock: unlock(&[], Some("q.two")),
            difficulties: vec![difficulty("normal", 5, 1.0, Unlock::default())],
            monsters: vec![(k("wolf"), 1)],
        },
    );

    r.loot_tables.insert(
        k("rat"),
        LootTable {
            gold: Some((g(1), g(3))),
            drops: vec![Drop {
                item: k("pelt"),
                chance: 0.5,
                min: 1,
                max: 2,
            }],
        },
    );
    r.loot_tables.insert(
        k("wolf"),
        LootTable {
            gold: Some((g(5), g(10))),
            drops: vec![Drop {
                item: k("pelt"),
                chance: 1.0,
                min: 2,
                max: 3,
            }],
        },
    );

    let reward = |gold: i64| Rewards {
        gold: g(gold),
        ..Rewards::default()
    };
    // A small tree: q.one → q.two → q.three (tutorial), plus side quests open from the start.
    r.quests.insert(
        k("q.one"),
        quest(
            "tutorial",
            &[],
            vec![Objective::CraftItems {
                item: k("pick"),
                qty: 1,
            }],
            CountMode::Lifetime,
            Rewards {
                gold: g(10),
                xp: [(k("mining"), 5)].into_iter().collect(),
                ..Rewards::default()
            },
        ),
    );
    r.quests.insert(
        k("q.two"),
        quest(
            "tutorial",
            &["q.one"],
            vec![Objective::ProduceItems {
                item: k("ore"),
                qty: 5,
            }],
            CountMode::SinceUnlock,
            Rewards {
                items: qty(&[("relic", 1)]),
                equipment: vec![k("helm")],
                ..Rewards::default()
            },
        ),
    );
    r.quests.insert(
        k("q.three"),
        quest(
            "tutorial",
            &["q.two"],
            vec![Objective::DeliverItems {
                items: qty(&[("ore", 3)]),
            }],
            CountMode::Lifetime,
            reward(5),
        ),
    );
    let side = |obj| quest("side", &[], vec![obj], CountMode::Lifetime, reward(1));
    r.quests.insert(
        k("side.sell"),
        side(Objective::SellItems {
            item: k("ore"),
            qty: 2,
        }),
    );
    r.quests.insert(
        k("side.rat"),
        side(Objective::DefeatMonsters {
            monster: k("rat"),
            qty: 1,
        }),
    );
    r.quests.insert(
        k("side.level"),
        side(Objective::ReachLevel {
            category: k("mining"),
            level: 2,
        }),
    );
    r.quests
        .insert(k("side.pay"), side(Objective::PayGold { gold: g(10) }));
    r.quests.insert(
        k("side.upgrade"),
        side(Objective::UpgradeEquipment {
            equipment: k("pick"),
            level: 1,
        }),
    );
    r.quests.insert(
        k("side.clear"),
        side(Objective::ClearBiome {
            biome: k("forest"),
            difficulty: k("normal"),
            qty: 1,
        }),
    );
    r.quests.insert(
        k("side.eat"),
        side(Objective::UseItems {
            item: k("meal"),
            qty: 1,
        }),
    );
    r.quests.insert(
        k("side.relic"),
        quest(
            "side",
            &["q.three"],
            vec![Objective::ProduceItems {
                item: k("relic"),
                qty: 1,
            }],
            CountMode::SinceUnlock,
            reward(1),
        ),
    );

    r.achievements.insert(
        k("miner"),
        Achievement {
            category: k("mining"),
            stat: "produced_tag:ore".into(),
            tiers: vec![(5, 10), (50, 20)],
        },
    );
    r.achievements.insert(
        k("fighter"),
        Achievement {
            category: k("combat"),
            stat: "battles_won".into(),
            tiers: vec![(1, 5)],
        },
    );
    r
}
