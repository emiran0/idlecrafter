//! Quests (GAME_DESIGN §8): accept, turn in, rewards, and main-chain auto-accept.

use crate::events::{Event, Sink, Source};
use crate::progression::grant_xp;
use crate::rules::{Objective, Quest, Rules};
use crate::state::PlayerState;
use crate::types::Timestamp;
use crate::{ActionError, ContentKey, Gold};

/// Not active or done, every `requires` done, and — when other quests chain to it through
/// `next` — at least one of those done. Chains link by `next`, so without the last check any
/// quest in a chain could be taken out of order.
fn available(s: &PlayerState, rules: &Rules, q: &Quest, key: &ContentKey) -> bool {
    let done = |k: &ContentKey| s.quests.completed.contains(k);
    let mut preds = rules
        .quests
        .iter()
        .filter(|(_, p)| p.next.as_ref() == Some(key))
        .map(|(k, _)| k)
        .peekable();
    !s.quests.active.contains_key(key)
        && !done(key)
        && q.requires.iter().all(done)
        && (preds.peek().is_none() || preds.any(done))
}

/// Progress a quest starts with. A `craft_items` objective for equipment counts the instances
/// already owned, so owning the maximum number before the quest arrives can't softlock it
/// (D30). Everything else starts at 0 (counted from acceptance).
pub fn initial_progress(s: &PlayerState, rules: &Rules, q: &Quest) -> u64 {
    match &q.objective {
        Objective::CraftItems { item, qty } if rules.equipment.contains_key(item) => {
            u64::try_from(s.count_instances(item))
                .unwrap_or(u64::MAX)
                .min(*qty)
        }
        _ => 0,
    }
}

fn active_side(s: &PlayerState, rules: &Rules) -> usize {
    s.quests
        .active
        .keys()
        .filter(|k| rules.quests.get(*k).is_some_and(|q| !rules.is_main(q)))
        .count()
}

pub fn accept(
    s: &mut PlayerState,
    rules: &Rules,
    key: &ContentKey,
) -> Result<Vec<Event>, ActionError> {
    let q = rules.quests.get(key).ok_or(ActionError::UnknownContent)?;
    // Main-chain quests only arrive by auto-accept (GAME_DESIGN §8).
    if rules.is_main(q) || !available(s, rules, q, key) {
        return Err(ActionError::QuestNotAvailable);
    }
    let limit = usize::try_from(rules.config.quests_max_active).unwrap_or(usize::MAX);
    if !rules.is_main(q) && active_side(s, rules) >= limit {
        return Err(ActionError::QuestLimit);
    }
    let progress = initial_progress(s, rules, q);
    s.quests.active.insert(key.clone(), progress);
    Ok(vec![Event::QuestAccepted { quest: key.clone() }])
}

/// Whether the objective of an active quest is met right now.
pub fn objective_met(s: &PlayerState, rules: &Rules, q: &Quest, progress: u64) -> bool {
    if let Some(target) = q.objective.counted_target() {
        return progress >= target;
    }
    match &q.objective {
        Objective::DeliverItems { items } => s.has_items(items),
        Objective::ReachLevel { category, level } => s.level(rules, category) >= *level,
        Objective::PayGold { gold } => s.gold >= *gold,
        Objective::UpgradeEquipment { equipment, level } => s
            .equipment
            .values()
            .any(|i| &i.key == equipment && i.upgrade_level >= *level),
        _ => false,
    }
}

pub fn turn_in(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    key: &ContentKey,
) -> Result<Vec<Event>, ActionError> {
    let q = rules.quests.get(key).ok_or(ActionError::UnknownContent)?;
    let progress = *s
        .quests
        .active
        .get(key)
        .ok_or(ActionError::QuestNotActive)?;
    if !objective_met(s, rules, q, progress) {
        return Err(ActionError::ObjectiveIncomplete);
    }
    let mut ev = Vec::new();
    match &q.objective {
        Objective::DeliverItems { items } => {
            s.take_items(items)?;
            ev.push(Event::ItemsConsumed {
                sink: Sink::QuestDelivery,
                items: items.clone(),
            });
        }
        Objective::PayGold { gold } => {
            s.gold = s.gold.checked_sub(*gold)?;
            ev.push(Event::GoldSpent {
                sink: Sink::QuestPayment,
                amount: *gold,
            });
        }
        _ => {}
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

    s.quests.active.remove(key);
    s.quests.completed.insert(key.clone());
    ev.push(Event::QuestCompleted { quest: key.clone() });

    if let Some(next) = &q.next
        && let Some(nq) = rules.quests.get(next)
        && rules.is_main(nq)
        && available(s, rules, nq, next)
    {
        let progress = initial_progress(s, rules, nq);
        s.quests.active.insert(next.clone(), progress);
        ev.push(Event::QuestAccepted {
            quest: next.clone(),
        });
    }
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixture::{k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn main_chain_rewards_and_auto_accept() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        assert_eq!(
            turn_in(&mut s, &r, ts(0), &k("q.one")),
            Err(ActionError::ObjectiveIncomplete)
        );
        s.quests.active.insert(k("q.one"), 1);
        let ev = turn_in(&mut s, &r, ts(0), &k("q.one")).unwrap();
        assert!(ev.contains(&Event::QuestAccepted { quest: k("q.two") }));
        assert_eq!(s.gold.get(), 110);
        assert_eq!(s.xp[&k("mining")], 5);
        s.quests.active.insert(k("q.two"), 5);
        let ev = turn_in(&mut s, &r, ts(0), &k("q.two")).unwrap();
        assert!(
            ev.iter()
                .any(|e| matches!(e, Event::EquipmentGranted { .. }))
        );
        assert_eq!(s.qty(&k("relic")), 1);
        // q.three: deliver 3 ore.
        let ev = turn_in(&mut s, &r, ts(0), &k("q.three")).unwrap();
        assert!(ev.iter().any(|e| matches!(e, Event::ItemsConsumed { .. })));
        assert_eq!(s.qty(&k("ore")), 7);
        assert_eq!(
            turn_in(&mut s, &r, ts(0), &k("q.three")),
            Err(ActionError::QuestNotActive)
        );
        assert_eq!(
            accept(&mut s, &r, &k("q.three")),
            Err(ActionError::QuestNotAvailable)
        );
    }

    #[test]
    fn chains_are_taken_in_order() {
        let mut r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        // Main-chain quests can't be accepted by hand, even ones with no `requires`.
        assert_eq!(
            accept(&mut s, &r, &k("q.two")),
            Err(ActionError::QuestNotAvailable)
        );
        // A side chain: side.sell → side.rat. side.rat waits for side.sell.
        r.quests.get_mut(&k("side.sell")).unwrap().next = Some(k("side.rat"));
        assert_eq!(
            accept(&mut s, &r, &k("side.rat")),
            Err(ActionError::QuestNotAvailable)
        );
        s.quests.completed.insert(k("side.sell"));
        accept(&mut s, &r, &k("side.rat")).unwrap();
    }

    #[test]
    fn side_quest_limit_and_state_objectives() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        assert_eq!(
            accept(&mut s, &r, &k("nope")),
            Err(ActionError::UnknownContent)
        );
        assert_eq!(
            accept(&mut s, &r, &k("side.smelt")),
            Err(ActionError::QuestNotAvailable)
        );
        accept(&mut s, &r, &k("side.pay")).unwrap();
        assert_eq!(
            accept(&mut s, &r, &k("side.level")),
            Err(ActionError::QuestLimit)
        );
        let ev = turn_in(&mut s, &r, ts(0), &k("side.pay")).unwrap();
        assert!(ev.iter().any(|e| matches!(e, Event::GoldSpent { .. })));
        assert_eq!(s.gold.get(), 91);

        accept(&mut s, &r, &k("side.level")).unwrap();
        assert_eq!(
            turn_in(&mut s, &r, ts(0), &k("side.level")),
            Err(ActionError::ObjectiveIncomplete)
        );
        s.xp.insert(k("mining"), 10);
        turn_in(&mut s, &r, ts(0), &k("side.level")).unwrap();

        accept(&mut s, &r, &k("side.upgrade")).unwrap();
        let pick = s.new_instance(k("pick"), 1, ts(0));
        let q = &r.quests[&k("side.upgrade")];
        assert!(!objective_met(&s, &r, q, 0));
        s.equipment.get_mut(&pick).unwrap().upgrade_level = 1;
        assert!(objective_met(&s, &r, q, 0));
        turn_in(&mut s, &r, ts(0), &k("side.upgrade")).unwrap();

        accept(&mut s, &r, &k("side.sell")).unwrap();
        s.quests.active.insert(k("side.sell"), 2);
        turn_in(&mut s, &r, ts(0), &k("side.sell")).unwrap();
        assert_eq!(s.quests.completed.len(), 4);
    }

    #[test]
    fn owned_equipment_counts_for_craft_quests() {
        let mut r = rules();
        r.quests.get_mut(&k("side.smelt")).unwrap().objective = Objective::CraftItems {
            item: k("sword"),
            qty: 2,
        };
        r.quests.get_mut(&k("side.smelt")).unwrap().requires.clear();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        for _ in 0..3 {
            s.new_instance(k("sword"), 1, ts(0));
        }
        accept(&mut s, &r, &k("side.smelt")).unwrap();
        assert_eq!(s.quests.active[&k("side.smelt")], 2);
        turn_in(&mut s, &r, ts(0), &k("side.smelt")).unwrap();
    }

    #[test]
    fn unknown_reward_equipment_fails() {
        let mut r = rules();
        r.quests.get_mut(&k("q.one")).unwrap().rewards.equipment = vec![k("ghost")];
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.quests.active.insert(k("q.one"), 1);
        assert_eq!(
            turn_in(&mut s, &r, ts(0), &k("q.one")),
            Err(ActionError::UnknownContent)
        );
    }
}
