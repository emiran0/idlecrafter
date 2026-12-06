use axum::extract::State;
use axum::http::StatusCode;
use uuid::Uuid;

use super::dto::{FriendsResponse, RequestsResponse, SendRequest, SendResult};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Json, Path};
use crate::core::state::AppState;

/// Your friends.
#[utoipa::path(get, path = "/v1/friends", tag = "friends", security(("bearer" = [])),
    responses((status = 200, body = FriendsResponse), (status = 401, body = Problem)))]
pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<FriendsResponse>, ApiError> {
    service::list(&state, user).await.map(axum::Json)
}

/// Remove a friend.
#[utoipa::path(delete, path = "/v1/friends/{user_id}", tag = "friends", security(("bearer" = [])),
    params(("user_id" = Uuid, Path, description = "The friend's user id")),
    responses((status = 204), (status = 404, description = "`not_friends`", body = Problem)))]
pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(other): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    service::remove(&state, user, other).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Pending requests you received and sent.
#[utoipa::path(get, path = "/v1/friends/requests", tag = "friends", security(("bearer" = [])),
    responses((status = 200, body = RequestsResponse), (status = 401, body = Problem)))]
pub async fn requests(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<RequestsResponse>, ApiError> {
    service::requests(&state, user).await.map(axum::Json)
}

/// Send a friend request by username. If they already asked you, you become friends at once.
#[utoipa::path(post, path = "/v1/friends/requests", tag = "friends", security(("bearer" = [])),
    request_body = SendRequest,
    responses((status = 201, description = "Request sent", body = SendResult),
              (status = 200, description = "They had asked you: now friends", body = SendResult),
              (status = 404, description = "`user_not_found`", body = Problem),
              (status = 409, description = "`already_friends`, `request_exists`, `friend_limit`, `pending_limit`", body = Problem),
              (status = 422, description = "`cannot_friend_self`", body = Problem)))]
pub async fn send(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<SendRequest>,
) -> Result<(StatusCode, axum::Json<SendResult>), ApiError> {
    let (status, result) = service::send(&state, user, &req.username).await?;
    Ok((status, axum::Json(result)))
}

/// Accept a request you received.
#[utoipa::path(post, path = "/v1/friends/requests/{id}/accept", tag = "friends", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")),
    responses((status = 204), (status = 404, description = "`request_not_found`", body = Problem),
              (status = 409, description = "`friend_limit`", body = Problem)))]
pub async fn accept(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    service::accept(&state, user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Decline a request you received.
#[utoipa::path(post, path = "/v1/friends/requests/{id}/decline", tag = "friends", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")),
    responses((status = 204), (status = 404, description = "`request_not_found`", body = Problem)))]
pub async fn decline(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    service::decline(&state, user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Cancel a request you sent.
#[utoipa::path(delete, path = "/v1/friends/requests/{id}", tag = "friends", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")),
    responses((status = 204), (status = 404, description = "`request_not_found`", body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    service::cancel(&state, user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
