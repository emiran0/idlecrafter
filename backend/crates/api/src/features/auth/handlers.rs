//! Thin handlers: parse → service → response.

use axum::extract::State;
use axum::http::StatusCode;

use super::apple;
use super::dto::{
    AppleRequest, ForgotPasswordRequest, LoginRequest, RefreshRequest, RegisterRequest,
    ResetPasswordRequest, VerifyEmailRequest,
};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json};
use crate::core::session::TokenPair;
use crate::core::state::AppState;

/// Create an account. Sends an email verification code.
#[utoipa::path(post, path = "/v1/auth/register", tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = 201, body = TokenPair),
        (status = 409, description = "`username_taken` or `email_taken`", body = Problem),
        (status = 422, description = "`invalid_username`, `reserved_username`, `invalid_email`, `weak_password`", body = Problem),
        (status = 429, description = "`rate_limited` (class `auth`)", body = Problem),
    ))]
pub async fn register(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(req): Json<RegisterRequest>,
) -> Result<(StatusCode, axum::Json<TokenPair>), ApiError> {
    let pair = service::register(&state, &ctx, req).await?;
    Ok((StatusCode::CREATED, axum::Json(pair)))
}

/// Log in with email or username.
#[utoipa::path(post, path = "/v1/auth/login", tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, body = TokenPair),
        (status = 401, description = "`invalid_credentials`", body = Problem),
        (status = 403, description = "`account_suspended` (right password, banned account; `detail` says until when)", body = Problem),
        (status = 429, description = "`rate_limited` (class `auth`, per identifier, backoff)", body = Problem),
    ))]
pub async fn login(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(req): Json<LoginRequest>,
) -> Result<axum::Json<TokenPair>, ApiError> {
    service::login(&state, &ctx, req).await.map(axum::Json)
}

/// Sign in with Apple. Connects to the account with the same verified email, or creates one.
#[utoipa::path(post, path = "/v1/auth/apple", tag = "auth",
    request_body = AppleRequest,
    responses(
        (status = 200, body = TokenPair),
        (status = 401, description = "`apple_invalid` (bad, old or already used Apple sign-in)", body = Problem),
        (status = 403, description = "`account_suspended`", body = Problem),
        (status = 409, description = "`username_required` (new player: repeat with a username, the Apple sign-in stays valid), `username_taken`, `email_taken` (that account's email isn't verified, or it has another Apple identity)", body = Problem),
        (status = 422, description = "`invalid_username`, `reserved_username`, `invalid_email`, `apple_email_missing`", body = Problem),
        (status = 429, description = "`rate_limited` (class `auth`)", body = Problem),
        (status = 503, description = "`apple_unavailable`", body = Problem),
    ))]
pub async fn apple(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(req): Json<AppleRequest>,
) -> Result<axum::Json<TokenPair>, ApiError> {
    apple::sign_in(&state, &ctx, req).await.map(axum::Json)
}

/// Swap a refresh token for a new pair. Reusing a rotated token revokes the whole family.
#[utoipa::path(post, path = "/v1/auth/refresh", tag = "auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, body = TokenPair),
        (status = 401, description = "`refresh_invalid` or `refresh_reused`", body = Problem),
        (status = 429, description = "`rate_limited` (class `refresh`)", body = Problem),
    ))]
pub async fn refresh(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(req): Json<RefreshRequest>,
) -> Result<axum::Json<TokenPair>, ApiError> {
    service::refresh(&state, &ctx, req).await.map(axum::Json)
}

/// Revoke the current session.
#[utoipa::path(post, path = "/v1/auth/logout", tag = "auth", security(("bearer" = [])),
    responses((status = 204), (status = 401, body = Problem)))]
pub async fn logout(State(state): State<AppState>, user: AuthUser) -> Result<StatusCode, ApiError> {
    service::logout(&state, user).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Revoke every session of the caller.
#[utoipa::path(post, path = "/v1/auth/logout-all", tag = "auth", security(("bearer" = [])),
    responses((status = 204), (status = 401, body = Problem)))]
pub async fn logout_all(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    service::logout_all(&state, &ctx, user).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Confirm the email address with the emailed code.
#[utoipa::path(post, path = "/v1/auth/verify-email", tag = "auth", security(("bearer" = [])),
    request_body = VerifyEmailRequest,
    responses(
        (status = 204, description = "Verified (also when already verified)"),
        (status = 400, description = "`invalid_code` (wrong, expired, used or too many attempts)", body = Problem),
        (status = 401, body = Problem),
    ))]
pub async fn verify_email(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<VerifyEmailRequest>,
) -> Result<StatusCode, ApiError> {
    service::verify_email(&state, user, &req.code).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Send a new verification code.
#[utoipa::path(post, path = "/v1/auth/verify-email/resend", tag = "auth", security(("bearer" = [])),
    responses(
        (status = 202, description = "Code sent"),
        (status = 409, description = "`already_verified`", body = Problem),
        (status = 429, description = "`rate_limited` (1 per minute, 5 per hour)", body = Problem),
    ))]
pub async fn resend_verification(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    service::resend_verification(&state, user).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Request a password reset code. The answer never says whether the email exists.
#[utoipa::path(post, path = "/v1/auth/password/forgot", tag = "auth",
    request_body = ForgotPasswordRequest,
    responses(
        (status = 202, description = "A code was sent if the account exists"),
        (status = 422, description = "`invalid_email`", body = Problem),
        (status = 429, body = Problem),
    ))]
pub async fn forgot_password(
    State(state): State<AppState>,
    Json(req): Json<ForgotPasswordRequest>,
) -> Result<StatusCode, ApiError> {
    service::forgot_password(&state, &req.email).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Set a new password with the emailed code. Revokes every session.
#[utoipa::path(post, path = "/v1/auth/password/reset", tag = "auth",
    request_body = ResetPasswordRequest,
    responses(
        (status = 204),
        (status = 400, description = "`invalid_code`", body = Problem),
        (status = 422, description = "`weak_password`", body = Problem),
        (status = 429, body = Problem),
    ))]
pub async fn reset_password(
    State(state): State<AppState>,
    ctx: Ctx,
    Json(req): Json<ResetPasswordRequest>,
) -> Result<StatusCode, ApiError> {
    service::reset_password(&state, &ctx, req).await?;
    Ok(StatusCode::NO_CONTENT)
}
