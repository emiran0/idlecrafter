//! Global sanctions at request time (D47). Bans are enforced where sessions are resolved
//! (`db::sessions`); login, chat and the market ask here for a stable error.

use axum::http::StatusCode;
use db::sanctions::Kind;
use sqlx::PgConnection;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::error::ApiError;

/// `Ok` unless `user` has an active sanction of `kind`; then the matching `403`.
pub async fn ensure_clear(
    conn: &mut PgConnection,
    user: Uuid,
    kind: Kind,
    now: OffsetDateTime,
) -> Result<(), ApiError> {
    let Some(until) = db::sanctions::active(conn, user, kind, now).await? else {
        return Ok(());
    };
    let (code, title) = match kind {
        Kind::Ban => ("account_suspended", "This account is suspended"),
        Kind::Mute => ("chat_muted", "You can't send chat messages right now"),
        Kind::MarketFreeze => ("market_frozen", "Your market access is frozen"),
    };
    let detail = match until.and_then(|t| t.format(&Rfc3339).ok()) {
        Some(t) => format!("until {t}"),
        None => "until further notice".to_owned(),
    };
    Err(ApiError::new(StatusCode::FORBIDDEN, code, title).detail(detail))
}
