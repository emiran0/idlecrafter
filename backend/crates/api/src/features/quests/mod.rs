//! The quest tree (GAME_DESIGN §8, D31): open quests with progress, claiming rewards.

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{get, post};

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/quests", get(handlers::list))
        .route("/quests/{key}/claim", post(handlers::claim))
}
