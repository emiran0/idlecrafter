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
    Claim(&'static str),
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
    "side.relic",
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
        3 => quest.prop_map(Step::Claim),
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
        Step::Claim(q) => Action::ClaimQuest { quest: key(q) },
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

// ---------- market conservation (Phase 7, D40) ----------

use crate::Gold;
use crate::actions::market::{InstanceSnapshot, split};

#[derive(Debug, Clone)]
enum MStep {
    List(usize, &'static str, u64, i64),
    ListInstance(usize, usize, i64),
    Buy(usize, usize, u64),
    Cancel(usize),
    Expire(usize),
    Collect(usize),
}

const PLAYERS: usize = 3;

fn mstep() -> impl Strategy<Value = MStep> {
    let p = 0..PLAYERS;
    prop_oneof![
        4 => (p.clone(), prop::sample::select(vec!["ore", "bar", "meal", "relic"]), 0u64..40, 0i64..60)
            .prop_map(|(p, i, q, c)| MStep::List(p, i, q, c)),
        1 => (p.clone(), 0usize..4, 1i64..200).prop_map(|(p, i, c)| MStep::ListInstance(p, i, c)),
        5 => (p.clone(), 0usize..12, 0u64..15).prop_map(|(p, l, q)| MStep::Buy(p, l, q)),
        1 => (0usize..12).prop_map(MStep::Cancel),
        1 => (0usize..12).prop_map(MStep::Expire),
        2 => p.prop_map(MStep::Collect),
    ]
}

/// The database side of the market, as the API keeps it.
#[derive(Debug, Clone)]
struct Listing {
    seller: usize,
    item: Option<ContentKey>,
    instance: Option<InstanceSnapshot>,
    remaining: u64,
    unit_price: Gold,
    open: bool,
}

#[derive(Debug, Default)]
struct Book {
    listings: Vec<Listing>,
    proceeds: [i128; PLAYERS],
    returned_items: [BTreeMap<ContentKey, u64>; PLAYERS],
    returned_instances: [Vec<InstanceSnapshot>; PLAYERS],
    fees: i128,
}

fn gold_total(ps: &[PlayerState], book: &Book) -> i128 {
    ps.iter().map(|s| i128::from(s.gold.get())).sum::<i128>()
        + book.proceeds.iter().sum::<i128>()
        + book.fees
}

fn item_totals(ps: &[PlayerState], book: &Book) -> BTreeMap<ContentKey, u64> {
    let mut t = BTreeMap::new();
    for s in ps {
        for (k, q) in &s.inventory {
            *t.entry(k.clone()).or_insert(0) += q.get();
        }
    }
    for l in book.listings.iter().filter(|l| l.open) {
        if let Some(i) = &l.item {
            *t.entry(i.clone()).or_insert(0) += l.remaining;
        }
    }
    for r in &book.returned_items {
        for (k, q) in r {
            *t.entry(k.clone()).or_insert(0) += *q;
        }
    }
    t
}

fn instance_total(ps: &[PlayerState], book: &Book) -> usize {
    ps.iter().map(|s| s.equipment.len()).sum::<usize>()
        + book
            .listings
            .iter()
            .filter(|l| l.open && l.instance.is_some())
            .count()
        + book.returned_instances.iter().map(Vec::len).sum::<usize>()
}

/// Applies `action` to player `p`, checking its ledger; the outcome if it was accepted.
fn act(r: &Rules, ps: &mut [PlayerState], p: usize, action: &Action) -> Option<crate::Outcome> {
    let now = Timestamp::from_unix(0);
    let before = ps[p].clone();
    let mut settled = before.clone();
    let settle_events = catch_up(&mut settled, r, now);
    match apply(&mut ps[p], r, now, action) {
        Ok(out) => {
            check_conservation(&before, &ps[p], &out.events);
            Some(out)
        }
        Err(e) => {
            // A refused action leaves only the settle behind.
            assert_eq!(ps[p], settled, "{e:?} changed state");
            check_conservation(&before, &ps[p], &settle_events);
            None
        }
    }
}

fn close(book: &mut Book, li: usize) {
    let Some(l) = book.listings.get_mut(li).filter(|l| l.open) else {
        return;
    };
    l.open = false;
    let seller = l.seller;
    if let Some(i) = l.item.clone() {
        *book.returned_items[seller].entry(i).or_insert(0) += l.remaining;
    }
    if let Some(snap) = l.instance.clone() {
        book.returned_instances[seller].push(snap);
    }
    l.remaining = 0;
}

#[allow(clippy::too_many_lines)]
fn run_market(r: &Rules, steps: &[MStep]) {
    let mut ps: Vec<PlayerState> = (0..PLAYERS)
        .map(|i| {
            let mut s = rich_player(r);
            s.seed = 100 + i as u64;
            s.gold = Gold::new(5_000).unwrap();
            s
        })
        .collect();
    let mut book = Book::default();
    let gold0 = gold_total(&ps, &book);
    let items0 = item_totals(&ps, &book);
    let inst0 = instance_total(&ps, &book);

    for st in steps {
        match st {
            MStep::List(p, item, qty, price) => {
                let Ok(unit_price) = Gold::new(*price) else {
                    continue;
                };
                let action = Action::ListItems {
                    item: k(item),
                    qty: *qty,
                    unit_price,
                };
                let ok = act(r, &mut ps, *p, &action).is_some();
                assert!(!(ok && *item == "relic"), "untradable listed");
                if ok {
                    book.listings.push(Listing {
                        seller: *p,
                        item: Some(k(item)),
                        instance: None,
                        remaining: *qty,
                        unit_price,
                        open: true,
                    });
                }
            }
            MStep::ListInstance(p, i, price) => {
                let instance = nth_instance(&ps[*p], *i);
                let price = Gold::new(*price).unwrap();
                if let Some(out) = act(r, &mut ps, *p, &Action::ListInstance { instance, price }) {
                    let snap = out.events.iter().find_map(|e| match e {
                        Event::InstanceListed {
                            equipment,
                            tier,
                            upgrade_level,
                            ..
                        } => Some(InstanceSnapshot {
                            equipment: equipment.clone(),
                            tier: *tier,
                            upgrade_level: *upgrade_level,
                        }),
                        _ => None,
                    });
                    book.listings.push(Listing {
                        seller: *p,
                        item: None,
                        instance: Some(snap.expect("listed event")),
                        remaining: 1,
                        unit_price: price,
                        open: true,
                    });
                }
            }
            MStep::Buy(b, li, qty) => {
                let Some(l) = book.listings.get(*li).cloned() else {
                    continue;
                };
                // The API refuses these before the engine runs.
                if !l.open || l.seller == *b || *qty == 0 || *qty > l.remaining {
                    continue;
                }
                let action = match (&l.item, &l.instance) {
                    (Some(item), _) => Action::BuyItems {
                        item: item.clone(),
                        qty: *qty,
                        unit_price: l.unit_price,
                    },
                    (None, Some(snap)) => Action::BuyInstance {
                        snapshot: snap.clone(),
                        price: l.unit_price,
                    },
                    _ => unreachable!(),
                };
                let qty = if l.instance.is_some() { 1 } else { *qty };
                if act(r, &mut ps, *b, &action).is_some() {
                    let total = l
                        .unit_price
                        .checked_mul(i64::try_from(qty).unwrap())
                        .unwrap();
                    let (fee, proceeds) = split(r, total).unwrap();
                    assert!(fee <= total && fee >= Gold::ZERO);
                    book.proceeds[l.seller] += i128::from(proceeds.get());
                    book.fees += i128::from(fee.get());
                    let lm = &mut book.listings[*li];
                    lm.remaining -= qty;
                    if lm.remaining == 0 {
                        lm.open = false;
                    }
                }
            }
            MStep::Cancel(li) | MStep::Expire(li) => close(&mut book, *li),
            MStep::Collect(p) => {
                let proceeds = Gold::new(i64::try_from(book.proceeds[*p]).unwrap()).unwrap();
                let action = Action::MarketCollect {
                    proceeds,
                    items: book.returned_items[*p].clone(),
                    instances: book.returned_instances[*p].clone(),
                };
                if act(r, &mut ps, *p, &action).is_some() {
                    book.proceeds[*p] = 0;
                    book.returned_items[*p].clear();
                    book.returned_instances[*p].clear();
                }
            }
        }
        assert_eq!(
            gold_total(&ps, &book),
            gold0,
            "gold is conserved (fees included)"
        );
        assert_eq!(
            item_totals(&ps, &book),
            items0,
            "items are conserved (escrow included)"
        );
        assert_eq!(instance_total(&ps, &book), inst0, "instances are conserved");
        assert!(ps.iter().all(|s| s.inventory.values().all(|q| q.get() > 0)));
    }
    // Everything can always be paid out: close every listing and collect.
    for li in 0..book.listings.len() {
        close(&mut book, li);
    }
    for p in 0..PLAYERS {
        let proceeds = Gold::new(i64::try_from(book.proceeds[p]).unwrap()).unwrap();
        let action = Action::MarketCollect {
            proceeds,
            items: book.returned_items[p].clone(),
            instances: book.returned_instances[p].clone(),
        };
        assert!(act(r, &mut ps, p, &action).is_some(), "collect never fails");
        book.proceeds[p] = 0;
        book.returned_items[p].clear();
        book.returned_instances[p].clear();
    }
    let players_gold: i128 = ps.iter().map(|s| i128::from(s.gold.get())).sum();
    assert_eq!(
        players_gold + book.fees,
        gold0,
        "only fees leave the economy"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// Listing, buying, cancelling, expiring and collecting conserve gold (minus fees),
    /// items and instances; untradables never list; refused steps change nothing.
    #[test]
    fn market_conserves(steps in prop::collection::vec(mstep(), 1..80)) {
        run_market(&rules(), &steps);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, ..ProptestConfig::default() })]

    /// An operator grant followed by the matching revocation leaves the player as it was, and
    /// the ledger of each matches what it moved (D47). Revocations never go below zero.
    #[test]
    fn adjust_round_trips(
        gold in 0i64..1_000_000,
        qtys in prop::collection::vec(1u64..1_000, ITEMS.len()),
        extra in 1u64..1_000,
    ) {
        use crate::actions::admin::Adjustment;
        let r = rules();
        let now = Timestamp::from_unix(0);
        let mut s = PlayerState::new(&r, 7, now).unwrap();
        let before = s.clone();
        let items: BTreeMap<ContentKey, u64> =
            ITEMS.iter().zip(&qtys).map(|(i, q)| (k(i), *q)).collect();
        let g = Gold::new(gold).unwrap();
        let grant = Action::Adjust { adjustment: Adjustment {
            gold_in: g, give: items.clone(), ..Adjustment::default() } };
        let out = apply(&mut s, &r, now, &grant).unwrap();
        let l = Ledger::of(&out.events);
        prop_assert_eq!(l.gold, i128::from(gold));
        prop_assert_eq!(l.items.values().sum::<i128>(), qtys.iter().map(|q| i128::from(*q)).sum());

        let mut too_much = items.clone();
        if let Some(q) = too_much.get_mut(&k(ITEMS[0])) {
            *q += before.qty(&k(ITEMS[0])) + extra;
        }
        let snapshot = s.clone();
        let over = Action::Adjust { adjustment: Adjustment {
            take: too_much, ..Adjustment::default() } };
        prop_assert_eq!(apply(&mut s, &r, now, &over).err(), Some(ActionError::InsufficientItems));
        prop_assert_eq!(&s, &snapshot);

        let revoke = Action::Adjust { adjustment: Adjustment {
            gold_out: g, take: items, ..Adjustment::default() } };
        apply(&mut s, &r, now, &revoke).unwrap();
        prop_assert_eq!(s, before);
    }
}
