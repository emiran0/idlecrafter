//! `outbox`: events that must leave the process, written in the caller's transaction and
//! announced with `NOTIFY outbox <id>` (delivered on commit). Each API instance listens and
//! routes rows to its own sockets (`api::core::realtime`, D41).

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

#[derive(Debug, Clone)]
pub struct Row {
    pub id: i64,
    pub topic: String,
    pub payload: serde_json::Value,
}

/// The rows with these ids, oldest first.
pub async fn fetch(conn: &mut PgConnection, ids: &[i64]) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        "SELECT id, topic, payload FROM outbox WHERE id = ANY($1) ORDER BY id",
        ids
    )
    .fetch_all(conn)
    .await
}

/// Rows after `after`, oldest first (catch-up after a lost listener connection).
pub async fn after(
    conn: &mut PgConnection,
    after: i64,
    limit: i64,
) -> Result<Vec<Row>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        "SELECT id, topic, payload FROM outbox WHERE id > $1 ORDER BY id LIMIT $2",
        after,
        limit
    )
    .fetch_all(conn)
    .await
}

/// The newest id (0 when empty).
pub async fn max_id(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT COALESCE(max(id), 0) AS "id!" FROM outbox"#)
        .fetch_one(conn)
        .await
}

/// Marks rows as routed by at least one instance.
pub async fn mark_delivered(
    conn: &mut PgConnection,
    ids: &[i64],
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE outbox SET delivered_at = $2 WHERE id = ANY($1) AND delivered_at IS NULL",
        ids,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}
