use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    /// `next_cursor` from the previous page.
    pub cursor: Option<String>,
    /// 1–100, default 50.
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LeaderboardPage {
    pub entries: Vec<Entry>,
    /// Absent on the last page.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct Entry {
    /// Competition rank: players strictly ahead + 1 (full ties share a rank).
    pub rank: i64,
    pub user_id: Uuid,
    pub username: String,
    pub total_level: i64,
    pub total_xp: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MyRank {
    pub rank: i64,
    pub total_level: i64,
    pub total_xp: i64,
    /// Players on the leaderboard.
    pub players: i64,
}
