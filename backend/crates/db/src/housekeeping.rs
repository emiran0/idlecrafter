//! Periodic cleanup (BACKEND §6). Runs under a session advisory lock so only one instance
//! does it.

use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

/// Fight reports are kept this long (D37).
pub const BATTLE_RETENTION_DAYS: i64 = 7;

/// Chat messages are kept this long, unless under an open report (D41).
pub const CHAT_RETENTION_DAYS: i64 = 30;

/// The action history (`audit_log`) is kept this long, as the privacy policy says (D61).
pub const AUDIT_RETENTION_DAYS: i64 = 365;

/// Most audit rows looked at per run, oldest first. The table has no index on `created_at`
/// alone, so the purge walks the primary key instead of scanning everything every 10 minutes.
const AUDIT_BATCH: i64 = 10_000;

/// Arbitrary constant identifying the housekeeping advisory lock.
const LOCK_KEY: i64 = 0x1d1e_c4af_0001;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Purged {
    pub idempotency_keys: u64,
    pub sessions: u64,
    pub email_codes: u64,
    pub outbox: u64,
    pub battles: u64,
    pub listings_expired: u64,
    pub ws_tickets: u64,
    pub chat_messages: u64,
    pub apple_nonces: u64,
    pub audit_log: u64,
}

/// Deletes expired rows. Returns `None` if another instance holds the lock.
pub async fn run(pool: &PgPool, now: OffsetDateTime) -> Result<Option<Purged>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let got = sqlx::query_scalar!(r#"SELECT pg_try_advisory_lock($1) AS "got!""#, LOCK_KEY)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(None);
    }
    let result = purge(&mut conn, now).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(LOCK_KEY)
        .execute(&mut *conn)
        .await?;
    result.map(Some)
}

async fn purge(conn: &mut sqlx::PgConnection, now: OffsetDateTime) -> Result<Purged, sqlx::Error> {
    let idempotency_keys = sqlx::query!(
        "DELETE FROM idempotency_keys WHERE created_at < $1",
        now - Duration::hours(24)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let sessions = sqlx::query!(
        "DELETE FROM sessions WHERE refresh_expires_at < $1",
        now - Duration::days(7)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let email_codes = sqlx::query!(
        "DELETE FROM email_codes WHERE expires_at < $1",
        now - Duration::days(1)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    // Delivery is live-only (D41): a day of routed rows is plenty for debugging. Rows no instance
    // routed (none running) go after 3 days.
    let outbox = sqlx::query!(
        "DELETE FROM outbox WHERE delivered_at < $1 OR (delivered_at IS NULL AND created_at < $2)",
        now - Duration::days(1),
        now - Duration::days(3)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let battles = sqlx::query!(
        "DELETE FROM battles WHERE created_at < $1",
        now - Duration::days(BATTLE_RETENTION_DAYS)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    // Expired listings leave the market; their escrow returns at the seller's next request.
    let listings_expired = sqlx::query!(
        "UPDATE market_listings SET status = 'expired', closed_at = $1
         WHERE status = 'active' AND expires_at <= $1",
        now
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let ws_tickets = sqlx::query!("DELETE FROM ws_tickets WHERE expires_at < $1", now)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    let chat_messages = sqlx::query!(
        "DELETE FROM chat_messages m WHERE m.created_at < $1
           AND NOT EXISTS (SELECT 1 FROM chat_reports r WHERE r.message_id = m.id AND r.status = 'open')",
        now - Duration::days(CHAT_RETENTION_DAYS)
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    // The token of a used nonce is refused by then anyway.
    let apple_nonces = sqlx::query!("DELETE FROM apple_nonces WHERE expires_at < $1", now)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    // Ids follow insertion order, so the oldest rows are the lowest ids.
    let audit_log = sqlx::query!(
        "DELETE FROM audit_log
         WHERE id IN (SELECT id FROM audit_log ORDER BY id LIMIT $2) AND created_at < $1",
        now - Duration::days(AUDIT_RETENTION_DAYS),
        AUDIT_BATCH
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(Purged {
        idempotency_keys,
        sessions,
        email_codes,
        outbox,
        battles,
        listings_expired,
        ws_tickets,
        chat_messages,
        apple_nonces,
        audit_log,
    })
}
