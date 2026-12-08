//! `ws_tickets`: single-use, short-lived tickets that open one WebSocket (BACKEND §4).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

pub async fn insert(
    conn: &mut PgConnection,
    hash: &[u8],
    user_id: Uuid,
    session_id: Uuid,
    expires_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO ws_tickets (hash, user_id, session_id, expires_at) VALUES ($1, $2, $3, $4)",
        hash,
        user_id,
        session_id,
        expires_at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// What a consumed ticket opens.
#[derive(Debug, Clone, Copy)]
pub struct Ticket {
    pub user_id: Uuid,
    pub family_id: Uuid,
}

/// Deletes the ticket and returns its owner if it was unexpired, its session is still live and
/// the account isn't banned (D47).
/// A ticket works once, whatever the outcome.
pub async fn consume(
    conn: &mut PgConnection,
    hash: &[u8],
    now: OffsetDateTime,
) -> Result<Option<Ticket>, sqlx::Error> {
    sqlx::query_as!(
        Ticket,
        "WITH t AS (DELETE FROM ws_tickets WHERE hash = $1 RETURNING user_id, session_id, expires_at)
         SELECT t.user_id, s.family_id
         FROM t JOIN sessions s ON s.id = t.session_id JOIN users u ON u.id = t.user_id
         WHERE t.expires_at > $2 AND s.revoked_at IS NULL AND s.refresh_expires_at > $2
           AND u.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM user_sanctions b
                           WHERE b.user_id = u.id AND b.kind = 'ban' AND b.lifted_at IS NULL
                             AND (b.until IS NULL OR b.until > $2))",
        hash,
        now
    )
    .fetch_optional(conn)
    .await
}
