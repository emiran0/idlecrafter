//! The quest tree (GAME_DESIGN §8, D31). There is no accept step: a quest opens as soon as its
//! unlock is met, its goals are read from lifetime stats (never counted per quest), and the
//! player claims the rewards, which can open the next branches.

use std::collections::BTreeMap;

use crate::events::{Event, Sink, Source};
use crate::progression::grant_xp;
use crate::rules::{CountMode, Objective, Quest, Rules};
use crate::state::{OpenQuest, PlayerState};
use crate::types::{QtyMap, Timestamp};
use crate::{ActionError, ContentKey, Gold};

/// Whether `q`'s unlock is met: all of `quests` claimed, one of `any_of` claimed (if any),
/// and the category levels reached.
pub fn unlocked(s: &PlayerState, rules: &Rules, q: &Quest) -> bool {
    let claimed = |k: &ContentKey| s.quests.claimed.contains(k);
    q.unlock.quests.iter().all(claimed)
        && (q.unlock.any_of.is_empty() || q.unlock.any_of.iter().any(claimed))
        && s.meets_levels(rules, &q.unlock.level)
}

fn stat(s: &PlayerState, key: &str) -> u64 {
    s.stats.get(key).copied().unwrap_or(0)
}

/// `(current, target)` for each goal of `key`, in content order. Counted goals read lifetime
/// stats minus the quest's baseline (`since_unlock`; a quest that isn't open yet shows 0).
pub fn progress(s: &PlayerState, rules: &Rules, key: &ContentKey) -> Vec<(u64, u64)> {
    let Some(q) = rules.quests.get(key) else {
        return Vec::new();
    };
    let open = s.quests.open.get(key);
    q.objectives
        .iter()
        .map(|o| goal_progress(s, rules, q, open, o))
        .collect()
}

fn goal_progress(
    s: &PlayerState,
    rules: &Rules,
    q: &Quest,
    open: Option<&OpenQuest>,
    o: &Objective,
) -> (u64, u64) {
    if let (Some(name), Some(target)) = (o.stat(), o.counted_target()) {
        let current = match q.count {
            CountMode::Lifetime => stat(s, &name),
            CountMode::SinceUnlock => match open {
                Some(oq) => {
                    let base = oq
                        .baselines
                        .get(&name)
                        .copied()
                        .unwrap_or_else(|| stat(s, &name));
                    stat(s, &name).saturating_sub(base)
                }
                None => 0,
            },
        };
        return (current, target);
    }
    match o {
        Objective::DeliverItems { items } => items.iter().fold((0u64, 0u64), |(c, t), (k, q)| {
            (c.saturating_add(s.qty(k).min(*q)), t.saturating_add(*q))
        }),
        Objective::ReachLevel { category, level } => {
            (u64::from(s.level(rules, category)), u64::from(*level))
        }
        Objective::PayGold { gold } => {
            let need = u64::try_from(gold.get()).unwrap_or(0);
            let have = u64::try_from(s.gold.get()).unwrap_or(0);
            (have.min(need), need)
        }
        Objective::UpgradeEquipment { equipment, level } => {
            let best = s
                .equipment
                .values()
                .filter(|i| &i.key == equipment)
                .map(|i| i.upgrade_level)
                .max()
                .unwrap_or(0);
            (u64::from(best), u64::from(*level))
        }
        // Counted kinds are handled above.
        _ => (0, o.counted_target().unwrap_or(0)),
    }
}

/// Whether every goal of `key` is met right now. A quest without goals never is (the
/// validator refuses it; the engine doesn't rely on that).
pub fn goals_met(s: &PlayerState, rules: &Rules, key: &ContentKey) -> bool {
    let p = progress(s, rules, key);
    !p.is_empty() && p.iter().all(|(c, t)| c >= t)
}

/// Opens newly unlocked quests, fills missing `since_unlock` baselines (a goal added by a
/// patch counts from when it was first seen), tracks whether each quest's goals are met
/// (`QuestReady` when they become met),
/// and forgets open quests that content removed. Runs after subscribers on every request.
pub fn refresh(s: &mut PlayerState, rules: &Rules, now: Timestamp) -> Vec<Event> {
    let mut ev = Vec::new();
    s.quests.open.retain(|k, _| rules.quests.contains_key(k));

    let newly: Vec<ContentKey> = rules
        .quests
        .iter()
        .filter(|(k, q)| {
            !s.quests.claimed.contains(*k)
                && !s.quests.open.contains_key(*k)
                && unlocked(s, rules, q)
        })
        .map(|(k, _)| k.clone())
        .collect();
    for key in newly {
        s.quests.open.insert(
            key.clone(),
            OpenQuest {
                unlocked_at: now,
                baselines: BTreeMap::new(),
                ready: false,
            },
        );
        ev.push(Event::QuestUnlocked { quest: key });
    }

    let open: Vec<ContentKey> = s.quests.open.keys().cloned().collect();
    for key in open {
        let Some(q) = rules.quests.get(&key) else {
            continue;
        };
        if q.count == CountMode::SinceUnlock {
            let have = s
                .quests
                .open
                .get(&key)
                .map_or_else(BTreeMap::new, |oq| oq.baselines.clone());
            let missing: Vec<(String, u64)> = q
                .objectives
                .iter()
                .filter_map(Objective::stat)
                .filter(|n| !have.contains_key(n))
                .map(|n| {
                    let v = stat(s, &n);
                    (n, v)
                })
                .collect();
            if let Some(oq) = s.quests.open.get_mut(&key) {
                oq.baselines.extend(missing);
            }
        }
        // `ready` follows the goals, so a quest whose delivered items were spent gets a
        // fresh `QuestReady` when they are gathered again.
        let ready = goals_met(s, rules, &key);
        if let Some(oq) = s.quests.open.get_mut(&key) {
            if ready && !oq.ready {
                ev.push(Event::QuestReady { quest: key });
            }
            oq.ready = ready;
        }
    }
    ev
}

/// Claims an open quest whose goals are met: pays its `deliver_items` / `pay_gold` goals,
/// grants the rewards and marks it claimed. The quests it unlocks open in the following
/// [`refresh`].
pub fn claim(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    key: &ContentKey,
) -> Result<Vec<Event>, ActionError> {
    let q = rules.quests.get(key).ok_or(ActionError::UnknownContent)?;
    if s.quests.claimed.contains(key) {
        return Err(ActionError::QuestAlreadyClaimed);
    }
    if !s.quests.open.contains_key(key) {
        return Err(ActionError::QuestLocked);
    }
    if !goals_met(s, rules, key) {
        return Err(ActionError::ObjectiveIncomplete);
    }

    let mut deliver = QtyMap::new();
    let mut pay = Gold::ZERO;
    for o in &q.objectives {
        match o {
            Objective::DeliverItems { items } => {
                for (k, n) in items {
                    let e = deliver.entry(k.clone()).or_default();
                    *e = e.checked_add(*n).ok_or(ActionError::Overflow)?;
                }
            }
            Objective::PayGold { gold } => pay = pay.checked_add(*gold)?,
            _ => {}
        }
    }
    // Two goals can ask for the same items or gold; the sum must be there.
    s.gold = s.gold.checked_sub(pay)?;
    s.take_items(&deliver)?;
    let mut ev = Vec::new();
    if !deliver.is_empty() {
        ev.push(Event::ItemsConsumed {
            sink: Sink::QuestDelivery,
            items: deliver,
        });
    }
    if pay > Gold::ZERO {
        ev.push(Event::GoldSpent {
            sink: Sink::QuestPayment,
            amount: pay,
        });
    }

    let r = &q.rewards;
    s.gold = s.gold.checked_add(r.gold)?;
    s.give_items(&r.items)?;
    if r.gold > Gold::ZERO {
        ev.push(Event::GoldGained {
            source: Source::QuestReward,
            amount: r.gold,
        });
    }
    if !r.items.is_empty() {
        ev.push(Event::ItemsGained {
            source: Source::QuestReward,
            items: r.items.clone(),
        });
    }
    // Quest rewards ignore `max_instances` (D27).
    for e in &r.equipment {
        if !rules.equipment.contains_key(e) {
            return Err(ActionError::UnknownContent);
        }
        let instance = s.new_instance(e.clone(), 1, now);
        ev.push(Event::EquipmentGranted {
            instance,
            equipment: e.clone(),
        });
    }
    for (cat, xp) in &r.xp {
        grant_xp(s, rules, cat, *xp, &mut ev);
    }

    s.quests.open.remove(key);
    s.quests.claimed.insert(key.clone());
    ev.push(Event::QuestCompleted { quest: key.clone() });
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::QuestUnlock;
    use crate::test_fixture::{k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn roots_open_at_start_and_children_after_claim() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        assert!(s.quests.open.contains_key(&k("q.one")));
        assert!(!s.quests.open.contains_key(&k("q.two")));
        assert_eq!(
            claim(&mut s, &r, ts(0), &k("q.two")),
            Err(ActionError::QuestLocked)
        );
        assert_eq!(
            claim(&mut s, &r, ts(0), &k("q.one")),
            Err(ActionError::ObjectiveIncomplete)
        );
        s.bump_stat("crafted:pick", 1);
        let ev = refresh(&mut s, &r, ts(1));
        assert_eq!(ev, vec![Event::QuestReady { quest: k("q.one") }]);
        assert_eq!(refresh(&mut s, &r, ts(2)), vec![]);
        claim(&mut s, &r, ts(2), &k("q.one")).unwrap();
        assert_eq!(s.gold.get(), 110);
        assert_eq!(s.xp[&k("mining")], 5);
        assert_eq!(
            claim(&mut s, &r, ts(2), &k("q.one")),
            Err(ActionError::QuestAlreadyClaimed)
        );
        let ev = refresh(&mut s, &r, ts(3));
        assert!(ev.contains(&Event::QuestUnlocked { quest: k("q.two") }));
        assert_eq!(s.quests.open[&k("q.two")].unlocked_at, ts(3));
        assert_eq!(
            claim(&mut s, &r, ts(0), &k("nope")),
            Err(ActionError::UnknownContent)
        );
    }

    #[test]
    fn since_unlock_counts_from_opening_and_lifetime_from_ever() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.bump_stat("produced:ore", 50);
        s.quests.claimed.insert(k("q.one"));
        refresh(&mut s, &r, ts(1));
        // q.two is since_unlock: 50 ore made before it opened don't count.
        assert_eq!(progress(&s, &r, &k("q.two")), vec![(0, 5)]);
        s.bump_stat("produced:ore", 5);
        assert_eq!(progress(&s, &r, &k("q.two")), vec![(5, 5)]);
        // side.sell is lifetime.
        s.bump_stat("sold:ore", 7);
        assert_eq!(progress(&s, &r, &k("side.sell")), vec![(7, 2)]);
        // A since_unlock quest that isn't open yet shows 0.
        s.bump_stat("produced:relic", 3);
        assert_eq!(progress(&s, &r, &k("side.relic")), vec![(0, 1)]);
        assert_eq!(progress(&s, &r, &k("nope")), vec![]);
    }

    #[test]
    fn deliver_and_pay_goals_are_paid_on_claim() {
        let mut r = rules();
        r.quests
            .get_mut(&k("side.pay"))
            .unwrap()
            .objectives
            .push(Objective::DeliverItems {
                items: [(k("ore"), 4)].into_iter().collect(),
            });
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        assert_eq!(progress(&s, &r, &k("side.pay")), vec![(10, 10), (4, 4)]);
        let ev = claim(&mut s, &r, ts(0), &k("side.pay")).unwrap();
        assert!(ev.iter().any(|e| matches!(e, Event::GoldSpent { .. })));
        assert!(ev.iter().any(|e| matches!(e, Event::ItemsConsumed { .. })));
        assert_eq!((s.gold.get(), s.qty(&k("ore"))), (91, 6));
    }

    #[test]
    fn unlock_by_level_and_any_of() {
        let mut r = rules();
        r.quests.get_mut(&k("side.level")).unwrap().unlock = QuestUnlock {
            quests: vec![],
            any_of: vec![k("side.rat"), k("side.eat")],
            level: [(k("cooking"), 2)].into_iter().collect(),
        };
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        assert!(!s.quests.open.contains_key(&k("side.level")));
        s.quests.claimed.insert(k("side.eat"));
        refresh(&mut s, &r, ts(0));
        assert!(!s.quests.open.contains_key(&k("side.level")));
        s.xp.insert(k("cooking"), 10);
        refresh(&mut s, &r, ts(0));
        assert!(s.quests.open.contains_key(&k("side.level")));
        assert_eq!(progress(&s, &r, &k("side.level")), vec![(1, 2)]);

        let pick = s.new_instance(k("pick"), 1, ts(0));
        assert_eq!(progress(&s, &r, &k("side.upgrade")), vec![(0, 1)]);
        s.equipment.get_mut(&pick).unwrap().upgrade_level = 1;
        assert!(goals_met(&s, &r, &k("side.upgrade")));
    }

    #[test]
    fn patches_and_removals_apply_at_once() {
        let mut r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.quests.claimed.insert(k("q.one"));
        refresh(&mut s, &r, ts(0));
        s.bump_stat("produced:bar", 9);
        // Patch q.two's goal to bars: the new stat's baseline is taken when first seen.
        r.quests.get_mut(&k("q.two")).unwrap().objectives = vec![Objective::ProduceItems {
            item: k("bar"),
            qty: 1,
        }];
        refresh(&mut s, &r, ts(5));
        assert_eq!(progress(&s, &r, &k("q.two")), vec![(0, 1)]);
        // Remove a quest from content: its open entry goes away.
        r.quests.remove(&k("side.rat"));
        refresh(&mut s, &r, ts(6));
        assert!(!s.quests.open.contains_key(&k("side.rat")));
    }

    #[test]
    fn ready_follows_goals_and_empty_quests_never_complete() {
        let mut r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        // side.pay (pay 10 gold) is ready from the start.
        assert!(s.quests.open[&k("side.pay")].ready);
        s.gold = Gold::ZERO;
        assert_eq!(refresh(&mut s, &r, ts(1)), vec![]);
        assert!(!s.quests.open[&k("side.pay")].ready);
        s.gold = Gold::new(10).unwrap();
        assert_eq!(
            refresh(&mut s, &r, ts(2)),
            vec![Event::QuestReady {
                quest: k("side.pay")
            }]
        );
        r.quests.get_mut(&k("side.pay")).unwrap().objectives.clear();
        assert!(!goals_met(&s, &r, &k("side.pay")));
        assert_eq!(
            claim(&mut s, &r, ts(3), &k("side.pay")),
            Err(ActionError::ObjectiveIncomplete)
        );
    }

    #[test]
    fn unknown_reward_equipment_fails() {
        let mut r = rules();
        r.quests.get_mut(&k("q.one")).unwrap().rewards.equipment = vec![k("ghost")];
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.bump_stat("crafted:pick", 1);
        assert_eq!(
            claim(&mut s, &r, ts(0), &k("q.one")),
            Err(ActionError::UnknownContent)
        );
    }
}
