use axum::http::StatusCode;
use time::Duration;
use uuid::Uuid;

use super::dto::TicketResponse;
use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::realtime::{Full, Registration};
use crate::core::state::AppState;

/// Ticket lifetime (BACKEND §4).
pub const TICKET_TTL_SECS: u32 = 30;

pub async fn issue_ticket(state: &AppState, user: AuthUser) -> Result<TicketResponse, ApiError> {
    let token = auth::token::new_token()?;
    let expires = state.clock.now() + Duration::seconds(i64::from(TICKET_TTL_SECS));
    let mut conn = state.pool.acquire().await?;
    db::ws_tickets::insert(
        &mut conn,
        &token.hash,
        user.user_id,
        user.session_id,
        expires,
    )
    .await?;
    Ok(TicketResponse {
        ticket: token.secret,
        expires_in: TICKET_TTL_SECS,
    })
}

/// A consumed ticket and its place in the hub, ready for the socket task.
pub struct Opened {
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub registration: Registration,
}

/// Consumes the ticket and registers the socket (refused here, before the upgrade, when a cap
/// is reached).
pub async fn open(state: &AppState, ticket: &str) -> Result<Opened, ApiError> {
    if ticket.is_empty() || ticket.len() > auth::token::MAX_TOKEN_LEN {
        return Err(ApiError::unauthorized());
    }
    let hash = auth::token::hash_token(ticket);
    let mut conn = state.pool.acquire().await?;
    let found = db::ws_tickets::consume(&mut conn, &hash, state.clock.now())
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let mutes = db::chat::muted_ids(&mut conn, found.user_id).await?;
    let registration = state
        .hub
        .register(found.user_id, mutes)
        .map_err(|full| match full {
            Full::Server => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "server_busy",
                "Too many open connections; try again later",
            ),
            Full::User => ApiError::new(
                StatusCode::CONFLICT,
                "too_many_connections",
                "Too many open connections for this account",
            ),
        })?;
    Ok(Opened {
        user_id: found.user_id,
        family_id: found.family_id,
        registration,
    })
}
