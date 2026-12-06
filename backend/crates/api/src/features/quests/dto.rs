use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::core::view::GoalView;

#[derive(Debug, Serialize, ToSchema)]
pub struct QuestsResponse {
    pub open: Vec<OpenQuest>,
    pub claimed: Vec<ClaimedQuest>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OpenQuest {
    pub key: String,
    /// Display group (`[[quest_group]]` in content).
    pub group: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub unlocked_at: OffsetDateTime,
    /// All goals met: `POST /quests/{key}/claim` will succeed.
    pub ready: bool,
    pub goals: Vec<GoalView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ClaimedQuest {
    pub key: String,
    /// Empty for a quest that was removed from content after it was claimed.
    pub group: String,
}
