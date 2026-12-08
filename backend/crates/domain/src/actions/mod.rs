//! Player actions (ROADMAP Phase 2). Each one checks everything before it changes state;
//! [`crate::apply`] additionally runs it on a copy, so a refused action never leaves a trace.

pub mod admin;
pub mod equipment;
pub mod fight;
pub mod items;
pub mod market;
pub mod quests;
pub mod station;

use serde::{Deserialize, Serialize};

use crate::events::Event;
use crate::rules::Rules;
use crate::state::PlayerState;
use crate::types::{InstanceId, QtyMap, Timestamp};
use crate::{ActionError, ContentKey, Gold};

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
    /// Collect the rewards of an open quest whose goals are met (D31).
    ClaimQuest {
        quest: ContentKey,
    },
    /// Put items into escrow for a market listing (D40).
    ListItems {
        item: ContentKey,
        qty: u64,
        unit_price: Gold,
    },
    /// Put an idle instance into escrow for a market listing.
    ListInstance {
        instance: InstanceId,
        price: Gold,
    },
    /// The buyer's side of buying from a stackable listing.
    BuyItems {
        item: ContentKey,
        qty: u64,
        unit_price: Gold,
    },
    /// The buyer's side of buying a listed instance.
    BuyInstance {
        snapshot: market::InstanceSnapshot,
        price: Gold,
    },
    /// The seller collects sale proceeds and returned escrow.
    MarketCollect {
        proceeds: Gold,
        items: QtyMap,
        instances: Vec<market::InstanceSnapshot>,
    },
    /// An operator grant, revocation or trade reversal (`admin-cli`, D47). Never reachable
    /// from the HTTP API.
    Adjust {
        #[serde(flatten)]
        adjustment: admin::Adjustment,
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
        Action::ClaimQuest { quest } => quests::claim(s, rules, now, quest)?,
        Action::ListItems {
            item,
            qty,
            unit_price,
        } => market::list_items(s, rules, item, *qty, *unit_price)?,
        Action::ListInstance { instance, price } => {
            market::list_instance(s, rules, now, *instance, *price)?.0
        }
        Action::BuyItems {
            item,
            qty,
            unit_price,
        } => market::buy_items(s, rules, item, *qty, *unit_price)?,
        Action::BuyInstance { snapshot, price } => {
            market::buy_instance(s, rules, now, snapshot, *price)?
        }
        Action::MarketCollect {
            proceeds,
            items,
            instances,
        } => market::collect(s, rules, now, *proceeds, items, instances)?,
        Action::Adjust { adjustment } => admin::adjust(s, rules, now, adjustment)?,
    };
    Ok((ev, None))
}
