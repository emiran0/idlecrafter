use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::core::error::ApiError;
use crate::core::state::AppState;

/// `true` if `If-None-Match` names the current bundle. Weak comparison (RFC 9110 §13.1.2):
/// `W/"x"` matches `"x"`.
fn not_modified(etag: &str, if_none_match: Option<&str>) -> bool {
    if_none_match.is_some_and(|v| {
        v.split(',')
            .map(str::trim)
            .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t) == etag)
    })
}

/// The bundle, or `304` when the client already has it.
pub fn bundle(state: &AppState, if_none_match: Option<&str>) -> Response {
    let bundle = &state.bundle;
    let mut res = if not_modified(&bundle.etag, if_none_match) {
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
    if let Ok(etag) = HeaderValue::from_str(&bundle.etag) {
        res.headers_mut().insert(header::ETAG, etag);
    }
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

/// An icon by `<hash>.png`. Only an in-memory lookup: the name never touches the disk.
pub fn icon(state: &AppState, file: &str) -> Result<Response, ApiError> {
    let bytes = state
        .bundle
        .icons
        .get(file)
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

#[cfg(test)]
mod unit {
    #[test]
    fn etag_matching() {
        let e = "\"abc\"";
        assert!(super::not_modified(e, Some("\"abc\"")));
        assert!(super::not_modified(e, Some("W/\"abc\"")));
        assert!(super::not_modified(e, Some("\"x\", \"abc\"")));
        assert!(super::not_modified(e, Some("*")));
        assert!(!super::not_modified(e, Some("\"abd\"")));
        assert!(!super::not_modified(e, None));
    }
}
