use axum::extract::State;

use super::dto::AchievementsResponse;
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::AuthUser;
use crate::core::state::AppState;

/// Every achievement with the current stat value, tiers reached and the next threshold.
#[utoipa::path(get, path = "/v1/achievements", tag = "achievements", security(("bearer" = [])),
    responses((status = 200, body = AchievementsResponse), (status = 401, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<AchievementsResponse>, ApiError> {
    service::list(&state, user).await.map(axum::Json)
}
