//! Property tests for the invariants in GAME_DESIGN §14, on the fixture rules.

use std::collections::BTreeMap;

use proptest::prelude::*;

use crate::events::Ledger;
use crate::rules::Rules;
use crate::settle::settle;
use crate::test_fixture::{k, rules};
use crate::types::{InstanceId, Timestamp};
use crate::{Action, ActionError, ContentKey, Event, PlayerState, apply, catch_up};

/// An action template; instance ids are picked from the live state by index.
#[derive(Debug, Clone)]
enum Step {
    Wait(i64),
    Craft(&'static str, u32, usize),
    Queue(&'static str, u64),
    Cancel(usize),
    Enable(usize, bool),
    Equip(usize),
    Unequip,
    Upgrade(usize),
    Use(&'static str, u64),
    Sell(&'static str, u64),
    Fight(&'static str, &'static str, u64),
    Accept(&'static str),
    TurnIn(&'static str),
}

const ITEMS: [&str; 6] = ["ore", "bar", "meal", "potion", "relic", "pelt"];
const QUESTS: [&str; 11] = [
    "q.one",
    "q.two",
    "q.three",
    "side.sell",
    "side.rat",
    "side.level",
    "side.pay",
    "side.upgrade",
    "side.clear",
    "side.eat",
    "side.smelt",
];

fn step() -> impl Strategy<Value = Step> {
    let item = prop::sample::select(ITEMS.to_vec());
    let quest = prop::sample::select(QUESTS.to_vec());
    prop_oneof![
        3 => (0i64..4_000).prop_map(Step::Wait),
        2 => (prop::sample::select(vec!["pick", "sword", "furnace", "helm"]), 1u32..3, 0usize..8)
            .prop_map(|(e, t, i)| Step::Craft(e, t, i)),
        2 => (prop::sample::select(vec!["smelt", "cook", "feast"]), 0u64..6)
            .prop_map(|(r, n)| Step::Queue(r, n)),
        1 => (0usize..4).prop_map(Step::Cancel),
        2 => (0usize..8, any::<bool>()).prop_map(|(i, b)| Step::Enable(i, b)),
        1 => (0usize..8).prop_map(Step::Equip),
        1 => Just(Step::Unequip),
        1 => (0usize..8).prop_map(Step::Upgrade),
        2 => (item.clone(), 0u64..4).prop_map(|(i, n)| Step::Use(i, n)),
        2 => (item, 0u64..30).prop_map(|(i, n)| Step::Sell(i, n)),
        3 => (prop::sample::select(vec!["forest", "cave"]),
              prop::sample::select(vec!["normal", "hard"]), any::<u64>())
            .prop_map(|(b, d, s)| Step::Fight(b, d, s)),
        1 => quest.clone().prop_map(Step::Accept),
        2 => quest.prop_map(Step::TurnIn),
    ]
}

fn nth_instance(s: &PlayerState, i: usize) -> InstanceId {
    s.equipment
        .keys()
        .nth(i % s.equipment.len().max(1))
        .copied()
        .unwrap_or(InstanceId(0))
}

fn to_action(s: &PlayerState, step: &Step) -> Option<Action> {
    let key = |x: &str| k(x);
    let furnace = s
        .equipment
        .iter()
        .find(|(_, i)| i.key.as_str() == "furnace")
        .map(|(id, _)| *id);
    Some(match step {
        Step::Wait(_) => return None,
        Step::Craft(e, t, i) => Action::CraftEquipment {
            equipment: key(e),
            tier: *t,
            instance: Some(nth_instance(s, *i)),
        },
        Step::Queue(r, n) => Action::QueueRecipe {
            station: furnace.unwrap_or(InstanceId(0)),
            recipe: key(r),
            count: *n,
        },
        Step::Cancel(i) => {
            let st = furnace.unwrap_or(InstanceId(0));
            let job = s
                .equipment
                .get(&st)
                .and_then(|f| f.queue.get(*i))
                .map_or(InstanceId(0), |j| j.id);
            Action::CancelJob { station: st, job }
        }
        Step::Enable(i, b) => Action::SetEnabled {
            instance: nth_instance(s, *i),
            enabled: *b,
        },
        Step::Equip(i) => Action::Equip {
            instance: nth_instance(s, *i),
        },
        Step::Unequip => Action::Unequip {
            slot: "weapon".into(),
        },
        Step::Upgrade(i) => Action::Upgrade {
            instance: nth_instance(s, *i),
        },
        Step::Use(i, n) => Action::UseItem {
            item: key(i),
            qty: *n,
        },
        Step::Sell(i, n) => Action::Sell {
            item: key(i),
            qty: *n,
        },
        Step::Fight(b, d, seed) => Action::Fight {
            biome: key(b),
            difficulty: key(d),
            seed: *seed,
        },
        Step::Accept(q) => Action::AcceptQuest { quest: key(q) },
        Step::TurnIn(q) => Action::TurnInQuest { quest: key(q) },
    })
}

/// A player with enough stuff that most random actions do something.
fn rich_player(r: &Rules) -> PlayerState {
    let t0 = Timestamp::from_unix(0);
    let mut s = PlayerState::new(r, 7, t0).unwrap();
    for (item, q) in [
        ("ore", 300),
        ("bar", 40),
        ("meal", 6),
        ("potion", 2),
        ("relic", 2),
    ] {
        s.add_item(&k(item), q).unwrap();
    }
    s.new_instance(k("furnace"), 1, t0);
    s.xp.insert(k("mining"), 12);
    s
}

fn item_diff(a: &PlayerState, b: &PlayerState) -> BTreeMap<ContentKey, i128> {
    let mut d = BTreeMap::new();
    for key in a.inventory.keys().chain(b.inventory.keys()) {
        let v = i128::from(b.qty(key)) - i128::from(a.qty(key));
        if v != 0 {
            d.insert(key.clone(), v);
        }
    }
    d
}

fn check_conservation(before: &PlayerState, after: &PlayerState, events: &[Event]) {
    let l = Ledger::of(events);
    assert_eq!(
        i128::from(after.gold.get()) - i128::from(before.gold.get()),
        l.gold,
        "gold ledger"
    );
    assert_eq!(item_diff(before, after), l.items, "item ledger");
}

/// Runs a script; returns the final state and every event, checking invariants on the way.
fn run_script(r: &Rules, steps: &[Step]) -> (PlayerState, Vec<Event>) {
    let mut s = rich_player(r);
    let mut now = Timestamp::from_unix(0);
    let mut all = Vec::new();
    for st in steps {
        if let Step::Wait(dt) = st {
            now = Timestamp::from_unix(now.unix() + dt);
            continue;
        }
        let Some(action) = to_action(&s, st) else {
            continue;
        };
        let before = s.clone();
        let mut settled = before.clone();
        let settle_events = catch_up(&mut settled, r, now);
        match apply(&mut s, r, now, &action) {
            Ok(out) => {
                check_conservation(&before, &s, &out.events);
                if let Some(b) = &out.battle {
                    assert!(b.log.turns <= r.config.combat.max_turns);
                }
                all.extend(out.events);
            }
            Err(e) => {
                // A refused action leaves only the settle behind.
                assert_eq!(s, settled, "{e:?} changed state");
                check_conservation(&before, &s, &settle_events);
                all.extend(settle_events);
            }
        }
        assert!(s.energy <= r.config.energy_max);
        assert!(s.inventory.values().all(|q| q.get() > 0));
    }
    (s, all)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// Never negative, conservation of gold and items, refused actions are no-ops,
    /// battles end within max_turns.
    #[test]
    fn actions_keep_invariants(steps in prop::collection::vec(step(), 1..60)) {
        run_script(&rules(), &steps);
    }

    /// Same inputs (including fight seeds) ⇒ same state and events.
    #[test]
    fn deterministic(steps in prop::collection::vec(step(), 1..40)) {
        let r = rules();
        let a = run_script(&r, &steps);
        let b = run_script(&r, &steps);
        prop_assert_eq!(a, b);
    }

    /// `settle(t1); settle(t2) == settle(t2)` within the offline cap.
    #[test]
    fn settle_steps_equal_once(
        setup in prop::collection::vec(step(), 0..20),
        mut cuts in prop::collection::vec(0i64..3_600, 0..6),
        seed in any::<u64>(),
    ) {
        let mut r = rules();
        r.config.energy_regen_per_minute = 1;
        let (mut s, _) = run_script(&r, &setup);
        s.seed = seed;
        let start = s.last_settled_at;
        let end = Timestamp::from_unix(start.unix() + 3_600);
        cuts.sort_unstable();
        let mut once = s.clone();
        settle(&mut once, &r, end);
        for c in cuts {
            settle(&mut s, &r, Timestamp::from_unix(start.unix() + c));
        }
        settle(&mut s, &r, end);
        prop_assert_eq!(once, s);
    }
}

#[test]
fn refused_action_reports_error() {
    let r = rules();
    let mut s = rich_player(&r);
    let err = apply(
        &mut s,
        &r,
        Timestamp::from_unix(0),
        &Action::Sell {
            item: k("relic"),
            qty: 1,
        },
    );
    assert_eq!(err, Err(ActionError::Untradable));
}
