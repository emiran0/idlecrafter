//! Achievements (GAME_DESIGN §9): granted automatically; this shows progress.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::get;

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/achievements", get(handlers::list))
}
