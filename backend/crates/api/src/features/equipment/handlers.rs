use super::service;
use axum::extract::State;
use axum::response::Response;

use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Path};
use crate::core::gameplay::{Caller, GameResponse, IdempotencyKey};
use crate::core::state::AppState;

/// Equip a weapon or armour piece in its slot (replacing what was there).
#[utoipa::path(post, path = "/v1/equipment/{id}/equip", tag = "equipment", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Instance id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID")),
    responses((status = 200, body = GameResponse), (status = 404, body = Problem),
              (status = 409, description = "`wrong_kind`, `not_ready`, `level_too_low`", body = Problem)))]
pub async fn equip(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<u64>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::equip(&state, caller, id).await
}

/// Take an equipped instance off.
#[utoipa::path(post, path = "/v1/equipment/{id}/unequip", tag = "equipment", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Instance id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID")),
    responses((status = 200, body = GameResponse),
              (status = 409, description = "`not_equipped`", body = Problem)))]
pub async fn unequip(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<u64>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::unequip(&state, caller, id).await
}

/// Raise an instance's upgrade level (gold and items from its upgrade table).
#[utoipa::path(post, path = "/v1/equipment/{id}/upgrade", tag = "equipment", security(("bearer" = [])),
    params(("id" = u64, Path, description = "Instance id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID")),
    responses((status = 200, body = GameResponse), (status = 404, body = Problem),
              (status = 409, description = "`max_level`, `insufficient_gold`, `insufficient_items`, `not_ready`", body = Problem)))]
pub async fn upgrade(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<u64>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::upgrade(&state, caller, id).await
}
