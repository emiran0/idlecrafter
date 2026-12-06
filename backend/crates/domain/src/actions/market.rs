//! The player market's effect on one player (GAME_DESIGN §11, D40). The listing book lives
//! in the database; these functions only move gold, items and instances in and out of a
//! player, so the caller can persist the other side in the same transaction.
//!
//! - Listing puts items or an instance into escrow (they leave the seller).
//! - Buying takes the buyer's gold and gives the goods.
//! - The seller collects proceeds (after the fee) and returned escrow at a later request.

use serde::{Deserialize, Serialize};

use crate::events::{Event, Sink, Source};
use crate::rules::Rules;
use crate::state::PlayerState;
use crate::types::{InstanceId, QtyMap, Quantity, Timestamp};
use crate::{ActionError, ContentKey, Gold};

use super::items::QUEST_MATERIAL_TAG;

/// What a listed instance keeps on the market. The buyer gets a fresh instance (new id and
/// seed, D29) with the same equipment, tier and upgrade level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceSnapshot {
    pub equipment: ContentKey,
    pub tier: u32,
    pub upgrade_level: u32,
}

/// `unit_price × qty`, checked against the configured bounds.
pub fn total(rules: &Rules, unit_price: Gold, qty: u64) -> Result<Gold, ActionError> {
    if unit_price <= Gold::ZERO || unit_price > rules.config.market.max_unit_price {
        return Err(ActionError::PriceOutOfRange);
    }
    let qty = Quantity::positive(qty)?.get();
    Ok(unit_price.checked_mul(i64::try_from(qty).map_err(|_| ActionError::Overflow)?)?)
}

/// The market fee on a sale: `floor(total × fee_pct / 100)` (a gold sink).
pub fn fee(rules: &Rules, total: Gold) -> Result<Gold, ActionError> {
    let f = i128::from(total.get()) * i128::from(rules.config.market.fee_pct) / 100;
    Ok(Gold::new(
        i64::try_from(f).map_err(|_| ActionError::Overflow)?,
    )?)
}

/// `(fee, proceeds)` of a sale.
pub fn split(rules: &Rules, total: Gold) -> Result<(Gold, Gold), ActionError> {
    let fee = fee(rules, total)?;
    Ok((fee, total.checked_sub(fee)?))
}

fn tradable(rules: &Rules, item: &ContentKey) -> Result<(), ActionError> {
    let def = rules.items.get(item).ok_or(ActionError::UnknownContent)?;
    if def.untradable || def.tags.contains(QUEST_MATERIAL_TAG) {
        return Err(ActionError::Untradable);
    }
    Ok(())
}

fn equipment_tradable(rules: &Rules, key: &ContentKey) -> Result<(), ActionError> {
    let def = rules
        .equipment
        .get(key)
        .ok_or(ActionError::UnknownContent)?;
    if def.untradable {
        return Err(ActionError::Untradable);
    }
    Ok(())
}

/// Puts `qty` of `item` into escrow for a listing at `unit_price`.
pub fn list_items(
    s: &mut PlayerState,
    rules: &Rules,
    item: &ContentKey,
    qty: u64,
    unit_price: Gold,
) -> Result<Vec<Event>, ActionError> {
    tradable(rules, item)?;
    total(rules, unit_price, qty)?;
    let items: QtyMap = [(item.clone(), qty)].into_iter().collect();
    s.take_items(&items)?;
    Ok(vec![Event::ItemsConsumed {
        sink: Sink::MarketEscrow,
        items,
    }])
}

/// Takes an idle instance out of the player for a listing. Equipped, enabled or busy
/// instances are refused so nothing is lost by listing them.
pub fn list_instance(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    id: InstanceId,
    price: Gold,
) -> Result<(Vec<Event>, InstanceSnapshot), ActionError> {
    total(rules, price, 1)?;
    let inst = s.equipment.get(&id).ok_or(ActionError::NotFound)?;
    equipment_tradable(rules, &inst.key)?;
    if inst.ready_at > now {
        return Err(ActionError::NotReady);
    }
    if inst.enabled || !inst.queue.is_empty() || s.equipped.values().any(|e| *e == id) {
        return Err(ActionError::InstanceInUse);
    }
    let inst = s.equipment.remove(&id).ok_or(ActionError::NotFound)?;
    let snap = InstanceSnapshot {
        equipment: inst.key,
        tier: inst.tier,
        upgrade_level: inst.upgrade_level,
    };
    let ev = vec![Event::InstanceListed {
        instance: id,
        equipment: snap.equipment.clone(),
        tier: snap.tier,
        upgrade_level: snap.upgrade_level,
    }];
    Ok((ev, snap))
}

fn pay(s: &mut PlayerState, amount: Gold) -> Result<Event, ActionError> {
    s.gold = s
        .gold
        .checked_sub(amount)
        .map_err(|_| ActionError::InsufficientGold)?;
    Ok(Event::GoldSpent {
        sink: Sink::MarketPurchase,
        amount,
    })
}

/// The buyer's side of a stackable purchase.
pub fn buy_items(
    s: &mut PlayerState,
    rules: &Rules,
    item: &ContentKey,
    qty: u64,
    unit_price: Gold,
) -> Result<Vec<Event>, ActionError> {
    tradable(rules, item)?;
    let cost = total(rules, unit_price, qty)?;
    let items: QtyMap = [(item.clone(), qty)].into_iter().collect();
    // All checks before any change: gold first, then room for the items.
    if s.gold < cost {
        return Err(ActionError::InsufficientGold);
    }
    s.give_items(&items)?;
    let paid = pay(s, cost)?;
    Ok(vec![
        paid,
        Event::ItemsGained {
            source: Source::MarketPurchase,
            items,
        },
    ])
}

fn receive_instance(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    snap: &InstanceSnapshot,
    source: Source,
) -> Result<Event, ActionError> {
    if !rules.equipment.contains_key(&snap.equipment) {
        return Err(ActionError::UnknownContent);
    }
    let id = s.new_instance(snap.equipment.clone(), snap.tier, now);
    if let Some(i) = s.equipment.get_mut(&id) {
        i.upgrade_level = snap.upgrade_level;
    }
    Ok(Event::InstanceReceived {
        instance: id,
        equipment: snap.equipment.clone(),
        source,
    })
}

/// The buyer's side of an instance purchase.
pub fn buy_instance(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    snap: &InstanceSnapshot,
    price: Gold,
) -> Result<Vec<Event>, ActionError> {
    equipment_tradable(rules, &snap.equipment)?;
    let cost = total(rules, price, 1)?;
    if s.gold < cost {
        return Err(ActionError::InsufficientGold);
    }
    let received = receive_instance(s, rules, now, snap, Source::MarketPurchase)?;
    let paid = pay(s, cost)?;
    Ok(vec![paid, received])
}

/// The seller collects: sale proceeds, and escrow from cancelled or expired listings.
pub fn collect(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    proceeds: Gold,
    items: &QtyMap,
    instances: &[InstanceSnapshot],
) -> Result<Vec<Event>, ActionError> {
    let mut ev = Vec::new();
    if proceeds > Gold::ZERO {
        s.gold = s.gold.checked_add(proceeds)?;
        ev.push(Event::GoldGained {
            source: Source::MarketSale,
            amount: proceeds,
        });
    }
    if !items.is_empty() {
        s.give_items(items)?;
        ev.push(Event::ItemsGained {
            source: Source::EscrowReturn,
            items: items.clone(),
        });
    }
    for snap in instances {
        ev.push(receive_instance(s, rules, now, snap, Source::EscrowReturn)?);
    }
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules};

    fn g(n: i64) -> Gold {
        Gold::new(n).unwrap()
    }

    fn player() -> PlayerState {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
        s.add_item(&k("ore"), 20).unwrap();
        s.add_item(&k("relic"), 1).unwrap();
        s
    }

    #[test]
    fn listing_moves_items_into_escrow() {
        let r = rules();
        let mut s = player();
        let ore = s.qty(&k("ore"));
        let ev = list_items(&mut s, &r, &k("ore"), 5, g(3)).unwrap();
        assert_eq!(s.qty(&k("ore")), ore - 5);
        assert!(matches!(
            &ev[0],
            Event::ItemsConsumed {
                sink: Sink::MarketEscrow,
                ..
            }
        ));
        assert_eq!(
            list_items(&mut s, &r, &k("ore"), 50, g(3)),
            Err(ActionError::InsufficientItems)
        );
        assert_eq!(
            list_items(&mut s, &r, &k("relic"), 1, g(3)),
            Err(ActionError::Untradable)
        );
        assert_eq!(
            list_items(&mut s, &r, &k("ore"), 0, g(3)),
            Err(ActionError::InvalidQuantity)
        );
        assert_eq!(
            list_items(&mut s, &r, &k("ore"), 1, Gold::ZERO),
            Err(ActionError::PriceOutOfRange)
        );
        assert_eq!(
            list_items(&mut s, &r, &k("ore"), 1, g(1_000_001)),
            Err(ActionError::PriceOutOfRange)
        );
        assert_eq!(
            list_items(&mut s, &r, &k("nope"), 1, g(1)),
            Err(ActionError::UnknownContent)
        );
    }

    #[test]
    fn buying_pays_and_delivers() {
        let r = rules();
        let mut s = player();
        let gold = s.gold;
        let ev = buy_items(&mut s, &r, &k("bar"), 2, g(5)).unwrap();
        assert_eq!(s.gold, gold.checked_sub(g(10)).unwrap());
        assert_eq!(s.qty(&k("bar")), 2);
        assert_eq!(ev.len(), 2);
        let poor = s.gold.get() + 1;
        assert_eq!(
            buy_items(&mut s, &r, &k("bar"), 1, g(poor)),
            Err(ActionError::InsufficientGold)
        );
        assert_eq!(
            buy_items(&mut s, &r, &k("relic"), 1, g(1)),
            Err(ActionError::Untradable)
        );
    }

    #[test]
    fn fees_round_down() {
        let r = rules();
        assert_eq!(split(&r, g(100)).unwrap(), (g(5), g(95)));
        assert_eq!(split(&r, g(19)).unwrap(), (g(0), g(19)));
        assert_eq!(split(&r, g(20)).unwrap(), (g(1), g(19)));
    }

    #[test]
    fn instances_list_only_when_idle_and_arrive_fresh() {
        let r = rules();
        let t = Timestamp::from_unix(100);
        let mut s = player();
        let hands = *s.equipment.keys().next().unwrap();
        // Starting tools are enabled.
        assert_eq!(
            list_instance(&mut s, &r, t, hands, g(5)).unwrap_err(),
            ActionError::InstanceInUse
        );
        let furnace = s.new_instance(k("furnace"), 1, Timestamp::from_unix(500));
        assert_eq!(
            list_instance(&mut s, &r, t, furnace, g(5)).unwrap_err(),
            ActionError::NotReady
        );
        let later = Timestamp::from_unix(600);
        let (ev, snap) = list_instance(&mut s, &r, later, furnace, g(5)).unwrap();
        assert!(!s.equipment.contains_key(&furnace));
        assert!(matches!(ev[0], Event::InstanceListed { .. }));
        assert_eq!(
            list_instance(&mut s, &r, later, furnace, g(5)).unwrap_err(),
            ActionError::NotFound
        );

        let mut buyer = player();
        let ev = buy_instance(&mut buyer, &r, later, &snap, g(5)).unwrap();
        let Event::InstanceReceived { instance, .. } = ev[1] else {
            panic!("{ev:?}")
        };
        assert_eq!(buyer.equipment[&instance].key, k("furnace"));
        assert_eq!(buyer.equipment[&instance].ready_at, later);

        let mut back = player();
        let ore = back.qty(&k("ore"));
        let ev = collect(
            &mut back,
            &r,
            later,
            g(7),
            &[(k("ore"), 3)].into_iter().collect(),
            &[snap],
        )
        .unwrap();
        assert_eq!(ev.len(), 3);
        assert_eq!(back.qty(&k("ore")), ore + 3);
    }
}
