//! Domain events (ARCHITECTURE §6). Every change to gold or items is an event that carries the
//! amount, so `Event::ledger` can prove conservation (GAME_DESIGN §14).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::types::{InstanceId, QtyMap};
use crate::{ContentKey, Gold};

/// Why gold or items left the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sink {
    ProducerInput,
    JobInput,
    EquipmentCraft,
    Upgrade,
    QuestDelivery,
    QuestPayment,
    Use,
    /// Listed on the market; held in escrow by the listing.
    MarketEscrow,
    /// Paid for a market purchase.
    MarketPurchase,
}

/// Where gold or items came from (besides production, crafting and selling).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    JobRefund,
    Loot,
    QuestReward,
    /// Bought on the market.
    MarketPurchase,
    /// A sale's proceeds (after the fee).
    MarketSale,
    /// A cancelled or expired listing's escrow, back to the seller.
    EscrowReturn,
    /// An operator grant or trade reversal (D47).
    Admin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    ItemProduced {
        instance: InstanceId,
        item: ContentKey,
        qty: u64,
    },
    ItemCrafted {
        station: InstanceId,
        recipe: ContentKey,
        item: ContentKey,
        qty: u64,
    },
    ItemsConsumed {
        sink: Sink,
        items: QtyMap,
    },
    ItemsGained {
        source: Source,
        items: QtyMap,
    },
    GoldSpent {
        sink: Sink,
        amount: Gold,
    },
    GoldGained {
        source: Source,
        amount: Gold,
    },
    EquipmentCrafted {
        instance: InstanceId,
        equipment: ContentKey,
        tier: u32,
    },
    /// An owned instance crafted to its next tier (D27). Not a new item: quests and
    /// `crafted:` stats don't count it.
    EquipmentTierUp {
        instance: InstanceId,
        equipment: ContentKey,
        tier: u32,
    },
    EquipmentGranted {
        instance: InstanceId,
        equipment: ContentKey,
    },
    EquipmentUpgraded {
        instance: InstanceId,
        equipment: ContentKey,
        level: u32,
    },
    EquipmentEnabled {
        instance: InstanceId,
        enabled: bool,
    },
    EquipmentEquipped {
        instance: InstanceId,
        slot: String,
    },
    EquipmentUnequipped {
        instance: InstanceId,
        slot: String,
    },
    JobQueued {
        station: InstanceId,
        job: InstanceId,
        recipe: ContentKey,
        count: u64,
    },
    JobCancelled {
        station: InstanceId,
        job: InstanceId,
        refunded_units: u64,
    },
    ItemUsed {
        item: ContentKey,
        qty: u64,
    },
    EnergyChanged {
        from: u32,
        to: u32,
        /// Energy above the maximum that was thrown away (GAME_DESIGN §6).
        wasted: u32,
    },
    ItemSold {
        item: ContentKey,
        qty: u64,
        gold: Gold,
    },
    BattleWon {
        biome: ContentKey,
        difficulty: ContentKey,
        monster: ContentKey,
    },
    BattleLost {
        biome: ContentKey,
        difficulty: ContentKey,
        monster: ContentKey,
    },
    MonsterDefeated {
        monster: ContentKey,
    },
    XpGained {
        category: ContentKey,
        amount: u64,
    },
    LevelUp {
        category: ContentKey,
        level: u32,
    },
    /// A quest opened (its unlock was met). No accept step (D31).
    QuestUnlocked {
        quest: ContentKey,
    },
    /// Every goal of an open quest is met: the app shows "claim reward". Sent once.
    QuestReady {
        quest: ContentKey,
    },
    /// The player claimed the quest's rewards.
    QuestCompleted {
        quest: ContentKey,
    },
    StatChanged {
        stat: String,
        value: u64,
    },
    AchievementUnlocked {
        achievement: ContentKey,
        tier: u32,
    },
    RankChanged {
        total_level: u64,
        total_xp: u64,
    },
    /// An equipment instance left the player into a market listing.
    InstanceListed {
        instance: InstanceId,
        equipment: ContentKey,
        tier: u32,
        upgrade_level: u32,
    },
    /// An operator changed the player's gold or items (`admin-cli`, D47). Kept apart from
    /// `GoldGained`/`ItemsGained` so stats, quests and achievements don't count it.
    Adjusted {
        gold_in: Gold,
        gold_out: Gold,
        gained: QtyMap,
        removed: QtyMap,
    },
    /// An operator removed an equipment instance (trade reversal or revocation, D47).
    InstanceRemoved {
        instance: InstanceId,
        equipment: ContentKey,
        tier: u32,
        upgrade_level: u32,
    },
    /// An instance arrived from the market (bought, or a listing returned) or an operator.
    InstanceReceived {
        instance: InstanceId,
        equipment: ContentKey,
        source: Source,
    },
}

/// Net gold and item change of a list of events.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Ledger {
    pub gold: i128,
    pub items: BTreeMap<ContentKey, i128>,
}

impl Ledger {
    pub fn of(events: &[Event]) -> Self {
        let mut l = Self::default();
        for e in events {
            l.add(e);
        }
        l.items.retain(|_, v| *v != 0);
        l
    }

    fn item(&mut self, key: &ContentKey, delta: i128) {
        *self.items.entry(key.clone()).or_default() += delta;
    }

    fn add(&mut self, e: &Event) {
        match e {
            Event::ItemProduced { item, qty, .. } | Event::ItemCrafted { item, qty, .. } => {
                self.item(item, i128::from(*qty));
            }
            Event::ItemsConsumed { items, .. } => {
                for (k, q) in items {
                    self.item(k, -i128::from(*q));
                }
            }
            Event::ItemsGained { items, .. } => {
                for (k, q) in items {
                    self.item(k, i128::from(*q));
                }
            }
            Event::GoldSpent { amount, .. } => self.gold -= i128::from(amount.get()),
            Event::GoldGained { amount, .. } => self.gold += i128::from(amount.get()),
            Event::Adjusted {
                gold_in,
                gold_out,
                gained,
                removed,
            } => {
                self.gold += i128::from(gold_in.get()) - i128::from(gold_out.get());
                for (k, q) in gained {
                    self.item(k, i128::from(*q));
                }
                for (k, q) in removed {
                    self.item(k, -i128::from(*q));
                }
            }
            Event::ItemSold { item, qty, gold } => {
                self.item(item, -i128::from(*qty));
                self.gold += i128::from(gold.get());
            }
            _ => {}
        }
    }
}
