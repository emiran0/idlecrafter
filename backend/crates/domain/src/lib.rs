//! Pure game engine: newtypes (`Gold`, `Quantity`, `Timestamp`, …), `PlayerState`, `settle`,
//! actions, battle simulation, events and subscribers.
//!
//! Must not do IO, async, read the clock, use a global RNG, or depend on another workspace
//! crate. Time and seeds are injected by the caller.
//!
//! The request pipeline (ARCHITECTURE §5) calls [`catch_up`] for reads and [`apply`] for
//! writes, inside one DB transaction, then persists the state and the returned events.

pub mod actions;
pub mod combat;
mod error;
pub mod events;
mod gold;
mod key;
pub mod modifiers;
mod num;
pub mod progression;
pub mod rng;
pub mod rules;
pub mod settle;
pub mod state;
pub mod subscribers;
mod types;

#[cfg(test)]
mod invariant_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod test_fixture;

pub use actions::{Action, BattleReport};
pub use error::ActionError;
pub use events::{Event, Ledger};
pub use gold::{Gold, GoldError};
pub use key::{ContentKey, ContentKeyError};
pub use rules::Rules;
pub use state::PlayerState;
pub use types::{InstanceId, QtyMap, Quantity, Stats, Timestamp};

/// Result of [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Everything that happened: settle, the action, then subscriber follow-ups.
    pub events: Vec<Event>,
    pub battle: Option<BattleReport>,
}

/// Settles to `now`, runs subscribers and refreshes the quest tree (the read path,
/// `GET /me/state`).
pub fn catch_up(state: &mut PlayerState, rules: &Rules, now: Timestamp) -> Vec<Event> {
    let mut events = settle::settle(state, rules, now);
    subscribers::run(state, rules, now, &mut events);
    events.extend(actions::quests::refresh(state, rules, now));
    events
}

/// The write path: settle → action → subscribers → quest refresh.
///
/// Settling (and its subscribers) runs before the action. On `Err` the state is settled but
/// the action left no trace; the caller may persist or discard it.
pub fn apply(
    state: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    action: &Action,
) -> Result<Outcome, ActionError> {
    let mut events = catch_up(state, rules, now);
    let mut next = state.clone();
    let (mut action_events, battle) = actions::run(&mut next, rules, now, action)?;
    subscribers::run(&mut next, rules, now, &mut action_events);
    action_events.extend(actions::quests::refresh(&mut next, rules, now));
    *state = next;
    events.extend(action_events);
    Ok(Outcome { events, battle })
}
