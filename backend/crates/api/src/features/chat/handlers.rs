use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use uuid::Uuid;

use super::dto::{
    HistoryPage, HistoryQuery, MuteRequest, MutesResponse, ReportCreated, ReportRequest,
};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Json, Path};
use crate::core::state::AppState;

/// Recent global chat, newest first, without users you muted. Sending happens over the
/// WebSocket (`chat.send`).
#[utoipa::path(get, path = "/v1/chat/history", tag = "chat", security(("bearer" = [])),
    params(HistoryQuery),
    responses((status = 200, body = HistoryPage),
              (status = 422, description = "`invalid_query`, `invalid_limit`", body = Problem)))]
pub async fn history(
    State(state): State<AppState>,
    user: AuthUser,
    q: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<axum::Json<HistoryPage>, ApiError> {
    let Query(q) = q.map_err(|_| ApiError::validation("invalid_query", "bad query parameters"))?;
    service::history(&state, user, q).await.map(axum::Json)
}

/// Users you muted.
#[utoipa::path(get, path = "/v1/chat/mutes", tag = "chat", security(("bearer" = [])),
    responses((status = 200, body = MutesResponse), (status = 401, body = Problem)))]
pub async fn mutes(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<MutesResponse>, ApiError> {
    service::mutes(&state, user).await.map(axum::Json)
}

/// Mute a user: their messages disappear for you on every device. Idempotent.
#[utoipa::path(post, path = "/v1/chat/mutes", tag = "chat", security(("bearer" = [])),
    request_body = MuteRequest,
    responses((status = 204),
              (status = 404, description = "`user_not_found`", body = Problem),
              (status = 409, description = "`mute_limit`", body = Problem),
              (status = 422, description = "`cannot_mute_self`", body = Problem)))]
pub async fn mute(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<MuteRequest>,
) -> Result<StatusCode, ApiError> {
    service::mute(&state, user, req.user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Unmute a user. Idempotent.
#[utoipa::path(delete, path = "/v1/chat/mutes/{user_id}", tag = "chat", security(("bearer" = [])),
    params(("user_id" = Uuid, Path, description = "The muted user's id")),
    responses((status = 204), (status = 401, body = Problem)))]
pub async fn unmute(
    State(state): State<AppState>,
    user: AuthUser,
    Path(other): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    service::unmute(&state, user, other).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Report a message to the moderators. Needs a verified email.
#[utoipa::path(post, path = "/v1/chat/reports", tag = "chat", security(("bearer" = [])),
    request_body = ReportRequest,
    responses((status = 201, body = ReportCreated),
              (status = 403, description = "`email_not_verified`", body = Problem),
              (status = 404, description = "`message_not_found`", body = Problem),
              (status = 409, description = "`already_reported`", body = Problem),
              (status = 422, description = "`cannot_report_own`, `note_too_long`", body = Problem)))]
pub async fn report(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<ReportRequest>,
) -> Result<(StatusCode, axum::Json<ReportCreated>), ApiError> {
    let created = service::report(&state, user, req).await?;
    Ok((StatusCode::CREATED, axum::Json(created)))
}
