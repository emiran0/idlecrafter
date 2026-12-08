//! The socket gateway (BACKEND §4, D41): `POST /ws/ticket`, then `GET /ws?ticket=`.

pub mod dto;
pub mod handlers;
pub(crate) mod service;
mod socket;
#[cfg(test)]
mod tests;

use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::{Extension, Router};

use crate::core::rate_limit;
use crate::core::realtime::WsHandlers;
use crate::core::state::AppState;

/// `handlers` answers client frames (`chat.send`, …); `app.rs` collects them from the features.
pub fn router(state: &AppState, handlers: WsHandlers) -> Router<AppState> {
    let upgrade = Router::new()
        .route("/ws", get(handlers::connect))
        .route_layer(from_fn_with_state(state.clone(), rate_limit::ws_class))
        .layer(Extension(handlers));
    Router::new()
        .route("/ws/ticket", post(handlers::ticket))
        .merge(upgrade)
}
