//! Builds the engine's [`domain::Rules`] from validated content (D25).

use domain::rules::{
    Achievement, Biome, Buff, Category, CombatConfig, Config, Craft, Difficulty, Drop, Effect,
    Equipment, EquipmentKind, EquipmentTier, Item, LevelCurve, LootTable, MaterialGrowth, Modifier,
    ModifierStat, Monster, Objective, Power, Producer, ProducerOutput, Quest, QuestUnlock, Recipe,
    Rewards, Rules, StartingKit, StatRef, Target, Trigger, Unlock, UpgradeTable,
};
use domain::{Gold, Timestamp};

use crate::Content;
use crate::schema;

impl Content {
    /// The engine view of this content. Expects content that passed `check`; anything the
    /// engine can't represent is an error naming the entry.
    pub fn rules(&self) -> Result<Rules, String> {
        // Deprecated quests disappear; as prerequisites (of quests, biomes and difficulties)
        // they count as met (D31).
        let live = |k: &domain::ContentKey| self.quests.get(k).is_some_and(|q| !q.deprecated);
        let mut r = Rules {
            config: config(&self.config),
            ..Rules::default()
        };
        for (k, c) in &self.categories {
            r.categories.insert(k.clone(), category(c));
        }
        for (k, i) in &self.items {
            r.items.insert(
                k.clone(),
                Item {
                    category: i.category.clone(),
                    gold_value: i.gold_value,
                    xp: i.xp,
                    tags: i.tags.iter().cloned().collect(),
                    untradable: i.untradable,
                },
            );
        }
        for (k, e) in &self.equipment {
            r.equipment.insert(k.clone(), equipment(e));
        }
        for p in &self.producers {
            r.producers
                .insert((p.equipment.clone(), p.tier), producer(p));
        }
        for (k, rec) in self.recipes.iter().filter(|(_, r)| !r.deprecated) {
            r.recipes.insert(k.clone(), recipe(rec));
        }
        for (k, c) in &self.consumables {
            let effects = c.effects.iter().map(effect).collect::<Result<_, _>>();
            r.consumables.insert(k.clone(), effects.map_err(ctx(k))?);
        }
        for (k, t) in &self.upgrade_tables {
            r.upgrade_tables
                .insert(k.clone(), upgrade_table(t).map_err(ctx(k))?);
        }
        for (k, m) in &self.monsters {
            r.monsters.insert(k.clone(), monster(m).map_err(ctx(k))?);
        }
        for (k, b) in &self.biomes {
            r.biomes.insert(k.clone(), biome(b, &live));
        }
        for (k, l) in &self.loot_tables {
            r.loot_tables.insert(k.clone(), loot_table(l));
        }
        for (k, q) in self.quests.iter().filter(|(_, q)| !q.deprecated) {
            r.quests.insert(k.clone(), quest(q, &live));
        }
        for (k, a) in &self.achievements {
            r.achievements.insert(
                k.clone(),
                Achievement {
                    category: a.category.clone(),
                    stat: a.stat.clone(),
                    tiers: a.tiers.iter().map(|t| (t.at, t.xp)).collect(),
                },
            );
        }
        for (k, m) in &self.modifiers {
            r.modifiers.push(modifier(k, m)?);
        }
        Ok(r)
    }
}

/// Prefixes an error with the entry key.
fn ctx(k: &domain::ContentKey) -> impl Fn(String) -> String + '_ {
    move |m| format!("{k}: {m}")
}

fn config(cfg: &schema::Config) -> Config {
    Config {
        offline_cap_secs: u64::from(cfg.offline_cap_hours) * 3_600,
        energy_max: cfg.energy.max,
        energy_regen_per_minute: cfg.energy.regen_per_minute,
        quick_sell_mult: cfg.market.quick_sell_mult,
        market: domain::rules::MarketConfig {
            fee_pct: cfg.market.fee_pct,
            listing_secs: u64::from(cfg.market.listing_hours) * 3_600,
            max_unit_price: cfg.market.max_unit_price,
        },
        combat: CombatConfig {
            max_turns: cfg.combat.max_turns,
            defence_factor: cfg.combat.defence_factor,
            damage_roll: (cfg.combat.damage_roll[0], cfg.combat.damage_roll[1]),
            category: cfg.combat.category.clone(),
            base: cfg.combat.player.base.clone(),
            per_level: cfg.combat.player.per_level.clone(),
        },
        starting_kit: StartingKit {
            gold: cfg.starting_kit.gold,
            energy: cfg.starting_kit.energy,
            items: cfg.starting_kit.items.clone(),
            equipment: cfg.starting_kit.equipment.clone(),
        },
    }
}

fn category(c: &schema::Category) -> Category {
    let level_curve = match &c.level_curve {
        schema::LevelCurve::Table { xp } => LevelCurve::Table(xp.clone()),
        schema::LevelCurve::Geometric {
            first,
            ratio,
            max_level,
        } => LevelCurve::Geometric {
            first: *first,
            ratio: *ratio,
            max_level: *max_level,
        },
    };
    Category { level_curve }
}

fn producer(p: &schema::Producer) -> Producer {
    Producer {
        tick_seconds: u64::from(p.tick_seconds),
        storage_cap: p.storage_cap,
        outputs: p
            .outputs
            .iter()
            .map(|o| ProducerOutput {
                item: o.item.clone(),
                chance: o.chance,
                qty: o.qty,
                inputs: o.inputs.clone(),
            })
            .collect(),
    }
}

fn recipe(r: &schema::Recipe) -> Recipe {
    Recipe {
        station: r.station.clone(),
        min_station_tier: r.min_station_tier,
        level_req: r.level_req.clone(),
        inputs: r.inputs.clone(),
        outputs: r.outputs.clone(),
        seconds: u64::from(r.seconds),
    }
}

fn monster(m: &schema::Monster) -> Result<Monster, String> {
    let powers = m
        .powers
        .iter()
        .map(|p| {
            Ok(Power {
                trigger: match p.trigger {
                    schema::Trigger::OnStart => Trigger::OnStart,
                    schema::Trigger::EveryNTurns(n) => Trigger::EveryNTurns(n),
                    schema::Trigger::BelowHpPct(n) => Trigger::BelowHpPct(n),
                },
                effect: effect(&p.effect)?,
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(Monster {
        level: m.level,
        stats: m.stats.clone(),
        buffs: m
            .buffs
            .iter()
            .map(|b| Buff {
                stat: b.stat.clone(),
                op: b.op,
                value: b.value,
            })
            .collect(),
        powers,
        xp: m.xp,
        loot: m.loot.clone(),
    })
}

fn biome(b: &schema::Biome, live: &impl Fn(&domain::ContentKey) -> bool) -> Biome {
    Biome {
        unlock: unlock(b.unlock.as_ref(), live),
        difficulties: b
            .difficulties
            .iter()
            .map(|d| Difficulty {
                key: d.key.clone(),
                energy: d.energy,
                stat_mult: d.stat_mult,
                loot_mult: d.loot_mult,
                xp_mult: d.xp_mult,
                unlock: unlock(d.unlock.as_ref(), live),
            })
            .collect(),
        monsters: b
            .monsters
            .iter()
            .map(|m| (m.monster.clone(), m.weight))
            .collect(),
    }
}

fn loot_table(l: &schema::LootTable) -> LootTable {
    LootTable {
        gold: l.gold.as_ref().map(|g| (g.min, g.max)),
        drops: l
            .drops
            .iter()
            .map(|d| Drop {
                item: d.item.clone(),
                chance: d.chance,
                min: d.qty[0],
                max: d.qty[1],
            })
            .collect(),
    }
}

fn modifier(k: &domain::ContentKey, m: &schema::Modifier) -> Result<Modifier, String> {
    Ok(Modifier {
        key: k.clone(),
        target: Target::parse(&m.target).ok_or_else(|| format!("{k}: bad target"))?,
        stat: m.stat,
        op: m.op,
        value: m.value,
        from: timestamp(&m.from).ok_or_else(|| format!("{k}: bad `from`"))?,
        until: timestamp(&m.until).ok_or_else(|| format!("{k}: bad `until`"))?,
    })
}

fn equipment(e: &schema::Equipment) -> Equipment {
    Equipment {
        kind: match e.kind {
            schema::EquipmentKind::Tool => EquipmentKind::Tool,
            schema::EquipmentKind::Station => EquipmentKind::Station,
            schema::EquipmentKind::Weapon => EquipmentKind::Weapon,
            schema::EquipmentKind::Armour => EquipmentKind::Armour,
        },
        category: e.category.clone(),
        slot: e.slot.clone(),
        max_instances: e.max_instances,
        tiers: e
            .tiers
            .iter()
            .map(|t| EquipmentTier {
                level_req: t.level_req,
                craft: t.craft.as_ref().map(|c| Craft {
                    inputs: c.inputs.clone(),
                    gold: c.gold.unwrap_or(Gold::ZERO),
                    seconds: u64::from(c.seconds),
                }),
                stats: t.stats.clone(),
                queue_slots: t.queue_slots.unwrap_or(0),
            })
            .collect(),
        upgrade_table: e.upgrade_table.clone(),
        untradable: e.untradable,
    }
}

fn effect(e: &schema::Effect) -> Result<Effect, String> {
    Ok(match e {
        schema::Effect::StatMod {
            stat,
            op,
            value,
            duration_seconds,
            turns,
            target,
        } => {
            let stat = match ModifierStat::parse(stat) {
                Some(ms) => {
                    let t = match target {
                        Some(t) => Target::parse(t).ok_or_else(|| format!("bad target `{t}`"))?,
                        None => Target::Global,
                    };
                    StatRef::Modifier(ms, t)
                }
                None => StatRef::Combat(stat.clone()),
            };
            Effect::StatMod {
                stat,
                op: *op,
                value: *value,
                duration_seconds: duration_seconds.map(u64::from),
                turns: *turns,
            }
        }
        schema::Effect::Heal { amount } => Effect::Heal { amount: *amount },
        schema::Effect::DamageOverTime { per_turn, turns } => Effect::DamageOverTime {
            per_turn: *per_turn,
            turns: *turns,
        },
        schema::Effect::Shield { amount, turns } => Effect::Shield {
            amount: *amount,
            turns: *turns,
        },
        schema::Effect::Stun { turns } => Effect::Stun { turns: *turns },
        schema::Effect::RestoreEnergy { amount } => Effect::RestoreEnergy { amount: *amount },
    })
}

fn upgrade_table(t: &schema::UpgradeTable) -> Result<UpgradeTable, String> {
    let special = t
        .special
        .iter()
        .map(|(level, items)| {
            level
                .parse::<u32>()
                .map(|l| (l, items.clone()))
                .map_err(|_| format!("special level `{level}` is not a number"))
        })
        .collect::<Result<_, _>>()?;
    Ok(UpgradeTable {
        max_level: t.max_level,
        gold_base: t.cost.gold.base,
        gold_growth: t.cost.gold.growth,
        materials: t
            .cost
            .materials
            .iter()
            .map(|m| MaterialGrowth {
                item: m.item.clone(),
                base: m.base,
                growth: m.growth,
            })
            .collect(),
        stat_growth_pct_per_level: t.stat_growth_pct_per_level,
        special,
    })
}

/// A biome or difficulty unlock. A deprecated unlock quest is dropped: it can't be claimed
/// any more, so it counts as met (D31).
fn unlock(u: Option<&schema::Unlock>, live: &impl Fn(&domain::ContentKey) -> bool) -> Unlock {
    u.map_or_else(Unlock::default, |u| Unlock {
        level: u.level.clone(),
        quest: u.quest.clone().filter(|q| live(q)),
    })
}

fn quest(q: &schema::Quest, live: &impl Fn(&domain::ContentKey) -> bool) -> Quest {
    let keep = |v: &[domain::ContentKey]| v.iter().filter(|k| live(k)).cloned().collect();
    Quest {
        group: q.group.clone(),
        unlock: QuestUnlock {
            quests: keep(&q.unlock.quests),
            any_of: keep(&q.unlock.any_of),
            level: q.unlock.level.clone(),
        },
        objectives: q.objectives.iter().map(objective).collect(),
        count: q.count,
        rewards: Rewards {
            gold: q.rewards.gold.unwrap_or(Gold::ZERO),
            items: q.rewards.items.clone(),
            equipment: q.rewards.equipment.clone(),
            xp: q.rewards.xp.clone(),
        },
    }
}

fn objective(o: &schema::Objective) -> Objective {
    use schema::Objective as O;
    match o {
        O::DeliverItems { items } => Objective::DeliverItems {
            items: items.clone(),
        },
        O::ProduceItems { item, qty } => Objective::ProduceItems {
            item: item.clone(),
            qty: *qty,
        },
        O::CraftItems { item, qty } => Objective::CraftItems {
            item: item.clone(),
            qty: *qty,
        },
        O::DefeatMonsters { monster, qty } => Objective::DefeatMonsters {
            monster: monster.clone(),
            qty: *qty,
        },
        O::ReachLevel { category, level } => Objective::ReachLevel {
            category: category.clone(),
            level: *level,
        },
        O::PayGold { gold } => Objective::PayGold { gold: *gold },
        O::UpgradeEquipment { equipment, level } => Objective::UpgradeEquipment {
            equipment: equipment.clone(),
            level: *level,
        },
        O::ClearBiome {
            biome,
            difficulty,
            qty,
        } => Objective::ClearBiome {
            biome: biome.clone(),
            difficulty: difficulty.clone(),
            qty: *qty,
        },
        O::SellItems { item, qty } => Objective::SellItems {
            item: item.clone(),
            qty: *qty,
        },
        O::UseItems { item, qty } => Objective::UseItems {
            item: item.clone(),
            qty: *qty,
        },
    }
}

/// A full UTC TOML datetime as a Unix timestamp (sub-seconds dropped).
pub(crate) fn timestamp(dt: &toml::value::Datetime) -> Option<Timestamp> {
    let (y, mo, d, h, mi, s, _) = crate::validate::utc(dt)?;
    let days = days_from_civil(i64::from(y), i64::from(mo), i64::from(d));
    Some(Timestamp::from_unix(
        days * 86_400 + i64::from(h) * 3_600 + i64::from(mi) * 60 + i64::from(s),
    ))
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Option<i64> {
        timestamp(&s.parse().unwrap()).map(Timestamp::unix)
    }

    #[test]
    fn utc_timestamps() {
        assert_eq!(ts("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(ts("2000-03-01T00:00:00Z"), Some(951_868_800));
        assert_eq!(ts("2027-01-10T12:30:05Z"), Some(1_799_584_205));
        assert_eq!(ts("1969-12-31T23:59:59Z"), Some(-1));
        assert_eq!(ts("2027-01-10T00:00:00+01:00"), None);
        assert_eq!(ts("2027-01-10"), None);
    }
}
