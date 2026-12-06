//! Station queues (GAME_DESIGN §4): inputs are taken when queued, cancelling refunds the units
//! not yet made, and every job snapshots its recipe.

use crate::events::{Event, Sink, Source};
use crate::modifiers::{Ctx, factor};
use crate::rules::{ModifierStat, Rules};
use crate::state::{Job, PlayerState};
use crate::types::{InstanceId, Quantity, Timestamp};
use crate::{ActionError, ContentKey};

pub fn queue(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    station: InstanceId,
    recipe_key: &ContentKey,
    count: u64,
) -> Result<Vec<Event>, ActionError> {
    let count = Quantity::positive(count)?.get();
    let recipe = rules
        .recipes
        .get(recipe_key)
        .ok_or(ActionError::UnknownContent)?;
    let inst = s.equipment.get(&station).ok_or(ActionError::NotFound)?;
    if inst.key != recipe.station {
        return Err(ActionError::WrongKind);
    }
    if inst.ready_at > now {
        return Err(ActionError::NotReady);
    }
    if inst.tier < recipe.min_station_tier {
        return Err(ActionError::StationTierTooLow);
    }
    if !s.meets_levels(rules, &recipe.level_req) {
        return Err(ActionError::LevelTooLow);
    }
    let eq = rules
        .equipment
        .get(&inst.key)
        .ok_or(ActionError::UnknownContent)?;
    let slots = eq.tier(inst.tier).map_or(0, |t| t.queue_slots);
    if inst.queue.len() >= usize::try_from(slots).unwrap_or(usize::MAX) {
        return Err(ActionError::QueueFull);
    }
    let ctx = Ctx {
        categories: [eq.category.as_ref(), None],
        equipment: Some(&inst.key),
        ..Ctx::default()
    };
    let speed = factor(rules, &s.effects, ModifierStat::CraftSpeed, &ctx, now);
    let unit_seconds = crate::settle::tick_duration(recipe.seconds, speed);
    let inputs = PlayerState::scaled(&recipe.inputs, count)?;
    // Outputs must fit too, so a finished job can never overflow the inventory.
    let total_out = PlayerState::scaled(&recipe.outputs, count)?;
    for (k, q) in &total_out {
        Quantity::new(s.qty(k))?.checked_add(*q)?;
    }
    s.take_items(&inputs)?;

    let job = s.alloc_id();
    let snapshot = Job {
        id: job,
        recipe: recipe_key.clone(),
        inputs: recipe.inputs.clone(),
        outputs: recipe.outputs.clone(),
        unit_seconds,
        count,
        done: 0,
        unit_started_at: now,
    };
    s.equipment
        .get_mut(&station)
        .ok_or(ActionError::NotFound)?
        .queue
        .push(snapshot);
    let mut ev = Vec::new();
    if !inputs.is_empty() {
        ev.push(Event::ItemsConsumed {
            sink: Sink::JobInput,
            items: inputs,
        });
    }
    ev.push(Event::JobQueued {
        station,
        job,
        recipe: recipe_key.clone(),
        count,
    });
    Ok(ev)
}

pub fn cancel(
    s: &mut PlayerState,
    now: Timestamp,
    station: InstanceId,
    job: InstanceId,
) -> Result<Vec<Event>, ActionError> {
    let inst = s.equipment.get(&station).ok_or(ActionError::NotFound)?;
    let pos = inst
        .queue
        .iter()
        .position(|j| j.id == job)
        .ok_or(ActionError::NotFound)?;
    let j = &inst.queue[pos];
    let units = j.count.saturating_sub(j.done);
    let refund = PlayerState::scaled(&j.inputs, units)?;
    s.give_items(&refund)?;
    let inst = s.equipment.get_mut(&station).ok_or(ActionError::NotFound)?;
    inst.queue.remove(pos);
    if pos == 0
        && let Some(next) = inst.queue.first_mut()
    {
        next.unit_started_at = now;
    }
    let mut ev = Vec::new();
    if !refund.is_empty() {
        ev.push(Event::ItemsGained {
            source: Source::JobRefund,
            items: refund,
        });
    }
    ev.push(Event::JobCancelled {
        station,
        job,
        refunded_units: units,
    });
    Ok(ev)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settle::settle;
    use crate::test_fixture::{k, rules};

    fn ts(t: i64) -> Timestamp {
        Timestamp::from_unix(t)
    }

    #[test]
    fn queue_cancel_and_refund() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let f = s.new_instance(k("furnace"), 1, ts(0));
        queue(&mut s, &r, ts(0), f, &k("smelt"), 3).unwrap();
        assert_eq!(s.qty(&k("ore")), 4);
        queue(&mut s, &r, ts(0), f, &k("cook"), 2).unwrap();
        assert_eq!(
            queue(&mut s, &r, ts(0), f, &k("cook"), 1),
            Err(ActionError::QueueFull)
        );
        settle(&mut s, &r, ts(15));
        assert_eq!(s.qty(&k("bar")), 1);
        let head = s.equipment[&f].queue[0].id;
        let second = s.equipment[&f].queue[1].id;
        let ev = cancel(&mut s, ts(15), f, head).unwrap();
        assert!(ev.contains(&Event::JobCancelled {
            station: f,
            job: head,
            refunded_units: 2
        }));
        assert_eq!(s.qty(&k("ore")), 2 + 4);
        assert_eq!(s.equipment[&f].queue[0].unit_started_at, ts(15));
        cancel(&mut s, ts(15), f, second).unwrap();
        assert_eq!(
            cancel(&mut s, ts(15), f, second),
            Err(ActionError::NotFound)
        );
        assert_eq!(
            cancel(&mut s, ts(15), InstanceId(999), second),
            Err(ActionError::NotFound)
        );
    }

    #[test]
    fn queue_refusals() {
        let r = rules();
        let mut s = PlayerState::new(&r, 1, ts(0)).unwrap();
        let f = s.new_instance(k("furnace"), 1, ts(0));
        let hands = *s.equipment.keys().next().unwrap();
        let q = |s: &mut PlayerState, st, rec: &str, n| queue(s, &r, ts(0), st, &k(rec), n);
        assert_eq!(q(&mut s, f, "smelt", 0), Err(ActionError::InvalidQuantity));
        assert_eq!(q(&mut s, f, "nope", 1), Err(ActionError::UnknownContent));
        assert_eq!(
            q(&mut s, InstanceId(999), "smelt", 1),
            Err(ActionError::NotFound)
        );
        assert_eq!(q(&mut s, hands, "smelt", 1), Err(ActionError::WrongKind));
        assert_eq!(
            q(&mut s, f, "feast", 1),
            Err(ActionError::StationTierTooLow)
        );
        s.equipment.get_mut(&f).unwrap().tier = 2;
        assert_eq!(q(&mut s, f, "feast", 1), Err(ActionError::LevelTooLow));
        assert_eq!(
            q(&mut s, f, "smelt", 100),
            Err(ActionError::InsufficientItems)
        );
        assert_eq!(q(&mut s, f, "smelt", u64::MAX), Err(ActionError::Overflow));
        let late = s.new_instance(k("furnace"), 1, ts(9));
        assert_eq!(q(&mut s, late, "smelt", 1), Err(ActionError::NotReady));
        s.add_item(&k("bar"), Quantity::MAX.get()).unwrap();
        assert_eq!(q(&mut s, f, "smelt", 1), Err(ActionError::Overflow));
    }
}
