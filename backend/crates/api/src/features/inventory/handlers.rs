use axum::extract::State;
use axum::response::Response;

use super::dto::{SellRequest, UseRequest};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json, Path};
use crate::core::gameplay::{Caller, GameResponse, IdempotencyKey};
use crate::core::state::AppState;

/// Quick-sell items to the game. Quest materials are refused (`untradable`, D15).
#[utoipa::path(post, path = "/v1/inventory/sell", tag = "inventory", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = SellRequest,
    responses((status = 200, body = GameResponse),
              (status = 404, description = "`unknown_content`", body = Problem),
              (status = 409, description = "`insufficient_items`, `untradable`", body = Problem),
              (status = 422, description = "`invalid_quantity`, `invalid_key`", body = Problem)))]
pub async fn sell(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Json(req): Json<SellRequest>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::sell(&state, caller, req).await
}

/// Use a consumable (meals restore energy, potions buff).
#[utoipa::path(post, path = "/v1/items/{key}/use", tag = "inventory", security(("bearer" = [])),
    params(("key" = String, Path, description = "Item content key"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = UseRequest,
    responses((status = 200, body = GameResponse),
              (status = 404, body = Problem),
              (status = 409, description = "`insufficient_items`, `not_consumable`", body = Problem),
              (status = 422, description = "`invalid_quantity`, `invalid_key`", body = Problem)))]
pub async fn use_item(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(key): Path<String>,
    Json(req): Json<UseRequest>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::use_item(&state, caller, &key, req).await
}
