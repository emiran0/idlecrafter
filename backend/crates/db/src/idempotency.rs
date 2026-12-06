//! `idempotency_keys`: stored responses for retried mutating requests (BACKEND §3).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Stored {
    pub request_hash: Vec<u8>,
    pub status: i16,
    pub response: serde_json::Value,
}

/// The stored response for `key`, if any and not older than `since`.
pub async fn get(
    conn: &mut PgConnection,
    user_id: Uuid,
    key: Uuid,
    since: OffsetDateTime,
) -> Result<Option<Stored>, sqlx::Error> {
    sqlx::query_as!(
        Stored,
        "SELECT request_hash, status, response FROM idempotency_keys
         WHERE user_id = $1 AND key = $2 AND created_at > $3",
        user_id,
        key,
        since
    )
    .fetch_optional(conn)
    .await
}

pub struct New<'a> {
    pub user_id: Uuid,
    pub key: Uuid,
    pub request_hash: &'a [u8],
    pub status: i16,
    pub response: &'a serde_json::Value,
    pub at: OffsetDateTime,
}

/// Stores a response. An expired row with the same key is replaced.
pub async fn put(conn: &mut PgConnection, n: New<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO idempotency_keys (user_id, key, request_hash, status, response, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (user_id, key) DO UPDATE
         SET request_hash = EXCLUDED.request_hash, status = EXCLUDED.status,
             response = EXCLUDED.response, created_at = EXCLUDED.created_at",
        n.user_id,
        n.key,
        n.request_hash,
        n.status,
        n.response,
        n.at,
    )
    .execute(conn)
    .await?;
    Ok(())
}
