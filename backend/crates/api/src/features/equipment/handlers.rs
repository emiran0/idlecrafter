use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::{Action, InstanceId};
use serde_json::json;

use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Path};
use crate::core::gameplay::{self, GameResponse, IdempotencyKey, Write};
use crate::core::state::AppState;

async fn run(
    state: &AppState,
    ctx: &Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    name: &'static str,
    id: u64,
    action: impl FnOnce(&domain::PlayerState) -> Result<Action, ApiError>,
) -> Result<Response, ApiError> {
    gameplay::write(
        state,
        Write {
            user,
            ctx,
            idempotency,
            name,
            fingerprint: json!({ "instance": id }),
            action,
        },
    )
    .await
}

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
    run(
        &state,
        &ctx,
        user,
        idempotency,
        "equipment.equip",
        id,
        |_| {
            Ok(Action::Equip {
                instance: InstanceId(id),
            })
        },
    )
    .await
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
    run(
        &state,
        &ctx,
        user,
        idempotency,
        "equipment.unequip",
        id,
        |s| {
            s.equipped
                .iter()
                .find(|(_, i)| i.0 == id)
                .map(|(slot, _)| Action::Unequip { slot: slot.clone() })
                .ok_or_else(|| {
                    ApiError::new(StatusCode::CONFLICT, "not_equipped", "Action refused")
                        .detail("this instance isn't equipped")
                })
        },
    )
    .await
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
    run(
        &state,
        &ctx,
        user,
        idempotency,
        "equipment.upgrade",
        id,
        |_| {
            Ok(Action::Upgrade {
                instance: InstanceId(id),
            })
        },
    )
    .await
}
