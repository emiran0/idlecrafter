/// Why an action was refused. `code()` is stable: the API sends it to clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    #[error("unknown content key")]
    UnknownContent,
    #[error("no such equipment instance or job")]
    NotFound,
    #[error("the equipment is still being made")]
    NotReady,
    #[error("quantity must be at least 1")]
    InvalidQuantity,
    #[error("not enough items")]
    InsufficientItems,
    #[error("not enough gold")]
    InsufficientGold,
    #[error("not enough energy")]
    NotEnoughEnergy,
    #[error("category level too low")]
    LevelTooLow,
    #[error("this can't be crafted")]
    NotCraftable,
    #[error("already at the maximum number of instances")]
    MaxInstances,
    #[error("wrong equipment tier for this action")]
    WrongTier,
    #[error("the station's queue is full")]
    QueueFull,
    #[error("the station's tier is too low for this recipe")]
    StationTierTooLow,
    #[error("this action doesn't apply to that kind of equipment")]
    WrongKind,
    #[error("this item can't be sold or traded")]
    Untradable,
    #[error("this item can't be used")]
    NotConsumable,
    #[error("already at the maximum upgrade level")]
    MaxLevel,
    #[error("not unlocked yet")]
    Locked,
    #[error("this quest isn't unlocked yet")]
    QuestLocked,
    #[error("this quest's reward was already claimed")]
    QuestAlreadyClaimed,
    #[error("the quest objective isn't complete")]
    ObjectiveIncomplete,
    #[error("a value is out of range")]
    Overflow,
    #[error("price out of range")]
    PriceOutOfRange,
    #[error("unequip, disable and empty the instance first")]
    InstanceInUse,
}

impl ActionError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnknownContent => "unknown_content",
            Self::NotFound => "not_found",
            Self::NotReady => "not_ready",
            Self::InvalidQuantity => "invalid_quantity",
            Self::InsufficientItems => "insufficient_items",
            Self::InsufficientGold => "insufficient_gold",
            Self::NotEnoughEnergy => "not_enough_energy",
            Self::LevelTooLow => "level_too_low",
            Self::NotCraftable => "not_craftable",
            Self::MaxInstances => "max_instances",
            Self::WrongTier => "wrong_tier",
            Self::QueueFull => "queue_full",
            Self::StationTierTooLow => "station_tier_too_low",
            Self::WrongKind => "wrong_kind",
            Self::Untradable => "untradable",
            Self::NotConsumable => "not_consumable",
            Self::MaxLevel => "max_level",
            Self::Locked => "locked",
            Self::QuestLocked => "quest_locked",
            Self::QuestAlreadyClaimed => "quest_already_claimed",
            Self::ObjectiveIncomplete => "objective_incomplete",
            Self::Overflow => "overflow",
            Self::PriceOutOfRange => "price_out_of_range",
            Self::InstanceInUse => "instance_in_use",
        }
    }
}

impl From<crate::GoldError> for ActionError {
    fn from(e: crate::GoldError) -> Self {
        match e {
            crate::GoldError::Insufficient => Self::InsufficientGold,
            crate::GoldError::Negative(_) | crate::GoldError::Overflow => Self::Overflow,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_snake_case() {
        let all = [
            ActionError::UnknownContent,
            ActionError::NotFound,
            ActionError::NotReady,
            ActionError::InvalidQuantity,
            ActionError::InsufficientItems,
            ActionError::InsufficientGold,
            ActionError::NotEnoughEnergy,
            ActionError::LevelTooLow,
            ActionError::NotCraftable,
            ActionError::MaxInstances,
            ActionError::WrongTier,
            ActionError::QueueFull,
            ActionError::StationTierTooLow,
            ActionError::WrongKind,
            ActionError::Untradable,
            ActionError::NotConsumable,
            ActionError::MaxLevel,
            ActionError::Locked,
            ActionError::QuestLocked,
            ActionError::QuestAlreadyClaimed,
            ActionError::ObjectiveIncomplete,
            ActionError::Overflow,
            ActionError::PriceOutOfRange,
            ActionError::InstanceInUse,
        ];
        let codes: std::collections::BTreeSet<_> = all.iter().map(|e| e.code()).collect();
        assert_eq!(codes.len(), all.len());
        for e in all {
            assert!(
                e.code()
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
            );
            assert_ne!(e.to_string(), "");
        }
        assert_eq!(
            ActionError::from(crate::GoldError::Insufficient),
            ActionError::InsufficientGold
        );
        assert_eq!(
            ActionError::from(crate::GoldError::Overflow),
            ActionError::Overflow
        );
        assert_eq!(
            ActionError::from(crate::GoldError::Negative(-1)),
            ActionError::Overflow
        );
    }
}
