//! `StateView`: what the app sees of a `PlayerState`. Seeds and the id counter are never
//! included: they would let a client predict producer and battle rolls.

use std::collections::BTreeMap;

use domain::{PlayerState, Rules, Timestamp};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

pub fn to_datetime(t: Timestamp) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(t.unix()).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

pub fn to_timestamp(t: OffsetDateTime) -> Timestamp {
    Timestamp::from_unix(t.unix_timestamp())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StateView {
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub server_time: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub settled_at: OffsetDateTime,
    pub gold: i64,
    pub energy: u32,
    pub energy_max: u32,
    /// Item key → quantity.
    pub inventory: BTreeMap<String, u64>,
    /// Every category, with XP and level.
    pub categories: BTreeMap<String, CategoryView>,
    pub instances: Vec<InstanceView>,
    /// Slot → instance id.
    pub equipped: BTreeMap<String, u64>,
    pub effects: Vec<EffectView>,
    pub quests: QuestsView,
    /// Achievement → tiers reached.
    pub achievements: BTreeMap<String, u32>,
    /// Lifetime counters (GAME_DESIGN §9).
    pub stats: BTreeMap<String, u64>,
    pub rank: RankView,
    /// Combat stats right now: base + combat level + equipped gear + active buffs (D44).
    pub combat_stats: BTreeMap<String, f64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CategoryView {
    pub xp: u64,
    pub level: u32,
    /// XP where the current level starts (D50: progress bars use these, never a curve).
    pub level_xp: u64,
    /// XP that reaches the next level; `null` at the category's max level.
    pub next_level_xp: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceView {
    pub id: u64,
    pub key: String,
    pub tier: u32,
    pub upgrade_level: u32,
    /// Usable from here (crafting finishes).
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub ready_at: OffsetDateTime,
    pub enabled: bool,
    /// Next producer roll, while enabled.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub next_tick_at: Option<OffsetDateTime>,
    /// Seconds from that roll to the one after, boosts included (D60), so the app can keep its
    /// countdown going between syncs. Left out while disabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_seconds: Option<u64>,
    /// Items a producer uses up per minute while it works, boosts included; also sent while it
    /// is off (D44, D67). Left out for equipment that uses nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uses_per_minute: Option<BTreeMap<String, f64>>,
    /// Items a producer makes per minute on average, on the same terms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub makes_per_minute: Option<BTreeMap<String, f64>>,
    /// Station jobs, head first.
    pub queue: Vec<JobView>,
    /// Combat stats this piece gives when worn, its upgrades included (D44). Left out for
    /// equipment without stats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<BTreeMap<String, f64>>,
    /// Cost of the next upgrade level; absent at the maximum level or when the equipment has
    /// no upgrade table (D44). Left out rather than `null`, as the spec says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_upgrade: Option<UpgradeCostView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UpgradeCostView {
    /// The level the upgrade reaches.
    pub level: u32,
    pub gold: i64,
    pub items: BTreeMap<String, u64>,
    /// The stats the piece gives after the upgrade. Left out for equipment without stats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<BTreeMap<String, f64>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct JobView {
    pub id: u64,
    pub recipe: String,
    pub count: u64,
    pub done: u64,
    pub unit_seconds: u64,
    /// Start of the unit in progress (head job only).
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub unit_started_at: OffsetDateTime,
    /// Per unit (snapshot taken when queued).
    pub inputs: BTreeMap<String, u64>,
    pub outputs: BTreeMap<String, u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EffectView {
    pub source: String,
    /// The stat it changes, as in content.
    #[schema(value_type = Object)]
    pub stat: serde_json::Value,
    /// `add` or `mul`.
    #[schema(value_type = String)]
    pub op: serde_json::Value,
    pub value: f64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QuestsView {
    pub open: Vec<OpenQuestView>,
    pub claimed: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OpenQuestView {
    pub key: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub unlocked_at: OffsetDateTime,
    /// Every goal is met: the reward can be claimed.
    pub ready: bool,
    /// Per objective, in content order.
    pub goals: Vec<GoalView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GoalView {
    pub current: u64,
    pub target: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RankView {
    pub total_level: u64,
    pub total_xp: u64,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub reached_at: OffsetDateTime,
}

fn keys<V: Copy>(m: &BTreeMap<domain::ContentKey, V>) -> BTreeMap<String, V> {
    m.iter().map(|(k, v)| (k.as_str().to_owned(), *v)).collect()
}

fn per_minute(m: BTreeMap<domain::ContentKey, f64>) -> Option<BTreeMap<String, f64>> {
    (!m.is_empty()).then(|| {
        m.into_iter()
            .map(|(k, v)| (k.as_str().to_owned(), v))
            .collect()
    })
}

impl StateView {
    #[allow(clippy::too_many_lines)] // one flat mapping, clearer in one place
    pub fn new(s: &PlayerState, rules: &Rules, now: OffsetDateTime) -> Self {
        let categories = rules
            .categories
            .iter()
            .map(|(c, def)| {
                let xp = s.xp.get(c).copied().unwrap_or(0);
                let (level_xp, next_level_xp) =
                    domain::progression::level_bounds(&def.level_curve, xp);
                (
                    c.as_str().to_owned(),
                    CategoryView {
                        xp,
                        level: s.level(rules, c),
                        level_xp,
                        next_level_xp,
                    },
                )
            })
            .collect();
        let instances = s
            .equipment
            .iter()
            .map(|(id, i)| {
                let rates =
                    domain::settle::rates(rules, &s.effects, &i.key, i.tier, s.last_settled_at);
                InstanceView {
                    id: id.0,
                    key: i.key.as_str().to_owned(),
                    tier: i.tier,
                    upgrade_level: i.upgrade_level,
                    ready_at: to_datetime(i.ready_at),
                    enabled: i.enabled,
                    next_tick_at: i
                        .clock
                        .filter(|_| i.enabled)
                        .map(|c| to_datetime(c.next_tick_at)),
                    tick_seconds: i.clock.filter(|_| i.enabled).and_then(|c| {
                        domain::settle::roll_seconds(
                            rules,
                            &s.effects,
                            &i.key,
                            i.tier,
                            c.next_tick_at,
                        )
                    }),
                    uses_per_minute: per_minute(rates.uses),
                    makes_per_minute: per_minute(rates.makes),
                    queue: i
                        .queue
                        .iter()
                        .map(|j| JobView {
                            id: j.id.0,
                            recipe: j.recipe.as_str().to_owned(),
                            count: j.count,
                            done: j.done,
                            unit_seconds: j.unit_seconds,
                            unit_started_at: to_datetime(j.unit_started_at),
                            inputs: keys(&j.inputs),
                            outputs: keys(&j.outputs),
                        })
                        .collect(),
                    stats: gear_stats(rules, &i.key, i.tier, i.upgrade_level),
                    next_upgrade: next_upgrade(rules, &i.key, i.tier, i.upgrade_level),
                }
            })
            .collect();
        let effects = s
            .effects
            .iter()
            .map(|e| EffectView {
                source: e.source.as_str().to_owned(),
                stat: serde_json::to_value(&e.stat).unwrap_or_default(),
                op: serde_json::to_value(e.op).unwrap_or_default(),
                value: e.value,
                expires_at: to_datetime(e.expires_at),
            })
            .collect();
        let open = s
            .quests
            .open
            .iter()
            .map(|(k, q)| OpenQuestView {
                key: k.as_str().to_owned(),
                unlocked_at: to_datetime(q.unlocked_at),
                ready: domain::actions::quests::goals_met(s, rules, k),
                goals: domain::actions::quests::progress(s, rules, k)
                    .into_iter()
                    .map(|(current, target)| GoalView { current, target })
                    .collect(),
            })
            .collect();
        Self {
            server_time: now,
            settled_at: to_datetime(s.last_settled_at),
            gold: s.gold.get(),
            energy: s.energy,
            energy_max: rules.config.energy_max,
            inventory: s
                .inventory
                .iter()
                .map(|(k, q)| (k.as_str().to_owned(), q.get()))
                .collect(),
            categories,
            instances,
            equipped: s
                .equipped
                .iter()
                .map(|(slot, id)| (slot.clone(), id.0))
                .collect(),
            effects,
            quests: QuestsView {
                open,
                claimed: s
                    .quests
                    .claimed
                    .iter()
                    .map(|k| k.as_str().to_owned())
                    .collect(),
            },
            achievements: keys(&s.achievements),
            stats: s.stats.clone(),
            rank: RankView {
                total_level: s.rank.total_level,
                total_xp: s.rank.total_xp,
                reached_at: to_datetime(s.rank.reached_at),
            },
            combat_stats: domain::combat::player_stats(s, rules, to_timestamp(now)),
        }
    }
}

fn gear_stats(
    rules: &Rules,
    key: &domain::ContentKey,
    tier: u32,
    level: u32,
) -> Option<BTreeMap<String, f64>> {
    let stats = domain::combat::gear_stats(rules, key, tier, level);
    (!stats.is_empty()).then_some(stats)
}

fn next_upgrade(
    rules: &Rules,
    key: &domain::ContentKey,
    tier: u32,
    level: u32,
) -> Option<UpgradeCostView> {
    let table = rules
        .equipment
        .get(key)?
        .upgrade_table
        .as_ref()
        .and_then(|t| rules.upgrade_tables.get(t))?;
    let next = level.checked_add(1).filter(|n| *n <= table.max_level)?;
    let (gold, items) = domain::actions::equipment::upgrade_cost(table, next).ok()?;
    Some(UpgradeCostView {
        level: next,
        gold: gold.get(),
        items: keys(&items),
        stats: gear_stats(rules, key, tier, next),
    })
}
