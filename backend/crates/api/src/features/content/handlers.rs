use axum::extract::State;
use axum::http::{HeaderMap, header};
use axum::response::Response;

use super::service;

use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Path};
use crate::core::state::AppState;

/// All game content: `{ version, config, entries: { <kind>: [...] }, icons: { <key>: url } }`.
/// Send `If-None-Match` with the last `ETag` to get `304`.
#[utoipa::path(get, path = "/v1/content", tag = "content", security(("bearer" = [])),
    params(("If-None-Match" = Option<String>, Header, description = "ETag from a previous response")),
    responses(
        (status = 200, description = "The bundle", content_type = "application/json", body = Object,
            headers(("ETag" = String, description = "Send back as `If-None-Match`"))),
        (status = 304, description = "Unchanged"),
        (status = 401, body = Problem),
    ))]
pub async fn content(
    State(state): State<AppState>,
    _user: AuthUser,
    headers: HeaderMap,
) -> Response {
    let inm = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok());
    service::bundle(&state, inm)
}

/// A content icon by hash. Dev only (`SERVE_ASSETS=true`); Caddy serves these in production.
#[utoipa::path(get, path = "/assets/{file}", tag = "content",
    params(("file" = String, Path, description = "`<hash>.png` from the bundle's icon URLs")),
    responses((status = 200, description = "PNG", content_type = "image/png"),
              (status = 404, body = Problem), (status = 429, body = Problem)))]
pub async fn asset(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, ApiError> {
    service::icon(&state, &file)
}
