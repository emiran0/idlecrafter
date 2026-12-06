//! Pure game engine: newtypes (`Gold`, `Quantity`, `Energy`, …), `PlayerState`, `settle`,
//! actions, battle simulation, events and subscribers.
//!
//! Must not do IO, async, read the clock, use a global RNG, or depend on another workspace
//! crate. Time and seeds are injected by the caller.

mod gold;
mod key;

pub use gold::{Gold, GoldError};
pub use key::{ContentKey, ContentKeyError};
