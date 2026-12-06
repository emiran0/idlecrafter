//! Combat: biomes with unlock state, single fights (D17) and stored battle reports.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{get, post};

use crate::core::state::AppState;

/// Authenticated (`user` rate-limit class via `AuthUser`).
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/combat/biomes", get(handlers::biomes))
        .route("/combat/fights", post(handlers::fight))
        .route("/combat/fights/{id}", get(handlers::get_fight))
}
