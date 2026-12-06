//! `audit_log`: append-only record of security and economic actions.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct Entry<'a> {
    pub user_id: Option<Uuid>,
    pub action: &'a str,
    pub request_id: Option<&'a str>,
    pub payload: serde_json::Value,
    pub at: OffsetDateTime,
}

pub async fn record(conn: &mut PgConnection, e: Entry<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO audit_log (user_id, action, request_id, payload, created_at)
         VALUES ($1, $2, $3, $4, $5)",
        e.user_id,
        e.action,
        e.request_id,
        e.payload,
        e.at,
    )
    .execute(conn)
    .await?;
    Ok(())
}
