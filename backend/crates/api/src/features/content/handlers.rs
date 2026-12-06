use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::core::error::{ApiError, Problem};
use crate::core::extract::{AuthUser, Path};
use crate::core::state::AppState;

/// All game content: `{ version, config, entries: { <kind>: [...] }, icons: { <key>: url } }`.
/// Send `If-None-Match` with the last `ETag` to get `304`.
#[utoipa::path(get, path = "/v1/content", tag = "content", security(("bearer" = [])),
    params(("If-None-Match" = Option<String>, Header, description = "ETag from a previous response")),
    responses(
        (status = 200, description = "The bundle", content_type = "application/json", body = Object),
        (status = 304, description = "Unchanged"),
        (status = 401, body = Problem),
    ))]
pub async fn content(
    State(state): State<AppState>,
    _user: AuthUser,
    headers: HeaderMap,
) -> Response {
    let bundle = &state.bundle;
    let etag = HeaderValue::from_str(&bundle.etag).ok();
    let matches = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            // Weak comparison (RFC 9110 §13.1.2): `W/"x"` matches `"x"`.
            v.split(',')
                .map(str::trim)
                .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == bundle.etag)
        });
    let mut res = if matches {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        (
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            bundle.body.clone(),
        )
            .into_response()
    };
    if let Some(etag) = etag {
        res.headers_mut().insert(header::ETAG, etag);
    }
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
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
    let bytes = state
        .bundle
        .icons
        .get(&file)
        .ok_or_else(ApiError::not_found)?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("image/png")),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ),
        ],
        bytes.clone(),
    )
        .into_response())
}
