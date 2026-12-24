//! Settle on read (ARCHITECTURE §1.4, GAME_DESIGN §3–§6): catch a player up to `now`.
//!
//! Producer ticks and station units are processed in one timeline ordered by
//! `(time, kind, instance)`, because they share the inventory (inputs, storage caps). Each tick
//! rolls with its own `(slot_seed, tick_index)` RNG, so settling in steps gives exactly the same
//! state as settling once — as long as every step stays within the offline cap.
//!
//! Producers and passive energy regen stop at `last_settled_at + offline_cap`; the time after
//! that is dropped. Station jobs were paid for up front, so they always run to `now` (D27).

use std::collections::BTreeMap;

use crate::ContentKey;
use crate::events::{Event, Sink};
use crate::modifiers::{Ctx, factor};
use crate::num;
use crate::progression::grant_xp;
use crate::rng::GameRng;
use crate::rules::{Equipment, ModifierStat, ProducerOutput, Rules};
use crate::state::{ActiveEffect, PlayerState, ProducerClock};
use crate::types::{InstanceId, QtyMap, Quantity, Timestamp};

#[derive(Default)]
struct Totals {
    produced: BTreeMap<(InstanceId, ContentKey), u64>,
    consumed: QtyMap,
    crafted: BTreeMap<(InstanceId, ContentKey, ContentKey), u64>,
    xp: BTreeMap<ContentKey, u64>,
}

impl Totals {
    fn xp(
        &mut self,
        rules: &Rules,
        state: &PlayerState,
        item: &ContentKey,
        qty: u64,
        t: Timestamp,
    ) {
        let Some(def) = rules.items.get(item) else {
            return;
        };
        if def.xp == 0 {
            return;
        }
        let ctx = Ctx {
            categories: [Some(&def.category), None],
            item: Some(item),
            ..Ctx::default()
        };
        let f = factor(rules, &state.effects, ModifierStat::XpGain, &ctx, t);
        let gained = num::floor_u64(num::f(def.xp.saturating_mul(qty)) * f);
        let e = self.xp.entry(def.category.clone()).or_default();
        *e = e.saturating_add(gained);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Tick,
    Unit,
}

/// Catches `state` up to `now` and returns what happened. A `now` at or before the last
/// settle is a no-op.
pub fn settle(state: &mut PlayerState, rules: &Rules, now: Timestamp) -> Vec<Event> {
    let mut out = Vec::new();
    if now <= state.last_settled_at {
        return out;
    }
    let limit = now.min(state.last_settled_at.plus(rules.config.offline_cap_secs));
    let skipped = now.since(limit);
    let mut totals = Totals::default();

    while let Some(((t, kind, id), after)) = next_event(state, limit, now) {
        match kind {
            Kind::Tick => tick(state, rules, id, t, &mut totals),
            Kind::Unit => units(state, rules, id, t, batch_end(id, after, now), &mut totals),
        }
    }

    if skipped > 0 {
        for inst in state.equipment.values_mut() {
            if let Some(c) = &mut inst.clock {
                c.next_tick_at = c.next_tick_at.plus(skipped);
            }
        }
    }
    regen_energy(state, rules, limit, skipped, &mut out);
    state.effects.retain(|e| e.expires_at > now);
    state.last_settled_at = now;

    for ((instance, item), qty) in totals.produced {
        out.push(Event::ItemProduced {
            instance,
            item,
            qty,
        });
    }
    if !totals.consumed.is_empty() {
        out.push(Event::ItemsConsumed {
            sink: Sink::ProducerInput,
            items: totals.consumed,
        });
    }
    for ((station, recipe, item), qty) in totals.crafted {
        out.push(Event::ItemCrafted {
            station,
            recipe,
            item,
            qty,
        });
    }
    for (cat, xp) in totals.xp {
        grant_xp(state, rules, &cat, xp, &mut out);
    }
    out
}

type EventKey = (Timestamp, Kind, InstanceId);

/// The earliest pending producer tick (≤ `limit`) or station unit (≤ `now`), and the earliest
/// event after it (from any other source), which bounds a batch of station units.
fn next_event(
    state: &PlayerState,
    limit: Timestamp,
    now: Timestamp,
) -> Option<(EventKey, Option<EventKey>)> {
    let mut best: Option<EventKey> = None;
    let mut second: Option<EventKey> = None;
    let mut push = |cand: EventKey| match best {
        Some(b) if cand >= b => second = Some(second.map_or(cand, |s| s.min(cand))),
        Some(b) => {
            second = Some(second.map_or(b, |s| s.min(b)));
            best = Some(cand);
        }
        None => best = Some(cand),
    };
    for (id, inst) in &state.equipment {
        if inst.enabled
            && let Some(c) = inst.clock
            && c.next_tick_at <= limit
        {
            push((c.next_tick_at, Kind::Tick, *id));
        }
        if let Some(job) = inst.queue.first() {
            let done_at = job.unit_started_at.plus(job.unit_seconds.max(1));
            if done_at <= now {
                push((done_at, Kind::Unit, *id));
            }
        }
    }
    best.map(|b| (b, second))
}

fn tick(state: &mut PlayerState, rules: &Rules, id: InstanceId, t: Timestamp, totals: &mut Totals) {
    let Some(inst) = state.equipment.get(&id) else {
        return;
    };
    let (key, tier, ready_at, slot_seed) =
        (inst.key.clone(), inst.tier, inst.ready_at, inst.slot_seed);
    let Some(clock) = inst.clock else {
        return;
    };
    let (Some(producer), Some(eq)) = (
        rules.producers.get(&(key.clone(), tier)),
        rules.equipment.get(&key),
    ) else {
        // No producer at this tier: stop ticking (the tool stays enabled but idle).
        if let Some(i) = state.equipment.get_mut(&id) {
            i.clock = None;
        }
        return;
    };

    // A roll without its inputs, or with no room for anything it makes, doesn't happen: it
    // costs nothing and finds nothing.
    let room = producer.outputs.iter().any(|o| {
        producer
            .storage_cap
            .is_none_or(|cap| state.qty(&o.item) < cap)
    });
    if t >= ready_at && room && state.take_items(&producer.inputs).is_ok() {
        for (k, q) in &producer.inputs {
            let e = totals.consumed.entry(k.clone()).or_default();
            *e = e.saturating_add(*q);
        }
        let mut rng = GameRng::new(slot_seed, clock.tick_index);
        for out in &producer.outputs {
            let p = output_chance(rules, &state.effects, &key, eq, out, t);
            if !rng.chance(p) {
                continue;
            }
            let have = state.qty(&out.item);
            let qty = match producer.storage_cap {
                Some(cap) => out.qty.min(cap.saturating_sub(have)),
                None => out.qty,
            };
            if qty == 0 || state.add_item(&out.item, qty).is_err() {
                continue;
            }
            let e = totals.produced.entry((id, out.item.clone())).or_default();
            *e = e.saturating_add(qty);
            totals.xp(rules, state, &out.item, qty, t);
        }
    }

    let dur = roll_seconds(rules, &state.effects, &key, tier, t).unwrap_or(1);
    if let Some(i) = state.equipment.get_mut(&id) {
        i.clock = Some(ProducerClock {
            next_tick_at: t.plus(dur),
            tick_index: clock.tick_index.saturating_add(1),
        });
    }
}

/// Seconds from a producer's roll at `t` to its next one, boosts included. `None` when the
/// equipment produces nothing at this tier.
pub fn roll_seconds(
    rules: &Rules,
    effects: &[ActiveEffect],
    key: &ContentKey,
    tier: u32,
    t: Timestamp,
) -> Option<u64> {
    let producer = rules.producers.get(&(key.clone(), tier))?;
    let eq = rules.equipment.get(key)?;
    let ctx = Ctx {
        categories: [eq.category.as_ref(), None],
        equipment: Some(key),
        ..Ctx::default()
    };
    let speed = factor(rules, effects, ModifierStat::TickSpeed, &ctx, t);
    Some(tick_duration(producer.tick_seconds, speed))
}

/// Chance that a roll at `t` makes this output, boosts included (1 or more: always).
fn output_chance(
    rules: &Rules,
    effects: &[ActiveEffect],
    key: &ContentKey,
    eq: &Equipment,
    out: &ProducerOutput,
    t: Timestamp,
) -> f64 {
    let ctx = Ctx {
        categories: [
            eq.category.as_ref(),
            rules.items.get(&out.item).map(|i| &i.category),
        ],
        equipment: Some(key),
        item: Some(&out.item),
        biome: None,
    };
    out.chance * factor(rules, effects, ModifierStat::ProductionChance, &ctx, t)
}

/// What a producer uses and makes per minute.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rates {
    pub uses: BTreeMap<ContentKey, f64>,
    /// The average, as rolls are random.
    pub makes: BTreeMap<ContentKey, f64>,
}

/// A producer's rates while nothing holds it back, boosts at `t` included. Empty when the
/// equipment produces nothing at this tier.
pub fn rates(
    rules: &Rules,
    effects: &[ActiveEffect],
    key: &ContentKey,
    tier: u32,
    t: Timestamp,
) -> Rates {
    let mut r = Rates::default();
    let (Some(producer), Some(eq), Some(seconds)) = (
        rules.producers.get(&(key.clone(), tier)),
        rules.equipment.get(key),
        roll_seconds(rules, effects, key, tier, t),
    ) else {
        return r;
    };
    let rolls = 60.0 / num::f(seconds);
    for (item, qty) in &producer.inputs {
        r.uses.insert(item.clone(), num::f(*qty) * rolls);
    }
    for out in &producer.outputs {
        let p = output_chance(rules, effects, key, eq, out, t).clamp(0.0, 1.0);
        *r.makes.entry(out.item.clone()).or_default() += p * num::f(out.qty) * rolls;
    }
    r
}

/// `tick_seconds / speed`, rounded up, at least 1 s. A speed of 0 stops nothing: it falls back
/// to the base duration.
pub fn tick_duration(seconds: u64, speed: f64) -> u64 {
    if speed <= 0.0 {
        return seconds.max(1);
    }
    num::ceil_u64(num::f(seconds) / speed).max(1)
}

/// Last completion time a batch of units on station `id` may use: up to `now`, and strictly
/// before the next other event in timeline order, so batching never reorders anything.
fn batch_end(id: InstanceId, after: Option<EventKey>, now: Timestamp) -> Timestamp {
    match after {
        Some((t, kind, other)) if t <= now => {
            if (Kind::Unit, id) < (kind, other) {
                t
            } else {
                Timestamp::from_unix(t.unix().saturating_sub(1))
            }
        }
        _ => now,
    }
}

/// Completes the head job's units that finish at `t`, `t + unit`, … up to `end`, in one batch
/// (station jobs aren't offline-capped, so a long absence can mean many units).
fn units(
    state: &mut PlayerState,
    rules: &Rules,
    id: InstanceId,
    t: Timestamp,
    end: Timestamp,
    totals: &mut Totals,
) {
    let Some(head) = state.equipment.get(&id).and_then(|i| i.queue.first()) else {
        return;
    };
    let unit = head.unit_seconds.max(1);
    let remaining = head.count.saturating_sub(head.done).max(1);
    let n = (end.since(t) / unit).saturating_add(1).min(remaining);
    let (recipe, outputs) = (head.recipe.clone(), head.outputs.clone());
    let last = t.plus((n - 1).saturating_mul(unit));

    for (item, qty) in &outputs {
        let want = qty.saturating_mul(n);
        // Outputs were checked to fit when queued; if the inventory filled up since, the
        // excess is dropped and the event reports what was really added.
        let room = Quantity::MAX.get().saturating_sub(state.qty(item));
        let added = want.min(room);
        if added == 0 || state.add_item(item, added).is_err() {
            continue;
        }
        let e = totals
            .crafted
            .entry((id, recipe.clone(), item.clone()))
            .or_default();
        *e = e.saturating_add(added);
        if added == want {
            for j in 0..n {
                totals.xp(rules, state, item, *qty, t.plus(j.saturating_mul(unit)));
            }
        } else {
            totals.xp(rules, state, item, added, last);
        }
    }
    let Some(inst) = state.equipment.get_mut(&id) else {
        return;
    };
    let finished = match inst.queue.first_mut() {
        Some(head) => {
            head.done = head.done.saturating_add(n);
            head.unit_started_at = last;
            head.done >= head.count
        }
        None => false,
    };
    if finished {
        inst.queue.remove(0);
        if let Some(next) = inst.queue.first_mut() {
            next.unit_started_at = last;
        }
    }
}

fn regen_energy(
    state: &mut PlayerState,
    rules: &Rules,
    limit: Timestamp,
    skipped: u64,
    out: &mut Vec<Event>,
) {
    let per_minute = u64::from(rules.config.energy_regen_per_minute);
    if per_minute == 0 {
        state.energy_anchor = limit.plus(skipped);
        return;
    }
    let minutes = limit.since(state.energy_anchor) / 60;
    state.energy_anchor = state.energy_anchor.plus(minutes * 60).plus(skipped);
    let max = rules.config.energy_max;
    let from = state.energy;
    let gained = u32::try_from(minutes.saturating_mul(per_minute)).unwrap_or(u32::MAX);
    let to = from.saturating_add(gained).min(max.max(from));
    if to != from {
        state.energy = to;
        out.push(Event::EnergyChanged {
            from,
            to,
            wasted: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Ledger;
    use crate::rules::{Modifier, Op, Target};
    use crate::state::Job;
    use crate::test_fixture::{k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn producer_ticks_and_matches_ledger() {
        let r = rules();
        let mut s = PlayerState::new(&r, 42, ts(0)).unwrap();
        let before = s.clone();
        let ev = settle(&mut s, &r, ts(3_600));
        let ledger = Ledger::of(&ev);
        let ore = ledger.items.get(&k("ore")).copied().unwrap_or(0);
        // 360 ticks (t = 10, 20, …, 3600) at 50 %.
        assert!(ore > 100 && ore < 260, "{ore}");
        assert_eq!(
            i128::from(s.qty(&k("ore"))) - i128::from(before.qty(&k("ore"))),
            ore
        );
        let clock = s.equipment.values().next().unwrap().clock.unwrap();
        assert_eq!(clock.tick_index, 360);
        assert_eq!(clock.next_tick_at, ts(3_610));
        assert!(s.xp.get(&k("mining")).copied().unwrap_or(0) > 0);
        assert_eq!(settle(&mut s, &r, ts(3_600)), vec![]);
        assert_eq!(settle(&mut s, &r, ts(10)), vec![]);
    }

    #[test]
    fn roll_seconds_is_the_gap_between_rolls() {
        let mut r = rules();
        let mut s = PlayerState::new(&r, 42, ts(0)).unwrap();
        let next = |s: &PlayerState| s.equipment.values().next().unwrap().clock.unwrap();
        let length = |r: &Rules, s: &PlayerState, t| {
            let tool = s.equipment.values().next().unwrap();
            roll_seconds(r, &s.effects, &tool.key, tool.tier, t)
        };
        let first = next(&s).next_tick_at;
        assert_eq!(length(&r, &s, first), Some(10));
        settle(&mut s, &r, first);
        assert_eq!(next(&s).next_tick_at, first.plus(10));

        // Boosted from here on: the roll at `second` starts a shorter one.
        let second = next(&s).next_tick_at;
        r.modifiers.push(Modifier {
            key: k("fast"),
            target: Target::Global,
            stat: ModifierStat::TickSpeed,
            op: Op::Mul,
            value: 2.0,
            from: second,
            until: second.plus(1_000),
        });
        assert_eq!(length(&r, &s, first), Some(10));
        assert_eq!(length(&r, &s, second), Some(5));
        settle(&mut s, &r, second);
        assert_eq!(next(&s).next_tick_at, second.plus(5));

        assert_eq!(roll_seconds(&r, &[], &k("ore"), 1, second), None);
    }

    #[test]
    fn stepwise_equals_once() {
        let r = rules();
        let mut a = PlayerState::new(&r, 9, ts(0)).unwrap();
        let mut b = a.clone();
        settle(&mut a, &r, ts(3_500));
        for t in [13, 999, 1_000, 2_321, 3_500] {
            settle(&mut b, &r, ts(t));
        }
        assert_eq!(a, b);
    }

    #[test]
    fn offline_cap_drops_time() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        settle(&mut s, &r, ts(100_000));
        let c = s.equipment.values().next().unwrap().clock.unwrap();
        // Cap is 1 h: 360 ticks, then the clock moves past the skipped time.
        assert_eq!(c.tick_index, 360);
        assert_eq!(c.next_tick_at, ts(100_010));
    }

    #[test]
    fn every_roll_costs_its_inputs() {
        let mut r = rules();
        let hands = k("hands");
        assert!(rates(&r, &[], &hands, 1, ts(0)).uses.is_empty());
        assert_eq!(rates(&r, &[], &k("nothing"), 1, ts(0)), Rates::default());
        let p = r.producers.get_mut(&(hands.clone(), 1)).unwrap();
        p.outputs[0].chance = 0.0;
        p.inputs = [(k("bar"), 2)].into_iter().collect();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.add_item(&k("bar"), 7).unwrap();
        let ore = s.qty(&k("ore"));
        // One roll every 10 s: two find nothing and still cost 2 each.
        settle(&mut s, &r, ts(20));
        assert_eq!((s.qty(&k("bar")), s.qty(&k("ore"))), (3, ore));
        assert!((rates(&r, &[], &hands, 1, ts(0)).uses[&k("bar")] - 12.0).abs() < 1e-9);
        // Without enough for a roll nothing is rolled, even a sure find.
        r.producers.get_mut(&(hands.clone(), 1)).unwrap().outputs[0].chance = 1.0;
        settle(&mut s, &r, ts(60));
        assert_eq!((s.qty(&k("bar")), s.qty(&k("ore"))), (1, ore + 1));
        assert!((rates(&r, &[], &hands, 1, ts(0)).makes[&k("ore")] - 6.0).abs() < 1e-9);
        // With no room for anything it makes, a roll costs nothing.
        s.add_item(&k("bar"), 9).unwrap();
        r.producers.get_mut(&(hands, 1)).unwrap().storage_cap = Some(ore + 1);
        settle(&mut s, &r, ts(100));
        assert_eq!((s.qty(&k("bar")), s.qty(&k("ore"))), (10, ore + 1));
    }

    #[test]
    fn storage_cap_inputs_and_modifiers() {
        let mut r = rules();
        let p = r.producers.get_mut(&(k("hands"), 1)).unwrap();
        p.storage_cap = Some(12);
        p.outputs[0].chance = 1.0;
        p.outputs[0].qty = 3;
        p.inputs = [(k("bar"), 1)].into_iter().collect();
        r.modifiers.push(Modifier {
            key: k("ev"),
            target: Target::Equipment(k("hands")),
            stat: ModifierStat::TickSpeed,
            op: Op::Mul,
            value: 2.0,
            from: ts(0),
            until: ts(1_000_000),
        });
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.add_item(&k("bar"), 5).unwrap();
        let ev = settle(&mut s, &r, ts(100));
        // First tick at the base 10 s, then every 5 s → 19 ticks. The first fills the 10 ore up
        // to the cap; the rest have no room, so only one bar is used.
        assert_eq!(
            s.equipment
                .values()
                .next()
                .unwrap()
                .clock
                .unwrap()
                .tick_index,
            19
        );
        assert_eq!((s.qty(&k("ore")), s.qty(&k("bar"))), (12, 4));
        let l = Ledger::of(&ev);
        assert_eq!((l.items[&k("ore")], l.items[&k("bar")]), (2, -1));
    }

    #[test]
    fn jobs_complete_in_order_and_grant_xp() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let st = s.new_instance(k("furnace"), 1, ts(0));
        let job = |id, count| Job {
            id: InstanceId(id),
            recipe: k("smelt"),
            inputs: QtyMap::new(),
            outputs: [(k("bar"), 1)].into_iter().collect(),
            unit_seconds: 10,
            count,
            done: 0,
            unit_started_at: ts(0),
        };
        let inst = s.equipment.get_mut(&st).unwrap();
        inst.queue = vec![job(100, 2), job(101, 3)];
        let ev = settle(&mut s, &r, ts(35));
        assert_eq!(s.qty(&k("bar")), 3);
        let q = &s.equipment[&st].queue;
        assert_eq!(q.len(), 1);
        assert_eq!((q[0].done, q[0].unit_started_at), (1, ts(30)));
        assert!(
            ev.iter()
                .any(|e| matches!(e, Event::ItemCrafted { qty: 3, .. }))
        );
        settle(&mut s, &r, ts(10_000_000));
        assert_eq!(s.qty(&k("bar")), 5);
        assert_eq!(s.equipment[&st].queue, vec![]);
    }

    #[test]
    fn long_jobs_settle_in_batches() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let st = s.new_instance(k("furnace"), 1, ts(0));
        s.equipment.get_mut(&st).unwrap().queue = vec![Job {
            id: InstanceId(100),
            recipe: k("smelt"),
            inputs: QtyMap::new(),
            outputs: [(k("bar"), 1)].into_iter().collect(),
            unit_seconds: 1,
            count: 1_000_000,
            done: 0,
            unit_started_at: ts(0),
        }];
        let mut stepped = s.clone();
        let before = s.clone();
        // 30 days: the hands producer is capped at 1 h, so units run in a few big batches.
        let ev = settle(&mut s, &r, ts(30 * 86_400));
        assert_eq!(s.qty(&k("bar")), 1_000_000);
        assert_eq!(s.equipment[&st].queue, vec![]);
        let l = Ledger::of(&ev);
        assert_eq!(l.items[&k("bar")], 1_000_000);
        assert_eq!(s.xp[&k("mining")] - s.qty(&k("ore")) + 10, 2_000_000);
        // Same result in uneven steps (within the producer's cap, jobs aren't capped).
        for t in [1, 7, 1_800, 3_600] {
            settle(&mut stepped, &r, ts(t));
        }
        let mut once = before;
        settle(&mut once, &r, ts(3_600));
        assert_eq!(stepped, once);
        assert_eq!(stepped.qty(&k("bar")), 3_600);
    }

    #[test]
    fn idle_without_producer_and_not_ready() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let hands = *s.equipment.keys().next().unwrap();
        s.equipment.get_mut(&hands).unwrap().ready_at = ts(1_000);
        settle(&mut s, &r, ts(500));
        assert_eq!(s.qty(&k("ore")), 10);
        s.equipment.get_mut(&hands).unwrap().tier = 9;
        settle(&mut s, &r, ts(600));
        assert!(s.equipment[&hands].clock.is_none());
    }

    #[test]
    fn energy_regen_in_whole_minutes() {
        let mut r = rules();
        r.config.energy_regen_per_minute = 2;
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        s.energy = 0;
        let ev = settle(&mut s, &r, ts(150));
        assert_eq!(s.energy, 4);
        assert_eq!(s.energy_anchor, ts(120));
        assert!(ev.contains(&Event::EnergyChanged {
            from: 0,
            to: 4,
            wasted: 0
        }));
        settle(&mut s, &r, ts(100_000));
        assert_eq!(s.energy, r.config.energy_max);
    }

    #[test]
    fn tick_duration_bounds() {
        assert_eq!(tick_duration(10, 0.0), 10);
        assert_eq!(tick_duration(10, 3.0), 4);
        assert_eq!(tick_duration(1, 100.0), 1);
        assert_eq!(tick_duration(0, -1.0), 1);
    }
}
