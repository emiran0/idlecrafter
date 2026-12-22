use axum::extract::State;
use axum::http::StatusCode;

use super::dto::{ChangePasswordRequest, DeleteAccountRequest, Me};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json};
use crate::core::session::TokenPair;
use crate::core::state::AppState;

/// The caller's account.
#[utoipa::path(get, path = "/v1/me", tag = "account", security(("bearer" = [])),
    responses((status = 200, body = Me), (status = 401, body = Problem)))]
pub async fn me(State(state): State<AppState>, user: AuthUser) -> Result<axum::Json<Me>, ApiError> {
    service::me(&state, user).await.map(axum::Json)
}

/// Change the password. Revokes every session and returns a fresh pair.
#[utoipa::path(post, path = "/v1/me/password", tag = "account", security(("bearer" = [])),
    request_body = ChangePasswordRequest,
    responses(
        (status = 200, body = TokenPair),
        (status = 403, description = "`wrong_password`", body = Problem),
        (status = 422, description = "`weak_password`", body = Problem),
        (status = 429, body = Problem),
    ))]
pub async fn change_password(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<axum::Json<TokenPair>, ApiError> {
    service::change_password(&state, &ctx, user, req)
        .await
        .map(axum::Json)
}

/// Delete the account: sessions revoked, personal data removed. Confirmed with the password, or
/// with a fresh Apple sign-in if the account is connected to Apple.
#[utoipa::path(delete, path = "/v1/me", tag = "account", security(("bearer" = [])),
    request_body = DeleteAccountRequest,
    responses(
        (status = 204),
        (status = 401, description = "`apple_invalid`, or no valid session", body = Problem),
        (status = 403, description = "`wrong_password`, `apple_required`, `apple_mismatch` (another Apple account)", body = Problem),
        (status = 429, body = Problem),
        (status = 503, description = "`apple_unavailable`", body = Problem),
    ))]
pub async fn delete_account(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    Json(req): Json<DeleteAccountRequest>,
) -> Result<StatusCode, ApiError> {
    service::delete_account(&state, &ctx, user, req).await?;
    Ok(StatusCode::NO_CONTENT)
}
