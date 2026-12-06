//! Player actions (ROADMAP Phase 2). Each one checks everything before it changes state;
//! [`crate::apply`] additionally runs it on a copy, so a refused action never leaves a trace.

pub mod equipment;
pub mod fight;
pub mod items;
pub mod quests;
pub mod station;

use serde::{Deserialize, Serialize};

use crate::events::Event;
use crate::rules::Rules;
use crate::state::PlayerState;
use crate::types::{InstanceId, Timestamp};
use crate::{ActionError, ContentKey};

pub use fight::BattleReport;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Craft tier 1 (new instance) or tier N (upgrade `instance` from N - 1).
    CraftEquipment {
        equipment: ContentKey,
        tier: u32,
        instance: Option<InstanceId>,
    },
    QueueRecipe {
        station: InstanceId,
        recipe: ContentKey,
        count: u64,
    },
    CancelJob {
        station: InstanceId,
        job: InstanceId,
    },
    SetEnabled {
        instance: InstanceId,
        enabled: bool,
    },
    Equip {
        instance: InstanceId,
    },
    Unequip {
        slot: String,
    },
    Upgrade {
        instance: InstanceId,
    },
    UseItem {
        item: ContentKey,
        qty: u64,
    },
    Sell {
        item: ContentKey,
        qty: u64,
    },
    /// `seed` is chosen and stored by the caller, so the fight can be replayed.
    Fight {
        biome: ContentKey,
        difficulty: ContentKey,
        seed: u64,
    },
    AcceptQuest {
        quest: ContentKey,
    },
    TurnInQuest {
        quest: ContentKey,
    },
}

/// Runs one action on an already settled state.
pub(crate) fn run(
    s: &mut PlayerState,
    rules: &Rules,
    now: Timestamp,
    action: &Action,
) -> Result<(Vec<Event>, Option<BattleReport>), ActionError> {
    let ev = match action {
        Action::CraftEquipment {
            equipment,
            tier,
            instance,
        } => equipment::craft(s, rules, now, equipment, *tier, *instance)?,
        Action::QueueRecipe {
            station,
            recipe,
            count,
        } => station::queue(s, rules, now, *station, recipe, *count)?,
        Action::CancelJob { station, job } => station::cancel(s, now, *station, *job)?,
        Action::SetEnabled { instance, enabled } => {
            equipment::set_enabled(s, rules, now, *instance, *enabled)?
        }
        Action::Equip { instance } => equipment::equip(s, rules, now, *instance)?,
        Action::Unequip { slot } => equipment::unequip(s, slot)?,
        Action::Upgrade { instance } => equipment::upgrade(s, rules, now, *instance)?,
        Action::UseItem { item, qty } => items::use_item(s, rules, now, item, *qty)?,
        Action::Sell { item, qty } => items::sell(s, rules, item, *qty)?,
        Action::Fight {
            biome,
            difficulty,
            seed,
        } => {
            let (ev, report) = fight::fight(s, rules, now, biome, difficulty, *seed)?;
            return Ok((ev, Some(report)));
        }
        Action::AcceptQuest { quest } => quests::accept(s, rules, quest)?,
        Action::TurnInQuest { quest } => quests::turn_in(s, rules, now, quest)?,
    };
    Ok((ev, None))
}
