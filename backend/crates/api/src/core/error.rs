//! `ApiError` → RFC 9457 `application/problem+json` (BACKEND §3).
//!
//! Handlers return `ApiError`; it becomes a response carrying a [`Problem`] extension, and
//! [`render_problems`] (outermost middleware) writes the body with the request id. Internal
//! details are logged, never sent.

use axum::extract::Request;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// A client-facing error with a stable machine-readable `code`.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub title: &'static str,
    pub detail: Option<String>,
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub const fn new(status: StatusCode, code: &'static str, title: &'static str) -> Self {
        Self {
            status,
            code,
            title,
            detail: None,
            retry_after: None,
        }
    }

    #[must_use]
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Missing or invalid access token",
        )
    }

    pub fn invalid_credentials() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Invalid credentials",
        )
    }

    pub fn wrong_password() -> Self {
        Self::new(StatusCode::FORBIDDEN, "wrong_password", "Wrong password")
    }

    pub fn rate_limited(retry_after: u64) -> Self {
        Self {
            retry_after: Some(retry_after.max(1)),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Too many requests",
            )
        }
    }

    pub fn validation(code: &'static str, detail: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, code, "Invalid input").detail(detail)
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Not found")
    }

    /// Logs `err` server-side and hides it from the client.
    pub fn internal(err: &dyn std::fmt::Display) -> Self {
        tracing::error!(error = %err, "internal error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Internal server error",
        )
    }

    /// A passing problem on our side: logged, and the client may send the same request again.
    pub fn unavailable(err: &dyn std::fmt::Display) -> Self {
        tracing::error!(error = %err, "temporarily unavailable");
        Self {
            retry_after: Some(UNAVAILABLE_RETRY_SECS),
            ..Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Temporarily unavailable",
            )
        }
    }
}

/// Seconds a client should wait before repeating a request refused by [`ApiError::unavailable`].
const UNAVAILABLE_RETRY_SECS: u64 = 1;

/// Whether a database error is about the moment, not the request: the pool is full, the
/// connection was lost, Postgres is starting or stopping, or this transaction lost a lock race.
/// The transaction was rolled back (or its idempotency key answers the retry), so the same
/// request can be sent again.
fn is_transient(e: &sqlx::Error) -> bool {
    match e {
        sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::WorkerCrashed
        | sqlx::Error::Io(_)
        | sqlx::Error::Tls(_) => true,
        sqlx::Error::Database(db) => db.code().is_some_and(|c| {
            // SQLSTATE classes: 08 connection, 53 out of resources, 57P server shutdown or
            // startup; then deadlock, serialization failure, lock timeout, idle transaction.
            c.starts_with("08")
                || c.starts_with("53")
                || c.starts_with("57P")
                || matches!(c.as_ref(), "40P01" | "40001" | "55P03" | "25P03")
        }),
        _ => false,
    }
}

impl From<sqlx::Error> for ApiError {
    /// A passing database problem is a `503` the app repeats by itself; anything else is a bug
    /// and stays a `500` (D63).
    fn from(e: sqlx::Error) -> Self {
        if is_transient(&e) {
            Self::unavailable(&e)
        } else {
            Self::internal(&e)
        }
    }
}

impl From<auth::RngError> for ApiError {
    fn from(e: auth::RngError) -> Self {
        Self::internal(&e)
    }
}

impl From<auth::password::HashError> for ApiError {
    fn from(e: auth::password::HashError) -> Self {
        Self::internal(&e)
    }
}

impl From<auth::throttle::RetryAfter> for ApiError {
    fn from(r: auth::throttle::RetryAfter) -> Self {
        Self::rate_limited(r.0)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(r: JsonRejection) -> Self {
        // Fixed details: the rejection's own text is never sent (backend/CLAUDE.md).
        let (code, detail) = match r.status() {
            StatusCode::PAYLOAD_TOO_LARGE => ("body_too_large", "request body is too large"),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => (
                "unsupported_media_type",
                "expected Content-Type: application/json",
            ),
            _ => (
                "invalid_body",
                "request body is not valid JSON of the expected shape",
            ),
        };
        tracing::debug!(rejection = %r.body_text(), "request body rejected");
        Self::new(r.status(), code, "Invalid request body").detail(detail)
    }
}

/// The problem document (RFC 9457).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Problem {
    /// `/problems/<code>`.
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub status: u16,
    /// Stable machine-readable code (`invalid_credentials`, `rate_limited`, …).
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub request_id: Option<String>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let problem = Problem {
            kind: format!("/problems/{}", self.code),
            title: self.title.to_owned(),
            status: self.status.as_u16(),
            code: self.code.to_owned(),
            detail: self.detail,
            request_id: None,
        };
        let mut res = (self.status, axum::Json(&problem)).into_response();
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(secs) = self.retry_after
            && let Ok(v) = HeaderValue::from_str(&secs.to_string())
        {
            res.headers_mut().insert(header::RETRY_AFTER, v);
        }
        res.extensions_mut().insert(problem);
        res
    }
}

pub const REQUEST_ID: &str = "x-request-id";

/// Adds the request id to problem bodies, and turns axum's plain-text fallbacks (unknown
/// route, wrong method) into problems.
pub async fn render_problems(req: Request, next: Next) -> Response {
    let request_id = req
        .headers()
        .get(REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut res = next.run(req).await;
    if res.extensions().get::<Problem>().is_none() {
        let fallback = match res.status() {
            StatusCode::METHOD_NOT_ALLOWED => {
                ApiError::new(res.status(), "method_not_allowed", "Method not allowed")
            }
            StatusCode::REQUEST_TIMEOUT => {
                ApiError::new(res.status(), "timeout", "Request timed out")
            }
            _ => return res,
        };
        res = fallback.into_response();
    }
    let Some(problem) = res.extensions_mut().remove::<Problem>() else {
        return res;
    };
    let body = Problem {
        request_id,
        ..problem
    };
    let (mut parts, _) = res.into_parts();
    parts.headers.remove(header::CONTENT_LENGTH);
    match serde_json::to_vec(&body) {
        Ok(bytes) => Response::from_parts(parts, axum::body::Body::from(bytes)),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Fallback for unknown routes.
pub async fn not_found() -> ApiError {
    ApiError::not_found()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passing_database_errors_can_be_retried() {
        for e in [
            sqlx::Error::PoolTimedOut,
            sqlx::Error::Io(std::io::ErrorKind::ConnectionReset.into()),
        ] {
            let e = ApiError::from(e);
            assert_eq!(e.status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!((e.code, e.retry_after), ("unavailable", Some(1)));
        }
        let bug = ApiError::from(sqlx::Error::RowNotFound);
        assert_eq!(bug.status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
