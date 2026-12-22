//! Typed content schemas. These structs *are* the format documented in `docs/CONTENT.md`;
//! change both together. Every struct denies unknown fields so a typo is a load error.

use std::collections::BTreeMap;

use domain::{ContentKey, Gold};
use serde::Deserialize;

/// `item key → quantity`, e.g. `{ "mining.stone" = 10 }`.
pub type QtyMap = BTreeMap<ContentKey, u64>;
/// `category key → level`, e.g. `{ cooking = 2 }`.
pub type LevelReq = BTreeMap<ContentKey, u32>;
/// `stat name → value`, e.g. `{ attack = 8, speed = 1 }`.
pub type Stats = BTreeMap<String, f64>;

/// `Op` and `ModifierStat` are engine mechanics, defined once in `domain` (D25).
pub use domain::rules::{ModifierStat, Op};

// ---------------------------------------------------------------------------------------------
// config.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub offline_cap_hours: u32,
    pub equipment_slots: Vec<String>,
    /// Player and monster stat names (`GAME_DESIGN.md` §7). Extensible in content.
    pub stats: Vec<String>,
    pub energy: EnergyConfig,
    pub market: MarketConfig,
    pub combat: CombatConfig,
    pub friends: FriendsConfig,
    pub chat: ChatConfig,
    pub starting_kit: StartingKit,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnergyConfig {
    pub max: u32,
    pub regen_per_minute: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketConfig {
    pub fee_pct: u32,
    pub listing_hours: u32,
    pub quick_sell_mult: f64,
    pub max_unit_price: Gold,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CombatConfig {
    pub max_turns: u32,
    pub defence_factor: f64,
    /// `[lo, hi]`: attack is multiplied by a uniform roll in this range.
    pub damage_roll: [f64; 2],
    /// Category that gets fight XP; its level is the combat level (D26).
    pub category: ContentKey,
    pub player: PlayerCombat,
}

/// Player stats before equipment and buffs: `base + per_level × combat level`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerCombat {
    pub base: Stats,
    #[serde(default)]
    pub per_level: Stats,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FriendsConfig {
    pub max: u32,
    pub max_pending: u32,
}

/// Global chat (GAME_DESIGN §12, D10). The send rate limit is a server throttle (D32).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatConfig {
    /// Characters per message (the database column holds at most 300).
    pub max_len: u32,
    pub max_mutes: u32,
    /// Largest `limit` for `GET /chat/history`.
    pub history_page_max: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartingKit {
    pub gold: Gold,
    pub energy: u32,
    #[serde(default)]
    pub items: QtyMap,
    #[serde(default)]
    pub equipment: Vec<ContentKey>,
}

// ---------------------------------------------------------------------------------------------
// categories/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    /// Banner behind the category's screen (`assets/scenes/<key>.png`).
    pub scene: Option<ContentKey>,
    pub ambience: Option<Ambience>,
    pub level_curve: LevelCurve,
    #[serde(default)]
    pub deprecated: bool,
}

/// A generic moving effect drawn over a scene (display only; clients ignore unknown ones).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ambience {
    Embers,
    Leaves,
    Bubbles,
    Dust,
    Steam,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum LevelCurve {
    /// `xp[i]` = total XP needed for level `i + 1`; `xp[0]` must be 0.
    Table { xp: Vec<u64> },
    /// Level 2 needs `first` XP; each further level multiplies by `ratio`.
    Geometric {
        first: u64,
        ratio: f64,
        max_level: u32,
    },
}

impl LevelCurve {
    pub fn max_level(&self) -> u32 {
        match self {
            Self::Table { xp } => u32::try_from(xp.len()).unwrap_or(u32::MAX),
            Self::Geometric { max_level, .. } => *max_level,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// items/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    pub category: ContentKey,
    pub gold_value: Gold,
    #[serde(default)]
    pub xp: u64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub untradable: bool,
    #[serde(default)]
    pub deprecated: bool,
}

// ---------------------------------------------------------------------------------------------
// equipment/*.toml

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentKind {
    Tool,
    Station,
    Weapon,
    Armour,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Equipment {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    pub kind: EquipmentKind,
    /// Required, except for `core.*` equipment that belongs to no category.
    pub category: Option<ContentKey>,
    /// Weapons and armour only; one of `config.equipment_slots`.
    pub slot: Option<String>,
    #[serde(default = "one")]
    pub max_instances: u32,
    pub tiers: Vec<EquipmentTier>,
    pub upgrade_table: Option<ContentKey>,
    #[serde(default)]
    pub untradable: bool,
    #[serde(default)]
    pub deprecated: bool,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentTier {
    pub tier: u32,
    #[serde(default = "one")]
    pub level_req: u32,
    /// Absent when the tier can't be crafted (starting kit or quest reward only).
    pub craft: Option<Craft>,
    #[serde(default)]
    pub stats: Stats,
    /// Stations only: how many jobs the queue holds at this tier.
    pub queue_slots: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Craft {
    pub inputs: QtyMap,
    pub gold: Option<Gold>,
    pub seconds: u32,
}

// ---------------------------------------------------------------------------------------------
// producers/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Producer {
    pub equipment: ContentKey,
    pub tier: u32,
    pub tick_seconds: u32,
    /// Per output item.
    pub storage_cap: Option<u64>,
    pub outputs: Vec<ProducerOutput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProducerOutput {
    pub item: ContentKey,
    pub chance: f64,
    pub qty: u64,
    /// Consumed per successful roll; the output only rolls when the player has them.
    #[serde(default)]
    pub inputs: QtyMap,
}

// ---------------------------------------------------------------------------------------------
// recipes/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub key: ContentKey,
    pub station: ContentKey,
    #[serde(default = "one")]
    pub min_station_tier: u32,
    #[serde(default)]
    pub level_req: LevelReq,
    pub inputs: QtyMap,
    pub outputs: QtyMap,
    pub seconds: u32,
    #[serde(default)]
    pub deprecated: bool,
}

// ---------------------------------------------------------------------------------------------
// consumables/*.toml and the shared effect language

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consumable {
    pub item: ContentKey,
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// Timed stat change. Consumables use `duration_seconds`, combat powers use `turns`.
    /// `target` narrows a modifier stat (`category:mining`, …); absent = the player.
    StatMod {
        stat: String,
        op: Op,
        value: f64,
        duration_seconds: Option<u32>,
        turns: Option<u32>,
        target: Option<String>,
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

// ---------------------------------------------------------------------------------------------
// upgrades/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeTable {
    pub key: ContentKey,
    pub max_level: u32,
    pub cost: UpgradeCost,
    pub stat_growth_pct_per_level: f64,
    /// `level → extra items`, e.g. `{ 5 = { "quest.ancient_whetstone" = 1 } }`.
    #[serde(default)]
    pub special: BTreeMap<String, QtyMap>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpgradeCost {
    pub gold: GoldGrowth,
    #[serde(default)]
    pub materials: Vec<MaterialGrowth>,
}

/// Gold cost at level `n` (upgrading from `n - 1`) = `base × growth^(n - 1)`, rounded.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldGrowth {
    pub base: Gold,
    pub growth: f64,
}

/// Material cost at level `n`, same formula as [`GoldGrowth`].
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialGrowth {
    pub item: ContentKey,
    pub base: u64,
    pub growth: f64,
}

// ---------------------------------------------------------------------------------------------
// combat/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Monster {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    pub level: u32,
    pub stats: Stats,
    #[serde(default)]
    pub buffs: Vec<Buff>,
    #[serde(default)]
    pub powers: Vec<Power>,
    pub xp: u64,
    pub loot: ContentKey,
}

/// Always-on stat change.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Buff {
    pub stat: String,
    pub op: Op,
    pub value: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Power {
    pub trigger: Trigger,
    pub effect: Effect,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// `trigger = "on_start"`
    OnStart,
    /// `trigger = { every_n_turns = 3 }`
    EveryNTurns(u32),
    /// `trigger = { below_hp_pct = 30 }`
    BelowHpPct(u32),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Biome {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    /// Backdrop of the biome's screen and fights (`assets/scenes/<key>.png`).
    pub scene: Option<ContentKey>,
    pub ambience: Option<Ambience>,
    pub unlock: Option<Unlock>,
    pub difficulties: Vec<Difficulty>,
    pub monsters: Vec<WeightedMonster>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unlock {
    #[serde(default)]
    pub level: LevelReq,
    pub quest: Option<ContentKey>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Difficulty {
    pub key: ContentKey,
    pub energy: u32,
    pub stat_mult: f64,
    pub loot_mult: f64,
    pub xp_mult: f64,
    pub unlock: Option<Unlock>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedMonster {
    pub monster: ContentKey,
    pub weight: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootTable {
    pub key: ContentKey,
    pub gold: Option<GoldRange>,
    #[serde(default)]
    pub drops: Vec<Drop>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoldRange {
    pub min: Gold,
    pub max: Gold,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drop {
    pub item: ContentKey,
    pub chance: f64,
    /// Inclusive `[min, max]`.
    pub qty: [u64; 2],
}

// ---------------------------------------------------------------------------------------------
// quests/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub key: ContentKey,
    /// A `[[quest_group]]` key: where the app shows it.
    pub group: ContentKey,
    pub title: String,
    #[serde(default)]
    pub text: String,
    /// When it opens. Absent = open from the start. No accept step (D31).
    #[serde(default)]
    pub unlock: QuestUnlock,
    /// All must be met before the reward can be claimed.
    pub objectives: Vec<Objective>,
    #[serde(default)]
    pub count: CountMode,
    #[serde(default)]
    pub rewards: Rewards,
    #[serde(default)]
    pub deprecated: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestUnlock {
    /// All of these must be claimed.
    #[serde(default)]
    pub quests: Vec<ContentKey>,
    /// At least one of these must be claimed.
    #[serde(default)]
    pub any_of: Vec<ContentKey>,
    /// `category → level`.
    #[serde(default)]
    pub level: LevelReq,
}

/// `lifetime` (default): everything the player ever did counts. `since_unlock`: only what
/// happens after the quest opens.
pub use domain::rules::CountMode;

/// A display section of the quest tree (a tab or a tree root in the app).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestGroup {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Sort order in the app (lower first).
    #[serde(default)]
    pub order: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Objective {
    /// Items are taken when the reward is claimed.
    DeliverItems {
        items: QtyMap,
    },
    /// Counted from acceptance via events.
    ProduceItems {
        item: ContentKey,
        qty: u64,
    },
    /// An item from a recipe, or a piece of equipment.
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
    /// Win `qty` fights in a biome at a difficulty.
    ClearBiome {
        biome: ContentKey,
        difficulty: ContentKey,
        qty: u64,
    },
    /// Quick-sell to the game.
    SellItems {
        item: ContentKey,
        qty: u64,
    },
    /// Use a consumable (eat a meal, drink a potion).
    UseItems {
        item: ContentKey,
        qty: u64,
    },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rewards {
    pub gold: Option<Gold>,
    #[serde(default)]
    pub items: QtyMap,
    #[serde(default)]
    pub equipment: Vec<ContentKey>,
    #[serde(default)]
    pub xp: BTreeMap<ContentKey, u64>,
}

// ---------------------------------------------------------------------------------------------
// achievements/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Achievement {
    pub key: ContentKey,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub icon: Option<ContentKey>,
    /// D19: the XP goes to this category.
    pub category: ContentKey,
    pub stat: String,
    pub tiers: Vec<AchievementTier>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AchievementTier {
    pub at: u64,
    pub xp: u64,
}

// ---------------------------------------------------------------------------------------------
// modifiers/*.toml

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    pub key: ContentKey,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `global | category:<key> | equipment:<key> | item:<key> | biome:<key>`
    pub target: String,
    pub stat: ModifierStat,
    pub op: Op,
    pub value: f64,
    pub from: toml::value::Datetime,
    pub until: toml::value::Datetime,
}

// ---------------------------------------------------------------------------------------------
// One content file: the directory decides which sections it may contain.

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileDoc {
    pub category: Option<Category>,
    #[serde(default)]
    pub item: Vec<Item>,
    #[serde(default)]
    pub equipment: Vec<Equipment>,
    #[serde(default)]
    pub producer: Vec<Producer>,
    #[serde(default)]
    pub recipe: Vec<Recipe>,
    #[serde(default)]
    pub upgrade_table: Vec<UpgradeTable>,
    #[serde(default)]
    pub consumable: Vec<Consumable>,
    #[serde(default)]
    pub monster: Vec<Monster>,
    #[serde(default)]
    pub biome: Vec<Biome>,
    #[serde(default)]
    pub loot_table: Vec<LootTable>,
    #[serde(default)]
    pub quest: Vec<Quest>,
    #[serde(default)]
    pub quest_group: Vec<QuestGroup>,
    #[serde(default)]
    pub achievement: Vec<Achievement>,
    #[serde(default)]
    pub modifier: Vec<Modifier>,
}

impl FileDoc {
    /// Names of the sections present in this file.
    pub fn sections(&self) -> Vec<&'static str> {
        let mut s = Vec::new();
        let mut add = |present: bool, name: &'static str| {
            if present {
                s.push(name);
            }
        };
        add(self.category.is_some(), "category");
        add(!self.item.is_empty(), "item");
        add(!self.equipment.is_empty(), "equipment");
        add(!self.producer.is_empty(), "producer");
        add(!self.recipe.is_empty(), "recipe");
        add(!self.upgrade_table.is_empty(), "upgrade_table");
        add(!self.consumable.is_empty(), "consumable");
        add(!self.monster.is_empty(), "monster");
        add(!self.biome.is_empty(), "biome");
        add(!self.loot_table.is_empty(), "loot_table");
        add(!self.quest.is_empty(), "quest");
        add(!self.quest_group.is_empty(), "quest_group");
        add(!self.achievement.is_empty(), "achievement");
        add(!self.modifier.is_empty(), "modifier");
        s
    }
}
