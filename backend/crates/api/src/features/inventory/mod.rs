//! Inventory: quick-sell to the game and using consumables.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::post;

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/inventory/sell", post(handlers::sell))
        .route("/items/{key}/use", post(handlers::use_item))
}
