//! `PlayerState`: everything the engine knows about one player. The `db` crate persists it;
//! the engine only ever changes it through `settle`, actions and subscribers.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::progression;
use crate::rng::derive_seed;
use crate::rules::{EquipmentKind, Op, Rules, StatRef};
use crate::types::{InstanceId, QtyMap, Quantity, Timestamp};
use crate::{ActionError, ContentKey, Gold};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    /// Parent of every per-instance seed (D29). Chosen once at registration.
    pub seed: u64,
    /// Next instance or job id.
    pub next_id: u64,
    pub gold: Gold,
    pub energy: u32,
    /// Passive regen accrues in whole minutes from here.
    pub energy_anchor: Timestamp,
    pub inventory: BTreeMap<ContentKey, Quantity>,
    /// Category → XP. Absent = 0.
    pub xp: BTreeMap<ContentKey, u64>,
    pub equipment: BTreeMap<InstanceId, Instance>,
    /// Slot → equipped weapon or armour.
    pub equipped: BTreeMap<String, InstanceId>,
    pub effects: Vec<ActiveEffect>,
    pub quests: QuestLog,
    /// Lifetime counters (GAME_DESIGN §9).
    pub stats: BTreeMap<String, u64>,
    /// Achievement → number of tiers reached.
    pub achievements: BTreeMap<ContentKey, u32>,
    pub rank: Rank,
    pub last_settled_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    pub key: ContentKey,
    pub tier: u32,
    pub upgrade_level: u32,
    /// Crafting finishes here; before that it can't be enabled, equipped or upgraded.
    pub ready_at: Timestamp,
    pub enabled: bool,
    /// Producer ticks roll with `(slot_seed, tick_index)`.
    pub slot_seed: u64,
    /// Set while enabled as a producer.
    pub clock: Option<ProducerClock>,
    /// Station jobs, head first.
    pub queue: Vec<Job>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProducerClock {
    pub next_tick_at: Timestamp,
    pub tick_index: u64,
}

/// A queued recipe. Inputs, outputs and unit time are a snapshot taken when queued
/// (ARCHITECTURE §8), so balance patches never change a running job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: InstanceId,
    pub recipe: ContentKey,
    /// Per unit.
    pub inputs: QtyMap,
    /// Per unit.
    pub outputs: QtyMap,
    pub unit_seconds: u64,
    pub count: u64,
    pub done: u64,
    /// Start of the unit in progress (meaningful for the head job only).
    pub unit_started_at: Timestamp,
}

/// A timed buff from a consumable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveEffect {
    pub source: ContentKey,
    /// Index of the effect in the consumable's list (re-using refreshes it, D27).
    pub index: u32,
    pub stat: StatRef,
    pub op: Op,
    pub value: f64,
    pub expires_at: Timestamp,
}

/// The quest tree as this player sees it (D31). Progress isn't stored: it is derived from
/// `stats`, so patched goals apply at once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestLog {
    /// Unlocked, not yet claimed.
    pub open: BTreeMap<ContentKey, OpenQuest>,
    pub claimed: BTreeSet<ContentKey>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuest {
    pub unlocked_at: Timestamp,
    /// `since_unlock` quests: stat value when it opened (or when a patched goal first showed up).
    pub baselines: BTreeMap<String, u64>,
    /// Goals were met at some point and `QuestReady` was sent (claiming re-checks them).
    pub ready: bool,
}

/// Leaderboard key (GAME_DESIGN §10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rank {
    pub total_level: u64,
    pub total_xp: u64,
    pub reached_at: Timestamp,
}

impl PlayerState {
    /// A new player from `config.starting_kit` (GAME_DESIGN §13). Starting tools are enabled.
    pub fn new(rules: &Rules, seed: u64, now: Timestamp) -> Result<Self, ActionError> {
        let kit = &rules.config.starting_kit;
        let mut s = Self {
            seed,
            next_id: 1,
            gold: kit.gold,
            energy: kit.energy.min(rules.config.energy_max),
            energy_anchor: now,
            inventory: BTreeMap::new(),
            xp: BTreeMap::new(),
            equipment: BTreeMap::new(),
            equipped: BTreeMap::new(),
            effects: Vec::new(),
            quests: QuestLog::default(),
            stats: BTreeMap::new(),
            achievements: BTreeMap::new(),
            rank: Rank::default(),
            last_settled_at: now,
        };
        for (k, q) in &kit.items {
            s.add_item(k, *q)?;
        }
        for k in &kit.equipment {
            let eq = rules.equipment.get(k).ok_or(ActionError::UnknownContent)?;
            let id = s.new_instance(k.clone(), 1, now);
            if eq.kind == EquipmentKind::Tool
                && let Some(p) = rules.producers.get(&(k.clone(), 1))
                && let Some(i) = s.equipment.get_mut(&id)
            {
                i.enabled = true;
                i.clock = Some(ProducerClock {
                    next_tick_at: now.plus(p.tick_seconds),
                    tick_index: 0,
                });
            }
        }
        crate::actions::quests::refresh(&mut s, rules, now);
        s.rank = Rank {
            total_level: progression::total_level(rules, &s.xp),
            total_xp: progression::total_xp(&s.xp),
            reached_at: now,
        };
        Ok(s)
    }

    /// A fresh id (instances and jobs share one counter).
    pub fn alloc_id(&mut self) -> InstanceId {
        let id = InstanceId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Adds an instance that becomes usable at `ready_at`.
    pub fn new_instance(&mut self, key: ContentKey, tier: u32, ready_at: Timestamp) -> InstanceId {
        let id = self.alloc_id();
        let slot_seed = derive_seed(self.seed, id.0);
        self.equipment.insert(
            id,
            Instance {
                key,
                tier,
                upgrade_level: 0,
                ready_at,
                enabled: false,
                slot_seed,
                clock: None,
                queue: Vec::new(),
            },
        );
        id
    }

    pub fn count_instances(&self, key: &ContentKey) -> usize {
        self.equipment.values().filter(|i| &i.key == key).count()
    }

    pub fn qty(&self, item: &ContentKey) -> u64 {
        self.inventory.get(item).map_or(0, |q| q.get())
    }

    pub fn add_item(&mut self, item: &ContentKey, n: u64) -> Result<(), ActionError> {
        if n == 0 {
            return Ok(());
        }
        let new = Quantity::new(self.qty(item))?.checked_add(n)?;
        self.inventory.insert(item.clone(), new);
        Ok(())
    }

    pub fn remove_item(&mut self, item: &ContentKey, n: u64) -> Result<(), ActionError> {
        if n == 0 {
            return Ok(());
        }
        let new = Quantity::new(self.qty(item))?.checked_sub(n)?;
        if new == Quantity::ZERO {
            self.inventory.remove(item);
        } else {
            self.inventory.insert(item.clone(), new);
        }
        Ok(())
    }

    /// `items × times`, or `Overflow`.
    pub fn scaled(items: &QtyMap, times: u64) -> Result<QtyMap, ActionError> {
        items
            .iter()
            .map(|(k, q)| {
                let n = q.checked_mul(times).ok_or(ActionError::Overflow)?;
                Ok((k.clone(), Quantity::new(n)?.get()))
            })
            .collect()
    }

    pub fn has_items(&self, items: &QtyMap) -> bool {
        items.iter().all(|(k, q)| self.qty(k) >= *q)
    }

    /// Removes all of `items` or nothing.
    pub fn take_items(&mut self, items: &QtyMap) -> Result<(), ActionError> {
        if !self.has_items(items) {
            return Err(ActionError::InsufficientItems);
        }
        for (k, q) in items {
            self.remove_item(k, *q)?;
        }
        Ok(())
    }

    /// Adds all of `items` or nothing.
    pub fn give_items(&mut self, items: &QtyMap) -> Result<(), ActionError> {
        for (k, q) in items {
            Quantity::new(self.qty(k))?.checked_add(*q)?;
        }
        for (k, q) in items {
            self.add_item(k, *q)?;
        }
        Ok(())
    }

    pub fn level(&self, rules: &Rules, category: &ContentKey) -> u32 {
        progression::level(rules, category, self.xp.get(category).copied().unwrap_or(0))
    }

    pub fn meets_levels(&self, rules: &Rules, req: &BTreeMap<ContentKey, u32>) -> bool {
        req.iter().all(|(c, l)| self.level(rules, c) >= *l)
    }

    /// Counts a lifetime stat (saturating) and returns the new value.
    pub fn bump_stat(&mut self, stat: &str, by: u64) -> u64 {
        let v = self.stats.entry(stat.to_owned()).or_default();
        *v = v.saturating_add(by);
        *v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules};

    #[test]
    fn new_player_gets_starting_kit() {
        let r = rules();
        let s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
        assert_eq!(s.gold.get(), 100);
        assert_eq!(s.qty(&k("ore")), 10);
        assert_eq!(s.energy, 20);
        assert_eq!(s.equipment.len(), 1);
        let hands = s.equipment.values().next().unwrap();
        assert!(hands.enabled && hands.clock.is_some());
        assert!(s.quests.open.contains_key(&k("q.one")));
        assert_eq!(s.rank.total_level, 3);
    }

    #[test]
    fn inventory_is_all_or_nothing() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
        let mut want = QtyMap::new();
        want.insert(k("ore"), 5);
        want.insert(k("bar"), 1);
        assert_eq!(s.take_items(&want), Err(ActionError::InsufficientItems));
        assert_eq!(s.qty(&k("ore")), 10);
        s.add_item(&k("bar"), 1).unwrap();
        s.take_items(&want).unwrap();
        assert_eq!(s.qty(&k("ore")), 5);
        assert!(!s.inventory.contains_key(&k("bar")));
        assert_eq!(
            s.remove_item(&k("bar"), 1),
            Err(ActionError::InsufficientItems)
        );
        s.add_item(&k("bar"), 0).unwrap();
        s.remove_item(&k("bar"), 0).unwrap();
        let mut huge = QtyMap::new();
        huge.insert(k("bar"), Quantity::MAX.get());
        huge.insert(k("ore"), Quantity::MAX.get());
        assert_eq!(s.give_items(&huge), Err(ActionError::Overflow));
        assert_eq!(s.qty(&k("bar")), 0);
        assert_eq!(PlayerState::scaled(&huge, 2), Err(ActionError::Overflow));
        assert_eq!(s.bump_stat("x", u64::MAX), u64::MAX);
        assert_eq!(s.bump_stat("x", 1), u64::MAX);
    }

    #[test]
    fn unknown_kit_equipment_fails() {
        let mut r = rules();
        r.config.starting_kit.equipment.push(k("nope"));
        assert_eq!(
            PlayerState::new(&r, 1, Timestamp::from_unix(0)),
            Err(ActionError::UnknownContent)
        );
    }
}
