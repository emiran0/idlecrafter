//! Global chat, personal mutes and reports (GAME_DESIGN §12, D10, D41). Messages are sent
//! over the WebSocket (`chat.send`, registered in [`ws_handlers`]).

pub mod dto;
pub mod handlers;
pub(crate) mod service;
#[cfg(test)]
mod tests;

use axum::Router;
use axum::routing::{delete, get, post};

use crate::core::error::ApiError;
use crate::core::realtime::{Handler, HandlerFuture, WsCaller};
use crate::core::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/chat/history", get(handlers::history))
        .route("/chat/mutes", get(handlers::mutes).post(handlers::mute))
        .route("/chat/mutes/{user_id}", delete(handlers::unmute))
        .route("/chat/reports", post(handlers::report))
}

/// Client frames this feature answers.
pub fn ws_handlers() -> [(&'static str, Handler); 1] {
    [("chat.send", send_frame)]
}

fn send_frame(state: AppState, caller: WsCaller, data: serde_json::Value) -> HandlerFuture {
    Box::pin(async move {
        let msg: dto::SendMessage = serde_json::from_value(data)
            .map_err(|_| ApiError::validation("invalid_frame", "chat.send needs { text }"))?;
        service::send(&state, caller.user_id, &msg.text).await?;
        Ok(())
    })
}
