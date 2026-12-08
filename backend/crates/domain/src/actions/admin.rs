//! Operator adjustments (`admin-cli` grants, revocations and trade reversals, D47). One action
//! moves gold, items and instances in and out of a player, all or nothing. Untradable items
//! are allowed: operators fix mistakes of any kind.

use serde::{Deserialize, Serialize};

use super::market::InstanceSnapshot;
use crate::events::{Event, Source};
use crate::rules::Rules;
use crate::state::PlayerState;
use crate::types::{InstanceId, QtyMap, Timestamp};
use crate::{ActionError, Gold};

/// What an operator adds to and removes from one player.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjustment {
    #[serde(default)]
    pub gold_in: Gold,
    #[serde(default)]
    pub gold_out: Gold,
    #[serde(default)]
    pub give: QtyMap,
    #[serde(default)]
    pub take: QtyMap,
    /// New instances (fresh id and seed, like a market purchase).
    #[serde(default)]
    pub give_instances: Vec<InstanceSnapshot>,
    /// Instances to remove: each takes one idle instance with that equipment, tier and
    /// upgrade level (lowest id first).
    #[serde(default)]
    pub take_instances: Vec<InstanceSnapshot>,
}

impl Adjustment {
    pub fn is_empty(&self) -> bool {
        self.gold_in == Gold::ZERO
            && self.gold_out == Gold::ZERO
            && self.give.is_empty()
            && self.take.is_empty()
            && self.give_instances.is_empty()
            && self.take_instances.is_empty()
    }
}

/// The idle instances that `take` would remove, refusing if any is missing or busy.
fn pick_instances(
    s: &PlayerState,
    now: Timestamp,
    take: &[InstanceSnapshot],
) -> Result<Vec<InstanceId>, ActionError> {
    let mut picked: Vec<InstanceId> = Vec::new();
    for snap in take {
        let mut matching = s
            .equipment
            .iter()
            .filter(|(id, i)| {
                i.key == snap.equipment
                    && i.tier == snap.tier
                    && i.upgrade_level == snap.upgrade_level
                    && !picked.contains(id)
            })
            .peekable();
        if matching.peek().is_none() {
            return Err(ActionError::NotFound);
        }
        let idle = matching.find(|(id, i)| {
            !i.enabled
                && i.queue.is_empty()
                && i.ready_at <= now
                && !s.equipped.values().any(|e| e == *id)
        });
        let (id, _) = idle.ok_or(ActionError::InstanceInUse)?;
        picked.push(*id);
    }
    Ok(picked)
}

pub fn adjust(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    a: &Adjustment,
) -> Result<Vec<Event>, ActionError> {
    if a.is_empty() {
        return Err(ActionError::InvalidQuantity);
    }
    if a.give.values().chain(a.take.values()).any(|q| *q == 0) {
        return Err(ActionError::InvalidQuantity);
    }
    if a.give.keys().any(|k| !rules.items.contains_key(k))
        || a.give_instances
            .iter()
            .any(|i| !rules.equipment.contains_key(&i.equipment))
    {
        return Err(ActionError::UnknownContent);
    }
    // Every check before any change.
    let gold = s.gold.checked_add(a.gold_in)?;
    let gold = gold
        .checked_sub(a.gold_out)
        .map_err(|_| ActionError::InsufficientGold)?;
    if !s.has_items(&a.take) {
        return Err(ActionError::InsufficientItems);
    }
    let removed = pick_instances(s, now, &a.take_instances)?;

    s.take_items(&a.take)?;
    s.give_items(&a.give)?;
    s.gold = gold;
    let mut ev = vec![Event::Adjusted {
        gold_in: a.gold_in,
        gold_out: a.gold_out,
        gained: a.give.clone(),
        removed: a.take.clone(),
    }];
    for id in removed {
        if let Some(i) = s.equipment.remove(&id) {
            ev.push(Event::InstanceRemoved {
                instance: id,
                equipment: i.key,
                tier: i.tier,
                upgrade_level: i.upgrade_level,
            });
        }
    }
    for snap in &a.give_instances {
        let id = s.new_instance(snap.equipment.clone(), snap.tier, now);
        if let Some(i) = s.equipment.get_mut(&id) {
            i.upgrade_level = snap.upgrade_level;
        }
        ev.push(Event::InstanceReceived {
            instance: id,
            equipment: snap.equipment.clone(),
            source: Source::Admin,
        });
    }
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ledger;
    use crate::test_fixture::{k, rules};

    fn g(n: i64) -> Gold {
        Gold::new(n).unwrap()
    }

    fn player() -> PlayerState {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, Timestamp::from_unix(0)).unwrap();
        s.add_item(&k("ore"), 20).unwrap();
        s
    }

    fn items(pairs: &[(&str, u64)]) -> QtyMap {
        pairs.iter().map(|(n, q)| (k(n), *q)).collect()
    }

    fn snap(equipment: &str) -> InstanceSnapshot {
        InstanceSnapshot {
            equipment: k(equipment),
            tier: 1,
            upgrade_level: 0,
        }
    }

    const NOW: Timestamp = Timestamp::from_unix(0);

    #[test]
    fn grants_and_revokes_with_a_matching_ledger() {
        let r = rules();
        let mut s = player();
        let gold = s.gold;
        let ore = s.qty(&k("ore"));
        let a = Adjustment {
            gold_in: g(50),
            gold_out: g(20),
            give: items(&[("relic", 2)]),
            take: items(&[("ore", 5)]),
            ..Adjustment::default()
        };
        let ev = adjust(&mut s, &r, NOW, &a).unwrap();
        assert_eq!(s.gold, gold.checked_add(g(30)).unwrap());
        assert_eq!(s.qty(&k("ore")), ore - 5);
        assert_eq!(s.qty(&k("relic")), 2);
        let l = Ledger::of(&ev);
        assert_eq!(l.gold, 30);
        assert_eq!(l.items[&k("ore")], -5);
        assert_eq!(l.items[&k("relic")], 2);
    }

    #[test]
    fn refuses_without_change() {
        let r = rules();
        let base = player();
        let cases = [
            (Adjustment::default(), ActionError::InvalidQuantity),
            (
                Adjustment {
                    gold_out: base.gold.checked_add(g(1)).unwrap(),
                    give: items(&[("ore", 1)]),
                    ..Adjustment::default()
                },
                ActionError::InsufficientGold,
            ),
            (
                Adjustment {
                    take: items(&[("ore", base.qty(&k("ore")) + 1)]),
                    gold_in: g(5),
                    ..Adjustment::default()
                },
                ActionError::InsufficientItems,
            ),
            (
                Adjustment {
                    give: items(&[("nope", 1)]),
                    ..Adjustment::default()
                },
                ActionError::UnknownContent,
            ),
            (
                Adjustment {
                    give_instances: vec![snap("nope")],
                    ..Adjustment::default()
                },
                ActionError::UnknownContent,
            ),
            (
                Adjustment {
                    take: items(&[("ore", 0)]),
                    ..Adjustment::default()
                },
                ActionError::InvalidQuantity,
            ),
            (
                Adjustment {
                    take_instances: vec![snap("pick")],
                    ..Adjustment::default()
                },
                ActionError::NotFound,
            ),
        ];
        for (a, want) in cases {
            let mut s = base.clone();
            assert_eq!(adjust(&mut s, &r, NOW, &a), Err(want), "{a:?}");
            assert_eq!(s, base);
        }
    }

    #[test]
    fn moves_instances_and_refuses_busy_ones() {
        let r = rules();
        let mut s = player();
        let give = Adjustment {
            give_instances: vec![snap("pick")],
            ..Adjustment::default()
        };
        let ev = adjust(&mut s, &r, NOW, &give).unwrap();
        let Event::InstanceReceived { instance, .. } = ev[1] else {
            panic!("{ev:?}");
        };
        assert!(s.equipment.contains_key(&instance));

        let take = Adjustment {
            take_instances: vec![snap("pick")],
            ..Adjustment::default()
        };
        let mut busy = s.clone();
        busy.equipment.get_mut(&instance).unwrap().enabled = true;
        // Another idle pick from the starting kit may match; make every pick busy.
        for i in busy.equipment.values_mut() {
            if i.key == k("pick") {
                i.enabled = true;
            }
        }
        assert_eq!(
            adjust(&mut busy, &r, NOW, &take),
            Err(ActionError::InstanceInUse)
        );

        let picks = s.count_instances(&k("pick"));
        let ev = adjust(&mut s, &r, NOW, &take).unwrap();
        assert!(matches!(ev[1], Event::InstanceRemoved { .. }));
        assert_eq!(s.count_instances(&k("pick")), picks - 1);
    }
}
