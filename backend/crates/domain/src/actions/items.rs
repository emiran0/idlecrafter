//! Using consumables (GAME_DESIGN §6) and quick-selling to the game (§11).

use crate::events::{Event, Sink};
use crate::num;
use crate::rules::{Effect, Rules};
use crate::state::{ActiveEffect, PlayerState};
use crate::types::{Quantity, Timestamp};
use crate::{ActionError, ContentKey, Gold};

/// Tag of quest materials (D15): never sold.
pub const QUEST_MATERIAL_TAG: &str = "quest_material";

/// Uses `qty` of a consumable. Energy above the max is wasted and reported. Timed buffs don't
/// stack: using the item again refreshes them (D27). Combat-only effects do nothing here.
pub fn use_item(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    item: &ContentKey,
    qty: u64,
) -> Result<Vec<Event>, ActionError> {
    let qty = Quantity::positive(qty)?.get();
    let effects = rules
        .consumables
        .get(item)
        .ok_or(ActionError::NotConsumable)?;
    s.remove_item(item, qty)?;

    let mut restore: u64 = 0;
    for (i, e) in effects.iter().enumerate() {
        match e {
            Effect::RestoreEnergy { amount } => {
                restore = restore.saturating_add(u64::from(*amount).saturating_mul(qty));
            }
            Effect::StatMod {
                stat,
                op,
                value,
                duration_seconds: Some(d),
                ..
            } => {
                let index = u32::try_from(i).unwrap_or(u32::MAX);
                let expires_at = now.plus(*d);
                s.effects
                    .retain(|a| !(a.source == *item && a.index == index));
                s.effects.push(ActiveEffect {
                    source: item.clone(),
                    index,
                    stat: stat.clone(),
                    op: *op,
                    value: *value,
                    expires_at,
                });
            }
            _ => {}
        }
    }

    let mut ev = vec![
        Event::ItemsConsumed {
            sink: Sink::Use,
            items: [(item.clone(), qty)].into_iter().collect(),
        },
        Event::ItemUsed {
            item: item.clone(),
            qty,
        },
    ];
    if restore > 0 {
        let from = s.energy;
        let max = u64::from(rules.config.energy_max.max(from));
        let sum = u64::from(from).saturating_add(restore);
        let to = sum.min(max);
        let wasted = u32::try_from(sum - to).unwrap_or(u32::MAX);
        let to = u32::try_from(to).unwrap_or(u32::MAX);
        s.energy = to;
        ev.push(Event::EnergyChanged { from, to, wasted });
    }
    Ok(ev)
}

/// Sells to the game for `floor(gold_value × qty × quick_sell_mult)`. Untradable items and
/// quest materials can't be sold.
pub fn sell(
    s: &mut PlayerState,
    rules: &Rules,
    item: &ContentKey,
    qty: u64,
) -> Result<Vec<Event>, ActionError> {
    let qty = Quantity::positive(qty)?.get();
    let def = rules.items.get(item).ok_or(ActionError::UnknownContent)?;
    if def.untradable || def.tags.contains(QUEST_MATERIAL_TAG) {
        return Err(ActionError::Untradable);
    }
    if s.qty(item) < qty {
        return Err(ActionError::InsufficientItems);
    }
    let value = def
        .gold_value
        .checked_mul(i64::try_from(qty).map_err(|_| ActionError::Overflow)?)?;
    let paid = num::floor_u64(
        num::f(u64::try_from(value.get()).unwrap_or(0)) * rules.config.quick_sell_mult,
    );
    let gold = Gold::new(i64::try_from(paid).map_err(|_| ActionError::Overflow)?)?;
    let total = s.gold.checked_add(gold)?;
    s.remove_item(item, qty)?;
    s.gold = total;
    Ok(vec![Event::ItemSold {
        item: item.clone(),
        qty,
        gold,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{ModifierStat, StatRef, Target};
    use crate::test_fixture::{g, k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn eating_restores_energy_and_wastes_overflow() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.add_item(&k("meal"), 10).unwrap();
        let ev = use_item(&mut s, &r, ts(0), &k("meal"), 2).unwrap();
        assert!(ev.contains(&Event::EnergyChanged {
            from: 20,
            to: 50,
            wasted: 0
        }));
        let ev = use_item(&mut s, &r, ts(100), &k("meal"), 5).unwrap();
        assert!(ev.contains(&Event::EnergyChanged {
            from: 50,
            to: 100,
            wasted: 25
        }));
        // One buff, refreshed.
        assert_eq!(s.effects.len(), 1);
        assert_eq!(s.effects[0].expires_at, ts(700));
        assert_eq!(s.qty(&k("meal")), 3);
        assert_eq!(
            use_item(&mut s, &r, ts(0), &k("meal"), 4),
            Err(ActionError::InsufficientItems)
        );
        assert_eq!(
            use_item(&mut s, &r, ts(0), &k("ore"), 1),
            Err(ActionError::NotConsumable)
        );
        assert_eq!(
            use_item(&mut s, &r, ts(0), &k("meal"), 0),
            Err(ActionError::InvalidQuantity)
        );
    }

    #[test]
    fn potion_adds_modifier_buff() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.add_item(&k("potion"), 1).unwrap();
        let ev = use_item(&mut s, &r, ts(0), &k("potion"), 1).unwrap();
        assert_eq!(ev.len(), 2);
        assert_eq!(
            s.effects[0].stat,
            StatRef::Modifier(
                ModifierStat::ProductionChance,
                Target::Category(k("mining"))
            )
        );
    }

    #[test]
    fn quick_sell() {
        let mut r = rules();
        r.config.quick_sell_mult = 0.75;
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let ev = sell(&mut s, &r, &k("ore"), 3).unwrap();
        assert_eq!(
            ev,
            vec![Event::ItemSold {
                item: k("ore"),
                qty: 3,
                gold: g(4)
            }]
        );
        assert_eq!((s.gold.get(), s.qty(&k("ore"))), (104, 7));
        s.add_item(&k("relic"), 1).unwrap();
        assert_eq!(
            sell(&mut s, &r, &k("relic"), 1),
            Err(ActionError::Untradable)
        );
        assert_eq!(
            sell(&mut s, &r, &k("ore"), 8),
            Err(ActionError::InsufficientItems)
        );
        assert_eq!(
            sell(&mut s, &r, &k("nope"), 1),
            Err(ActionError::UnknownContent)
        );
        s.gold = Gold::new(i64::MAX).unwrap();
        assert_eq!(sell(&mut s, &r, &k("ore"), 7), Err(ActionError::Overflow));
        assert_eq!(s.qty(&k("ore")), 7);
    }
}
