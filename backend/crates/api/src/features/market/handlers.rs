use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use uuid::Uuid;

use super::dto::{
    BrowsePage, BrowseQuery, BuyRequest, CreateListing, History, HistoryQuery, MyMarket,
};
use super::service;
use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Ctx, Json, Path};
use crate::core::gameplay::{Caller, GameResponse, IdempotencyKey};
use crate::core::state::AppState;

fn bad_query(_: QueryRejection) -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "invalid_query",
        "Invalid query string",
    )
}

/// Active listings, cheapest first (then oldest).
#[utoipa::path(get, path = "/v1/market/listings", tag = "market", security(("bearer" = [])),
    params(BrowseQuery),
    responses((status = 200, body = BrowsePage),
              (status = 400, description = "`invalid_cursor`, `invalid_query`", body = Problem),
              (status = 422, description = "`invalid_limit`, `invalid_key`", body = Problem)))]
pub async fn browse(
    State(state): State<AppState>,
    _user: AuthUser,
    q: Result<Query<BrowseQuery>, QueryRejection>,
) -> Result<axum::Json<BrowsePage>, ApiError> {
    let Query(q) = q.map_err(bad_query)?;
    service::browse(&state, q).await.map(axum::Json)
}

/// List items (escrowed until sold, cancelled or expired) or an idle instance.
#[utoipa::path(post, path = "/v1/market/listings", tag = "market", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = CreateListing,
    responses((status = 200, description = "`listing` is present", body = GameResponse),
              (status = 403, description = "`email_not_verified` or `market_frozen`", body = Problem),
              (status = 404, body = Problem),
              (status = 409, description = "`untradable`, `insufficient_items`, `price_out_of_range`, `instance_in_use`, `not_ready`", body = Problem),
              (status = 422, description = "`invalid_listing`, `invalid_quantity`, `invalid_key`", body = Problem)))]
pub async fn create(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Json(req): Json<CreateListing>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::create(&state, caller, req).await
}

/// Cancel your active listing; the unsold remainder comes back at once.
#[utoipa::path(delete, path = "/v1/market/listings/{id}", tag = "market", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Listing id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID")),
    responses((status = 200, body = GameResponse),
              (status = 403, description = "`market_frozen`", body = Problem),
              (status = 404, description = "`listing_not_found`", body = Problem),
              (status = 409, description = "`listing_unavailable`", body = Problem)))]
pub async fn cancel(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::cancel(&state, caller, id).await
}

/// Buy from a listing. The seller receives the proceeds (minus the fee) at their next request.
#[utoipa::path(post, path = "/v1/market/listings/{id}/buy", tag = "market", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Listing id"),
           ("Idempotency-Key" = Option<String>, Header, description = "UUID; retries return the stored response")),
    request_body = BuyRequest,
    responses((status = 200, description = "`trade` is present", body = GameResponse),
              (status = 403, description = "`email_not_verified` or `market_frozen`", body = Problem),
              (status = 404, description = "`listing_not_found`", body = Problem),
              (status = 409, description = "`cannot_buy_own`, `listing_unavailable`, `insufficient_quantity`, `insufficient_gold`", body = Problem),
              (status = 422, description = "`invalid_quantity`", body = Problem)))]
pub async fn buy(
    State(state): State<AppState>,
    ctx: Ctx,
    user: AuthUser,
    idempotency: IdempotencyKey,
    Path(id): Path<Uuid>,
    Json(req): Json<BuyRequest>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        user,
        ctx: &ctx,
        idempotency,
    };
    service::buy(&state, caller, id, req).await
}

/// Your active listings and recent trades (proceeds are collected first).
#[utoipa::path(get, path = "/v1/market/me", tag = "market", security(("bearer" = [])),
    responses((status = 200, body = MyMarket), (status = 401, body = Problem)))]
pub async fn me(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<MyMarket>, ApiError> {
    service::me(&state, user).await.map(axum::Json)
}

/// Daily price statistics of an item (default the last 30 days, at most 90).
#[utoipa::path(get, path = "/v1/market/history", tag = "market", security(("bearer" = [])),
    params(HistoryQuery),
    responses((status = 200, body = History),
              (status = 400, description = "`invalid_query`", body = Problem),
              (status = 422, description = "`invalid_key`, `invalid_time`, `invalid_range`", body = Problem)))]
pub async fn history(
    State(state): State<AppState>,
    _user: AuthUser,
    q: Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<axum::Json<History>, ApiError> {
    let Query(q) = q.map_err(bad_query)?;
    service::history(&state, q).await.map(axum::Json)
}
