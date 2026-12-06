//! `outbox`: events that must leave the process, written in the caller's transaction and
//! announced with `NOTIFY outbox` (delivered on commit). Delivery is Phase 8.

use sqlx::PgConnection;
use time::OffsetDateTime;

pub const CHANNEL: &str = "outbox";

pub async fn push(
    conn: &mut PgConnection,
    topic: &str,
    payload: &serde_json::Value,
    at: OffsetDateTime,
) -> Result<i64, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "INSERT INTO outbox (topic, payload, created_at) VALUES ($1, $2, $3) RETURNING id",
        topic,
        payload,
        at
    )
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(id.to_string())
        .execute(conn)
        .await?;
    Ok(id)
}
