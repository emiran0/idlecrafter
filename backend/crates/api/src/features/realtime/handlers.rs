use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{Query, State};
use axum::response::Response;

use super::dto::{ConnectQuery, TicketResponse};
use super::{service, socket};
use crate::core::error::{ApiError, Problem};
use crate::core::extract::AuthUser;
use crate::core::realtime::WsHandlers;
use crate::core::state::AppState;

/// A single-use ticket for opening a WebSocket (valid 30 s).
#[utoipa::path(post, path = "/v1/ws/ticket", tag = "realtime", security(("bearer" = [])),
    responses((status = 200, body = TicketResponse), (status = 401, body = Problem)))]
pub async fn ticket(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<axum::Json<TicketResponse>, ApiError> {
    service::issue_ticket(&state, user).await.map(axum::Json)
}

/// Opens the realtime socket. Frames are JSON `{ type, seq?, data }`. Server → client:
/// `chat.message`, `chat.deleted`, `chat.mute`, `player.event`, `ping`, `error`. Client → server:
/// `chat.send { text }` (optional `ref`, echoed on `error`), `pong`.
#[utoipa::path(get, path = "/v1/ws", tag = "realtime",
    params(ConnectQuery),
    responses((status = 101, description = "Switching to the WebSocket protocol"),
              (status = 401, description = "`unauthorized`: missing, used, expired or revoked ticket", body = Problem),
              (status = 409, description = "`too_many_connections` for this user", body = Problem),
              (status = 429, description = "`rate_limited`", body = Problem),
              (status = 503, description = "`server_busy`", body = Problem)))]
pub async fn connect(
    State(state): State<AppState>,
    Extension(handlers): Extension<WsHandlers>,
    query: Result<Query<ConnectQuery>, QueryRejection>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let ticket = query
        .ok()
        .and_then(|Query(q)| q.ticket)
        .ok_or_else(ApiError::unauthorized)?;
    let opened = service::open(&state, &ticket).await?;
    Ok(upgrade
        .max_message_size(socket::MAX_INBOUND)
        .max_frame_size(socket::MAX_INBOUND)
        .on_upgrade(move |ws| socket::run(state, handlers, ws, opened)))
}
