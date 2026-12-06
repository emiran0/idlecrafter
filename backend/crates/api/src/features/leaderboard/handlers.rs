use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;

use super::dto::{LeaderboardPage, MyRank, PageQuery};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::AuthUser;
use crate::core::state::AppState;

/// The all-time leaderboard: total level ↓, total XP ↓, earliest to reach it first. Pages
/// chain with `next_cursor`; the first page is cached for about 30 s.
#[utoipa::path(get, path = "/v1/leaderboard", tag = "leaderboard", security(("bearer" = [])),
    params(PageQuery),
    responses((status = 200, body = LeaderboardPage),
              (status = 400, description = "`invalid_cursor`, `invalid_query`", body = Problem),
              (status = 422, description = "`invalid_limit`", body = Problem)))]
pub async fn page(
    State(state): State<AppState>,
    _user: AuthUser,
    q: Result<Query<PageQuery>, QueryRejection>,
) -> Result<axum::Json<LeaderboardPage>, ApiError> {
    let Query(q) = q.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "Invalid query string",
        )
    })?;
    service::page(&state, q).await.map(axum::Json)
}

/// The caller's rank (exact, not cached).
#[utoipa::path(get, path = "/v1/leaderboard/me", tag = "leaderboard", security(("bearer" = [])),
    responses((status = 200, body = MyRank), (status = 401, body = Problem)))]
pub async fn me(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<MyRank>, ApiError> {
    service::me(&state, user).await.map(axum::Json)
}
