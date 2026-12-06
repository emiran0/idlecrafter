//! Producers: enable and disable tools (GAME_DESIGN production).

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::patch;

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/equipment/{id}", patch(handlers::set_enabled))
}
