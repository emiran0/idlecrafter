use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct AchievementsResponse {
    pub achievements: Vec<AchievementView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AchievementView {
    pub key: String,
    /// Gets the XP (D19).
    pub category: String,
    /// The lifetime stat it counts.
    pub stat: String,
    pub value: u64,
    pub tiers_reached: u32,
    pub tiers: Vec<TierView>,
    /// Threshold of the next tier; absent when all are reached.
    pub next_at: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TierView {
    pub at: u64,
    pub xp: u64,
}
