use axum::extract::State;
use axum::response::Response;
use uuid::Uuid;

use super::dto::{BiomesView, FightRequest};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json, Path};
use crate::core::gameplay::{BattleView, Caller, GameResponse, IdempotencyKey};
use crate::core::state::AppState;

/// Biomes and difficulties with their unlock state and current energy cost.
#[utoipa::path(get, path = "/v1/combat/biomes", tag = "combat", security(("bearer" = [])),
    responses((status = 200, body = BiomesView), (status = 401, body = Problem)))]
pub async fn biomes(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<BiomesView>, ApiError> {
    service::biomes(&state, user).await.map(axum::Json)
}

/// Fight one monster: pay energy, simulate, collect loot and XP. Losing costs only the
/// energy (D16). The response carries the battle (seed and log) for the app to animate.
#[utoipa::path(post, path = "/v1/combat/fights", tag = "combat", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = FightRequest,
    responses((status = 200, description = "`battle` is present", body = GameResponse),
              (status = 404, description = "`unknown_content`", body = Problem),
              (status = 409, description = "`locked`, `not_enough_energy`", body = Problem),
              (status = 422, description = "`invalid_key`", body = Problem)))]
pub async fn fight(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Json(req): Json<FightRequest>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::fight(&state, caller, req).await
}

/// A stored battle of the caller (kept for 7 days).
#[utoipa::path(get, path = "/v1/combat/fights/{id}", tag = "combat", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Battle id")),
    responses((status = 200, body = BattleView),
              (status = 400, description = "`invalid_path`", body = Problem),
              (status = 404, body = Problem)))]
pub async fn get_fight(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<BattleView>, ApiError> {
    service::get_fight(&state, user, id).await.map(axum::Json)
}
