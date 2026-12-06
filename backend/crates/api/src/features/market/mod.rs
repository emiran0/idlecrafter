//! The player market (GAME_DESIGN §11, D40): listings with escrow, buying, cancelling,
//! expiry, fees and price history.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{delete, get, post};

use crate::core::state::AppState;

/// Authenticated (`user` rate-limit class). Listing and buying also need a verified email
/// (D22).
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/market/listings",
            get(handlers::browse).post(handlers::create),
        )
        .route("/market/listings/{id}", delete(handlers::cancel))
        .route("/market/listings/{id}/buy", post(handlers::buy))
        .route("/market/me", get(handlers::me))
        .route("/market/history", get(handlers::history))
}
