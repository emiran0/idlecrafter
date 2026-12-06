//! Equipment: craft (new instance or tier-up), enable/disable producers, equip, upgrade
//! (GAME_DESIGN §3, §5; D27).

use crate::events::{Event, Sink};
use crate::num;
use crate::rules::{EquipmentKind, Rules, UpgradeTable};
use crate::state::{PlayerState, ProducerClock};
use crate::types::{InstanceId, QtyMap, Timestamp};
use crate::{ActionError, ContentKey, Gold};

/// Crafts tier `tier` of `key`. Tier 1 makes a new instance (up to `max_instances`); a higher
/// tier upgrades `instance`, which must be the same equipment at `tier - 1`. The result is
/// ready after `craft.seconds`.
pub fn craft(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    key: &ContentKey,
    tier: u32,
    instance: Option<InstanceId>,
) -> Result<Vec<Event>, ActionError> {
    let eq = rules
        .equipment
        .get(key)
        .ok_or(ActionError::UnknownContent)?;
    let t = eq.tier(tier).ok_or(ActionError::UnknownContent)?;
    let craft = t.craft.as_ref().ok_or(ActionError::NotCraftable)?;
    if let Some(cat) = &eq.category
        && s.level(rules, cat) < t.level_req
    {
        return Err(ActionError::LevelTooLow);
    }
    if tier == 1 {
        if s.count_instances(key) >= usize::try_from(eq.max_instances).unwrap_or(usize::MAX) {
            return Err(ActionError::MaxInstances);
        }
    } else {
        let inst = instance
            .and_then(|id| s.equipment.get(&id))
            .ok_or(ActionError::NotFound)?;
        if &inst.key != key || inst.tier + 1 != tier {
            return Err(ActionError::WrongTier);
        }
        if inst.ready_at > now {
            return Err(ActionError::NotReady);
        }
    }
    let gold = s.gold.checked_sub(craft.gold)?;
    s.take_items(&craft.inputs)?;
    s.gold = gold;

    let ready_at = now.plus(craft.seconds);
    let id = if tier == 1 {
        s.new_instance(key.clone(), 1, ready_at)
    } else {
        let id = instance.ok_or(ActionError::NotFound)?;
        let tick = rules
            .producers
            .get(&(key.clone(), tier))
            .map(|p| p.tick_seconds);
        let inst = s.equipment.get_mut(&id).ok_or(ActionError::NotFound)?;
        inst.tier = tier;
        inst.ready_at = ready_at;
        if inst.enabled
            && inst.clock.is_none()
            && let Some(tick) = tick
        {
            inst.clock = Some(ProducerClock {
                next_tick_at: ready_at.plus(tick),
                tick_index: 0,
            });
        }
        id
    };

    let mut ev = Vec::new();
    if !craft.inputs.is_empty() {
        ev.push(Event::ItemsConsumed {
            sink: Sink::EquipmentCraft,
            items: craft.inputs.clone(),
        });
    }
    if craft.gold > Gold::ZERO {
        ev.push(Event::GoldSpent {
            sink: Sink::EquipmentCraft,
            amount: craft.gold,
        });
    }
    ev.push(if tier == 1 {
        Event::EquipmentCrafted {
            instance: id,
            equipment: key.clone(),
            tier,
        }
    } else {
        Event::EquipmentTierUp {
            instance: id,
            equipment: key.clone(),
            tier,
        }
    });
    Ok(ev)
}

/// Turns a tool's production on or off. Re-enabling never ticks earlier than the clock
/// already allowed, so toggling can't buy extra rolls.
pub fn set_enabled(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    id: InstanceId,
    enabled: bool,
) -> Result<Vec<Event>, ActionError> {
    let inst = s.equipment.get_mut(&id).ok_or(ActionError::NotFound)?;
    let eq = rules
        .equipment
        .get(&inst.key)
        .ok_or(ActionError::UnknownContent)?;
    if eq.kind != EquipmentKind::Tool {
        return Err(ActionError::WrongKind);
    }
    if inst.enabled == enabled {
        return Ok(Vec::new());
    }
    if enabled {
        if inst.ready_at > now {
            return Err(ActionError::NotReady);
        }
        let producer = rules
            .producers
            .get(&(inst.key.clone(), inst.tier))
            .ok_or(ActionError::WrongTier)?;
        // First roll one base tick after enabling (GAME_DESIGN §3), and never earlier than
        // the kept clock allowed.
        let first = now.plus(producer.tick_seconds);
        let (next, index) = inst
            .clock
            .map_or((first, 0), |c| (c.next_tick_at.max(first), c.tick_index));
        inst.clock = Some(ProducerClock {
            next_tick_at: next,
            tick_index: index,
        });
    }
    inst.enabled = enabled;
    Ok(vec![Event::EquipmentEnabled {
        instance: id,
        enabled,
    }])
}

/// Wears a weapon or armour piece in its slot, replacing what was there.
pub fn equip(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    id: InstanceId,
) -> Result<Vec<Event>, ActionError> {
    let inst = s.equipment.get(&id).ok_or(ActionError::NotFound)?;
    let eq = rules
        .equipment
        .get(&inst.key)
        .ok_or(ActionError::UnknownContent)?;
    if !matches!(eq.kind, EquipmentKind::Weapon | EquipmentKind::Armour) {
        return Err(ActionError::WrongKind);
    }
    let slot = eq.slot.clone().ok_or(ActionError::WrongKind)?;
    if inst.ready_at > now {
        return Err(ActionError::NotReady);
    }
    let mut ev = Vec::new();
    if let Some(old) = s.equipped.insert(slot.clone(), id)
        && old != id
    {
        ev.push(Event::EquipmentUnequipped {
            instance: old,
            slot: slot.clone(),
        });
    }
    ev.push(Event::EquipmentEquipped { instance: id, slot });
    Ok(ev)
}

pub fn unequip(s: &mut PlayerState, slot: &str) -> Result<Vec<Event>, ActionError> {
    let id = s.equipped.remove(slot).ok_or(ActionError::NotFound)?;
    Ok(vec![Event::EquipmentUnequipped {
        instance: id,
        slot: slot.to_owned(),
    }])
}

/// Cost of upgrading to `level` (from `level - 1`): `round(base × growth^(level-1))` gold and
/// materials, plus `special[level]` (CONTENT §3).
pub fn upgrade_cost(table: &UpgradeTable, level: u32) -> Result<(Gold, QtyMap), ActionError> {
    let exp = i32::try_from(level.saturating_sub(1)).map_err(|_| ActionError::Overflow)?;
    let grow = |base: u64, growth: f64| num::round_u64(num::f(base) * growth.powi(exp));
    let gold_n = grow(
        u64::try_from(table.gold_base.get()).map_err(|_| ActionError::Overflow)?,
        table.gold_growth,
    );
    let gold = Gold::new(i64::try_from(gold_n).map_err(|_| ActionError::Overflow)?)?;
    let mut items = QtyMap::new();
    for m in &table.materials {
        let q = grow(m.base, m.growth);
        if q > 0 {
            let e = items.entry(m.item.clone()).or_default();
            *e = e.checked_add(q).ok_or(ActionError::Overflow)?;
        }
    }
    if let Some(extra) = table.special.get(&level) {
        for (k, q) in extra {
            let e = items.entry(k.clone()).or_default();
            *e = e.checked_add(*q).ok_or(ActionError::Overflow)?;
        }
    }
    Ok((gold, items))
}

pub fn upgrade(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    id: InstanceId,
) -> Result<Vec<Event>, ActionError> {
    let inst = s.equipment.get(&id).ok_or(ActionError::NotFound)?;
    let eq = rules
        .equipment
        .get(&inst.key)
        .ok_or(ActionError::UnknownContent)?;
    let table = eq
        .upgrade_table
        .as_ref()
        .and_then(|t| rules.upgrade_tables.get(t))
        .ok_or(ActionError::WrongKind)?;
    if inst.ready_at > now {
        return Err(ActionError::NotReady);
    }
    let level = inst.upgrade_level + 1;
    if level > table.max_level {
        return Err(ActionError::MaxLevel);
    }
    let key = inst.key.clone();
    let (gold, items) = upgrade_cost(table, level)?;
    let left = s.gold.checked_sub(gold)?;
    s.take_items(&items)?;
    s.gold = left;
    if let Some(i) = s.equipment.get_mut(&id) {
        i.upgrade_level = level;
    }
    let mut ev = Vec::new();
    if !items.is_empty() {
        ev.push(Event::ItemsConsumed {
            sink: Sink::Upgrade,
            items,
        });
    }
    if gold > Gold::ZERO {
        ev.push(Event::GoldSpent {
            sink: Sink::Upgrade,
            amount: gold,
        });
    }
    ev.push(Event::EquipmentUpgraded {
        instance: id,
        equipment: key,
        level,
    });
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{g, k, qty, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    fn player() -> (Rules, PlayerState) {
        let r = rules();
        let s = PlayerState::new(&r, 1, ts(0)).unwrap();
        (r, s)
    }

    #[test]
    fn craft_new_and_tier_up() {
        let (r, mut s) = player();
        let ev = craft(&mut s, &r, ts(0), &k("pick"), 1, None).unwrap();
        assert_eq!(s.qty(&k("ore")), 5);
        let id = match ev.last() {
            Some(Event::EquipmentCrafted { instance, .. }) => *instance,
            other => panic!("{other:?}"),
        };
        assert_eq!(s.equipment[&id].ready_at, ts(10));
        assert_eq!(
            set_enabled(&mut s, &r, ts(5), id, true),
            Err(ActionError::NotReady)
        );
        set_enabled(&mut s, &r, ts(10), id, true).unwrap();
        // Tier 2 needs mining level 2.
        s.add_item(&k("bar"), 2).unwrap();
        assert_eq!(
            craft(&mut s, &r, ts(10), &k("pick"), 2, Some(id)),
            Err(ActionError::LevelTooLow)
        );
        s.xp.insert(k("mining"), 10);
        assert_eq!(
            craft(&mut s, &r, ts(10), &k("pick"), 2, None),
            Err(ActionError::NotFound)
        );
        let ev = craft(&mut s, &r, ts(10), &k("pick"), 2, Some(id)).unwrap();
        assert!(ev.contains(&Event::GoldSpent {
            sink: Sink::EquipmentCraft,
            amount: g(20)
        }));
        assert!(ev.contains(&Event::EquipmentTierUp {
            instance: id,
            equipment: k("pick"),
            tier: 2
        }));
        assert_eq!((s.equipment[&id].tier, s.gold.get()), (2, 80));
        assert_eq!(
            craft(&mut s, &r, ts(10), &k("pick"), 2, Some(id)),
            Err(ActionError::WrongTier)
        );
    }

    #[test]
    fn craft_refusals() {
        let (r, mut s) = player();
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("nope"), 1, None),
            Err(ActionError::UnknownContent)
        );
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("pick"), 9, None),
            Err(ActionError::UnknownContent)
        );
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("helm"), 1, None),
            Err(ActionError::NotCraftable)
        );
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("hands"), 1, None),
            Err(ActionError::NotCraftable)
        );
        s.add_item(&k("ore"), 100).unwrap();
        craft(&mut s, &r, ts(0), &k("pick"), 1, None).unwrap();
        let first = *s.equipment.keys().last().unwrap();
        craft(&mut s, &r, ts(0), &k("pick"), 1, None).unwrap();
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("pick"), 1, None),
            Err(ActionError::MaxInstances)
        );
        s.xp.insert(k("mining"), 10);
        s.add_item(&k("bar"), 10).unwrap();
        let hands = *s.equipment.keys().next().unwrap();
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("pick"), 2, Some(hands)),
            Err(ActionError::WrongTier)
        );
        assert_eq!(
            craft(&mut s, &r, ts(0), &k("pick"), 2, Some(first)),
            Err(ActionError::NotReady)
        );
        s.gold = Gold::ZERO;
        assert_eq!(
            craft(&mut s, &r, ts(100), &k("pick"), 2, Some(first)),
            Err(ActionError::InsufficientGold)
        );
    }

    #[test]
    fn tier_up_restarts_idle_clock() {
        let (r, mut s) = player();
        s.add_item(&k("ore"), 5).unwrap();
        s.add_item(&k("bar"), 2).unwrap();
        s.xp.insert(k("mining"), 10);
        craft(&mut s, &r, ts(0), &k("pick"), 1, None).unwrap();
        let id = *s.equipment.keys().last().unwrap();
        let inst = s.equipment.get_mut(&id).unwrap();
        inst.enabled = true;
        inst.ready_at = ts(0);
        craft(&mut s, &r, ts(0), &k("pick"), 2, Some(id)).unwrap();
        assert_eq!(s.equipment[&id].clock.unwrap().next_tick_at, ts(5));
    }

    #[test]
    fn enable_disable_rules() {
        let (r, mut s) = player();
        let hands = *s.equipment.keys().next().unwrap();
        assert_eq!(set_enabled(&mut s, &r, ts(0), hands, true).unwrap(), vec![]);
        set_enabled(&mut s, &r, ts(0), hands, false).unwrap();
        assert!(!s.equipment[&hands].enabled);
        // Clock is kept; re-enabling later doesn't rewind it.
        s.equipment.get_mut(&hands).unwrap().clock = Some(ProducerClock {
            next_tick_at: ts(50),
            tick_index: 7,
        });
        set_enabled(&mut s, &r, ts(20), hands, true).unwrap();
        assert_eq!(
            s.equipment[&hands].clock,
            Some(ProducerClock {
                next_tick_at: ts(50),
                tick_index: 7
            })
        );
        set_enabled(&mut s, &r, ts(20), hands, false).unwrap();
        set_enabled(&mut s, &r, ts(45), hands, true).unwrap();
        assert_eq!(s.equipment[&hands].clock.unwrap().next_tick_at, ts(55));
        assert_eq!(
            set_enabled(&mut s, &r, ts(0), InstanceId(999), true),
            Err(ActionError::NotFound)
        );
        let f = s.new_instance(k("furnace"), 1, ts(0));
        assert_eq!(
            set_enabled(&mut s, &r, ts(0), f, true),
            Err(ActionError::WrongKind)
        );
        let p = s.new_instance(k("pick"), 9, ts(0));
        assert_eq!(
            set_enabled(&mut s, &r, ts(0), p, true),
            Err(ActionError::WrongTier)
        );
        let ghost = s.new_instance(k("ghost"), 1, ts(0));
        assert_eq!(
            set_enabled(&mut s, &r, ts(0), ghost, true),
            Err(ActionError::UnknownContent)
        );
    }

    #[test]
    fn equip_and_unequip() {
        let (r, mut s) = player();
        let a = s.new_instance(k("sword"), 1, ts(0));
        let b = s.new_instance(k("sword"), 1, ts(100));
        let hands = *s.equipment.keys().next().unwrap();
        assert_eq!(equip(&mut s, &r, ts(0), hands), Err(ActionError::WrongKind));
        assert_eq!(equip(&mut s, &r, ts(0), b), Err(ActionError::NotReady));
        equip(&mut s, &r, ts(0), a).unwrap();
        let ev = equip(&mut s, &r, ts(100), b).unwrap();
        assert_eq!(ev.len(), 2);
        assert_eq!(s.equipped["weapon"], b);
        assert_eq!(equip(&mut s, &r, ts(100), b).unwrap().len(), 1);
        unequip(&mut s, "weapon").unwrap();
        assert_eq!(unequip(&mut s, "weapon"), Err(ActionError::NotFound));
        assert_eq!(
            equip(&mut s, &r, ts(0), InstanceId(999)),
            Err(ActionError::NotFound)
        );
    }

    #[test]
    fn upgrade_costs_and_limits() {
        let (r, mut s) = player();
        let table = &r.upgrade_tables[&k("std")];
        assert_eq!(upgrade_cost(table, 1).unwrap(), (g(10), qty(&[("bar", 1)])));
        assert_eq!(
            upgrade_cost(table, 3).unwrap(),
            (g(40), qty(&[("bar", 4), ("relic", 1)]))
        );
        let id = s.new_instance(k("sword"), 1, ts(0));
        assert_eq!(
            upgrade(&mut s, &r, ts(0), id),
            Err(ActionError::InsufficientItems)
        );
        s.add_item(&k("bar"), 7).unwrap();
        s.add_item(&k("relic"), 1).unwrap();
        for _ in 0..3 {
            upgrade(&mut s, &r, ts(0), id).unwrap();
        }
        assert_eq!(s.equipment[&id].upgrade_level, 3);
        assert_eq!(s.gold.get(), 100 - 10 - 20 - 40);
        assert!(s.inventory.is_empty() || s.qty(&k("bar")) == 0);
        assert_eq!(upgrade(&mut s, &r, ts(0), id), Err(ActionError::MaxLevel));
        let hands = *s.equipment.keys().next().unwrap();
        assert_eq!(
            upgrade(&mut s, &r, ts(0), hands),
            Err(ActionError::WrongKind)
        );
        let late = s.new_instance(k("sword"), 1, ts(50));
        assert_eq!(upgrade(&mut s, &r, ts(0), late), Err(ActionError::NotReady));
        s.gold = Gold::ZERO;
        s.add_item(&k("bar"), 1).unwrap();
        assert_eq!(
            upgrade(&mut s, &r, ts(50), late),
            Err(ActionError::InsufficientGold)
        );
        let mut huge = table.clone();
        huge.gold_growth = 1e300;
        assert_eq!(upgrade_cost(&huge, 3), Err(ActionError::Overflow));
    }
}
