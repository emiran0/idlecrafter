use axum::extract::State;
use axum::response::Response;

use super::dto::QuestsResponse;
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Path};
use crate::core::gameplay::{Caller, GameResponse, IdempotencyKey};
use crate::core::state::AppState;

/// Open quests with per-goal progress, and the claimed ones. Names, rewards and the tree
/// shape come from `/v1/content`.
#[utoipa::path(get, path = "/v1/quests", tag = "quests", security(("bearer" = [])),
    responses((status = 200, body = QuestsResponse), (status = 401, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<QuestsResponse>, ApiError> {
    service::list(&state, user).await.map(axum::Json)
}

/// Claim a ready quest's rewards (pays `deliver_items` / `pay_gold` goals). Opens the quests
/// it unlocks.
#[utoipa::path(post, path = "/v1/quests/{key}/claim", tag = "quests", security(("bearer" = [])),
    params(("key" = String, Path, description = "Quest content key"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    responses((status = 200, body = GameResponse),
              (status = 404, description = "`unknown_content`", body = Problem),
              (status = 409, description = "`quest_locked`, `quest_already_claimed`, `objective_incomplete`, `insufficient_items`, `insufficient_gold`", body = Problem),
              (status = 422, description = "`invalid_key`", body = Problem)))]
pub async fn claim(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::claim(&state, caller, &key).await
}
