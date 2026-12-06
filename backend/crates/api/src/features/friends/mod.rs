//! Friends and friend requests (GAME_DESIGN §12, D39).

pub mod dto;
pub mod handlers;
mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{delete, get, post};

use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/friends", get(handlers::list))
        .route("/friends/{user_id}", delete(handlers::remove))
        .route(
            "/friends/requests",
            get(handlers::requests).post(handlers::send),
        )
        .route("/friends/requests/{id}", delete(handlers::cancel))
        .route("/friends/requests/{id}/accept", post(handlers::accept))
        .route("/friends/requests/{id}/decline", post(handlers::decline))
}
