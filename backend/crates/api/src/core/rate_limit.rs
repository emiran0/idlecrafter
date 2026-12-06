//! Rate-limit classes (backend/CLAUDE.md: every endpoint has one). Applied as route layers.
//!
//! | Class | Key | Endpoints |
//! |---|---|---|
//! | `auth` | client IP | register, login, password forgot/reset |
//! | `refresh` | client IP | refresh |
//! | `user` | user id (in [`AuthUser`](super::extract::AuthUser)) | every authenticated endpoint |
//! | `public` | client IP | `/assets` (dev only) |
//! | `ws` | client IP | `GET /ws` (the upgrade; chat inside the socket has its own limit) |
//!
//! Login adds a per-identifier limit and failure backoff; register a global signup limit.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

use super::error::ApiError;
use super::extract::Ctx;
use super::state::AppState;

pub async fn auth_class(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let ip = Ctx::from_parts(&parts, &state).ip;
    state
        .limiters
        .auth_ip
        .hit(&ip.to_string(), state.now_secs())?;
    Ok(next.run(Request::from_parts(parts, body)).await)
}

pub async fn refresh_class(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let ip = Ctx::from_parts(&parts, &state).ip;
    state
        .limiters
        .refresh_ip
        .hit(&ip.to_string(), state.now_secs())?;
    Ok(next.run(Request::from_parts(parts, body)).await)
}

pub async fn public_class(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let ip = Ctx::from_parts(&parts, &state).ip;
    state
        .limiters
        .public_ip
        .hit(&ip.to_string(), state.now_secs())?;
    Ok(next.run(Request::from_parts(parts, body)).await)
}

pub async fn ws_class(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();
    let ip = Ctx::from_parts(&parts, &state).ip;
    state
        .limiters
        .ws_ip
        .hit(&ip.to_string(), state.now_secs())?;
    Ok(next.run(Request::from_parts(parts, body)).await)
}
