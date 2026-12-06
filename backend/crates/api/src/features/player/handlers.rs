use axum::extract::State;

use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::AuthUser;
use crate::core::gameplay::GameResponse;
use crate::core::state::AppState;

/// The settled snapshot: gold, energy, inventory, equipment, queues, buffs, levels, quests.
/// Creates the player from the starting kit on first call.
#[utoipa::path(get, path = "/v1/me/state", tag = "player", security(("bearer" = [])),
    responses((status = 200, body = GameResponse), (status = 401, body = Problem), (status = 429, body = Problem)))]
pub async fn state(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<GameResponse>, ApiError> {
    service::state(&state, user).await.map(axum::Json)
}
