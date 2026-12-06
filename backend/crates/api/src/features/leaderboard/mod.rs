//! All-time leaderboard (GAME_DESIGN §10) over the `player_rank` projection.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::get;

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/leaderboard", get(handlers::page))
        .route("/leaderboard/me", get(handlers::me))
}
