//! Engine-shaped game rules (D25). `content` builds a [`Rules`] from validated TOML; the engine
//! only reads it. Lookups return `None` instead of panicking, and actions turn that into
//! [`ActionError::UnknownContent`](crate::ActionError::UnknownContent).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::types::{QtyMap, Stats, Timestamp};
use crate::{ContentKey, Gold};

/// `category key → level`.
pub type LevelReq = BTreeMap<ContentKey, u32>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Add,
    Mul,
}

/// Stats that modifiers and potion effects can change. These are mechanics, so they live in
/// code; player and monster stats are content (`config.stats`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModifierStat {
    ProductionChance,
    TickSpeed,
    CraftSpeed,
    XpGain,
    LootMult,
    EnergyCost,
}

impl ModifierStat {
    pub const ALL: [(&'static str, ModifierStat); 6] = [
        ("production_chance", Self::ProductionChance),
        ("tick_speed", Self::TickSpeed),
        ("craft_speed", Self::CraftSpeed),
        ("xp_gain", Self::XpGain),
        ("loot_mult", Self::LootMult),
        ("energy_cost", Self::EnergyCost),
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == s).map(|(_, v)| *v)
    }
}

/// What a modifier applies to: `global | category:<key> | equipment:<key> | item:<key> |
/// biome:<key>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Global,
    Category(ContentKey),
    Equipment(ContentKey),
    Item(ContentKey),
    Biome(ContentKey),
}

impl Target {
    pub fn parse(s: &str) -> Option<Self> {
        if s == "global" {
            return Some(Self::Global);
        }
        let (kind, key) = s.split_once(':')?;
        let key = ContentKey::new(key).ok()?;
        Some(match kind {
            "category" => Self::Category(key),
            "equipment" => Self::Equipment(key),
            "item" => Self::Item(key),
            "biome" => Self::Biome(key),
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rules {
    pub config: Config,
    pub categories: BTreeMap<ContentKey, Category>,
    pub items: BTreeMap<ContentKey, Item>,
    pub equipment: BTreeMap<ContentKey, Equipment>,
    /// Keyed by `(equipment, tier)`.
    pub producers: BTreeMap<(ContentKey, u32), Producer>,
    pub recipes: BTreeMap<ContentKey, Recipe>,
    /// Keyed by the consumable item.
    pub consumables: BTreeMap<ContentKey, Vec<Effect>>,
    pub upgrade_tables: BTreeMap<ContentKey, UpgradeTable>,
    pub monsters: BTreeMap<ContentKey, Monster>,
    pub biomes: BTreeMap<ContentKey, Biome>,
    pub loot_tables: BTreeMap<ContentKey, LootTable>,
    pub quests: BTreeMap<ContentKey, Quest>,
    pub achievements: BTreeMap<ContentKey, Achievement>,
    pub modifiers: Vec<Modifier>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub offline_cap_secs: u64,
    pub energy_max: u32,
    pub energy_regen_per_minute: u32,
    pub quick_sell_mult: f64,
    pub market: MarketConfig,
    pub combat: CombatConfig,
    pub starting_kit: StartingKit,
}

/// Player market (GAME_DESIGN §11).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MarketConfig {
    /// Taken from the seller's proceeds (a gold sink).
    pub fee_pct: u32,
    /// Listings expire this long after they are created.
    pub listing_secs: u64,
    /// Highest unit price a listing may ask.
    pub max_unit_price: Gold,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CombatConfig {
    pub max_turns: u32,
    pub defence_factor: f64,
    /// Attack is multiplied by a uniform roll in `[lo, hi)`.
    pub damage_roll: (f64, f64),
    /// Category that gets fight XP and whose level is the "combat level" (D26).
    pub category: ContentKey,
    pub base: Stats,
    pub per_level: Stats,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StartingKit {
    pub gold: Gold,
    pub energy: u32,
    pub items: QtyMap,
    pub equipment: Vec<ContentKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub level_curve: LevelCurve,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LevelCurve {
    /// `xp[i]` = total XP needed for level `i + 1`; `xp[0]` is 0.
    Table(Vec<u64>),
    /// Level 2 needs `first` XP; each further level multiplies by `ratio`.
    Geometric {
        first: u64,
        ratio: f64,
        max_level: u32,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Item {
    pub category: ContentKey,
    pub gold_value: Gold,
    pub xp: u64,
    pub tags: BTreeSet<String>,
    pub untradable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentKind {
    Tool,
    Station,
    Weapon,
    Armour,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Equipment {
    pub kind: EquipmentKind,
    pub category: Option<ContentKey>,
    pub slot: Option<String>,
    pub max_instances: u32,
    /// Index `t - 1` is tier `t`.
    pub tiers: Vec<EquipmentTier>,
    pub upgrade_table: Option<ContentKey>,
    pub untradable: bool,
}

impl Equipment {
    pub fn tier(&self, tier: u32) -> Option<&EquipmentTier> {
        let i = usize::try_from(tier.checked_sub(1)?).ok()?;
        self.tiers.get(i)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EquipmentTier {
    pub level_req: u32,
    pub craft: Option<Craft>,
    pub stats: Stats,
    /// Stations: jobs the queue holds at this tier.
    pub queue_slots: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Craft {
    pub inputs: QtyMap,
    pub gold: Gold,
    pub seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Producer {
    pub tick_seconds: u64,
    pub storage_cap: Option<u64>,
    /// What every roll uses up, whatever it finds.
    pub inputs: QtyMap,
    pub outputs: Vec<ProducerOutput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProducerOutput {
    pub item: ContentKey,
    pub chance: f64,
    pub qty: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipe {
    pub station: ContentKey,
    pub min_station_tier: u32,
    pub level_req: LevelReq,
    pub inputs: QtyMap,
    pub outputs: QtyMap,
    pub seconds: u64,
}

/// The shared effect language (ARCHITECTURE §4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Effect {
    StatMod {
        stat: StatRef,
        op: Op,
        value: f64,
        /// Consumables: how long the buff lasts.
        duration_seconds: Option<u64>,
        /// Combat powers: how many turns it lasts.
        turns: Option<u32>,
    },
    Heal {
        amount: u32,
    },
    DamageOverTime {
        per_turn: u32,
        turns: u32,
    },
    Shield {
        amount: u32,
        turns: Option<u32>,
    },
    Stun {
        turns: u32,
    },
    RestoreEnergy {
        amount: u32,
    },
}

/// A stat an effect changes: a combat stat (`config.stats`) or a modifier stat with its target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatRef {
    Combat(String),
    Modifier(ModifierStat, Target),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpgradeTable {
    pub max_level: u32,
    pub gold_base: Gold,
    pub gold_growth: f64,
    pub materials: Vec<MaterialGrowth>,
    pub stat_growth_pct_per_level: f64,
    /// `level → extra items`.
    pub special: BTreeMap<u32, QtyMap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialGrowth {
    pub item: ContentKey,
    pub base: u64,
    pub growth: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Monster {
    pub level: u32,
    pub stats: Stats,
    pub buffs: Vec<Buff>,
    pub powers: Vec<Power>,
    pub xp: u64,
    pub loot: ContentKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Buff {
    pub stat: String,
    pub op: Op,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Power {
    pub trigger: Trigger,
    pub effect: Effect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    OnStart,
    EveryNTurns(u32),
    BelowHpPct(u32),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Unlock {
    pub level: LevelReq,
    pub quest: Option<ContentKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Biome {
    pub unlock: Unlock,
    pub difficulties: Vec<Difficulty>,
    /// `(monster, weight)`.
    pub monsters: Vec<(ContentKey, u32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Difficulty {
    pub key: ContentKey,
    pub energy: u32,
    pub stat_mult: f64,
    pub loot_mult: f64,
    pub xp_mult: f64,
    pub unlock: Unlock,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LootTable {
    /// Inclusive range.
    pub gold: Option<(Gold, Gold)>,
    pub drops: Vec<Drop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Drop {
    pub item: ContentKey,
    pub chance: f64,
    pub min: u64,
    pub max: u64,
}

/// A node of the quest tree (GAME_DESIGN §8, D31). No accept step: it opens when `unlock`
/// is met, its goals are tracked from lifetime stats, and the player claims the rewards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quest {
    /// Display section (`[[quest_group]]`); the engine doesn't use it.
    pub group: ContentKey,
    pub unlock: QuestUnlock,
    /// All must be met. Never empty in validated content.
    pub objectives: Vec<Objective>,
    pub count: CountMode,
    pub rewards: Rewards,
}

/// When a quest opens. Empty = open from the start.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuestUnlock {
    /// All of these must be claimed.
    pub quests: Vec<ContentKey>,
    /// At least one of these must be claimed (ignored when empty).
    pub any_of: Vec<ContentKey>,
    pub level: LevelReq,
}

/// Which stat values count toward a quest's counted goals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CountMode {
    /// Everything the player ever did counts (can complete as soon as it opens).
    #[default]
    Lifetime,
    /// Only what happens after the quest opens.
    SinceUnlock,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Objective {
    DeliverItems {
        items: QtyMap,
    },
    ProduceItems {
        item: ContentKey,
        qty: u64,
    },
    CraftItems {
        item: ContentKey,
        qty: u64,
    },
    DefeatMonsters {
        monster: ContentKey,
        qty: u64,
    },
    ReachLevel {
        category: ContentKey,
        level: u32,
    },
    PayGold {
        gold: Gold,
    },
    UpgradeEquipment {
        equipment: ContentKey,
        level: u32,
    },
    ClearBiome {
        biome: ContentKey,
        difficulty: ContentKey,
        qty: u64,
    },
    SellItems {
        item: ContentKey,
        qty: u64,
    },
    UseItems {
        item: ContentKey,
        qty: u64,
    },
}

impl Objective {
    /// The lifetime stat (GAME_DESIGN §9) a counted objective reads; `None` for state-checked
    /// ones. The `stats` subscriber keeps every one of these.
    pub fn stat(&self) -> Option<String> {
        Some(match self {
            Self::ProduceItems { item, .. } => format!("produced:{item}"),
            Self::CraftItems { item, .. } => format!("crafted:{item}"),
            Self::DefeatMonsters { monster, .. } => format!("defeated:{monster}"),
            Self::ClearBiome {
                biome, difficulty, ..
            } => format!("cleared:{biome}:{difficulty}"),
            Self::SellItems { item, .. } => format!("sold:{item}"),
            Self::UseItems { item, .. } => format!("used:{item}"),
            Self::DeliverItems { .. }
            | Self::ReachLevel { .. }
            | Self::PayGold { .. }
            | Self::UpgradeEquipment { .. } => return None,
        })
    }

    /// Target count for stat-counted objectives; `None` for state-checked ones.
    pub fn counted_target(&self) -> Option<u64> {
        match self {
            Self::ProduceItems { qty, .. }
            | Self::CraftItems { qty, .. }
            | Self::DefeatMonsters { qty, .. }
            | Self::ClearBiome { qty, .. }
            | Self::SellItems { qty, .. }
            | Self::UseItems { qty, .. } => Some(*qty),
            Self::DeliverItems { .. }
            | Self::ReachLevel { .. }
            | Self::PayGold { .. }
            | Self::UpgradeEquipment { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rewards {
    pub gold: Gold,
    pub items: QtyMap,
    pub equipment: Vec<ContentKey>,
    pub xp: BTreeMap<ContentKey, u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Achievement {
    /// D19: the XP goes to this category.
    pub category: ContentKey,
    /// A lifetime stat name (GAME_DESIGN §9), e.g. `produced_tag:ore`.
    pub stat: String,
    /// `(at, xp)`, strictly increasing.
    pub tiers: Vec<(u64, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Modifier {
    pub key: ContentKey,
    pub target: Target,
    pub stat: ModifierStat,
    pub op: Op,
    pub value: f64,
    /// Active for `from <= t < until`.
    pub from: Timestamp,
    pub until: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_targets_and_stats() {
        assert_eq!(Target::parse("global"), Some(Target::Global));
        let k = ContentKey::new("mining").unwrap();
        assert_eq!(
            Target::parse("category:mining"),
            Some(Target::Category(k.clone()))
        );
        assert_eq!(
            Target::parse("equipment:mining"),
            Some(Target::Equipment(k.clone()))
        );
        assert_eq!(Target::parse("item:mining"), Some(Target::Item(k.clone())));
        assert_eq!(Target::parse("biome:mining"), Some(Target::Biome(k)));
        assert_eq!(Target::parse("planet:x"), None);
        assert_eq!(Target::parse("category:Bad"), None);
        assert_eq!(Target::parse("nope"), None);
        assert_eq!(ModifierStat::parse("xp_gain"), Some(ModifierStat::XpGain));
        assert_eq!(ModifierStat::parse("luck"), None);
        assert_eq!(ContentKey::default().as_str(), "unset");
    }

    #[test]
    fn tier_lookup() {
        let e = Equipment {
            kind: EquipmentKind::Tool,
            category: None,
            slot: None,
            max_instances: 1,
            tiers: vec![EquipmentTier::default()],
            upgrade_table: None,
            untradable: false,
        };
        assert!(e.tier(1).is_some());
        assert!(e.tier(0).is_none());
        assert!(e.tier(2).is_none());
    }
}
