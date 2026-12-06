//! The player's settled state (`GET /me/state`, ARCHITECTURE §5 read path).

pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::get;

use crate::core::state::AppState;

/// Authenticated (`user` rate-limit class via `AuthUser`).
pub fn router() -> Router<AppState> {
    Router::new().route("/me/state", get(handlers::state))
}
