//! `chat_messages`, `chat_mutes`, `chat_reports` (D10, D41).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// A visible message, with the author's current username.
#[derive(Debug, Clone)]
pub struct Message {
    pub id: i64,
    pub user_id: Uuid,
    pub username: String,
    /// The author's total level; `None` until they have played.
    pub total_level: Option<i64>,
    pub body: String,
    pub created_at: OffsetDateTime,
}

/// Who may send: an active account, and whether its email is verified.
#[derive(Debug, Clone)]
pub struct Sender {
    pub username: String,
    pub verified: bool,
    pub total_level: Option<i64>,
}

pub async fn sender(conn: &mut PgConnection, user: Uuid) -> Result<Option<Sender>, sqlx::Error> {
    sqlx::query_as!(
        Sender,
        r#"SELECT u.username::text AS "username!", u.email_verified_at IS NOT NULL AS "verified!",
                  r.total_level AS "total_level?"
           FROM users u LEFT JOIN player_rank r ON r.user_id = u.id
           WHERE u.id = $1 AND u.deleted_at IS NULL"#,
        user
    )
    .fetch_optional(conn)
    .await
}

pub async fn insert(
    conn: &mut PgConnection,
    user: Uuid,
    body: &str,
    at: OffsetDateTime,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO chat_messages (user_id, body, created_at) VALUES ($1, $2, $3) RETURNING id",
        user,
        body,
        at
    )
    .fetch_one(conn)
    .await
}

/// Newest first, before `before` (exclusive), hiding deleted messages and anyone `viewer` muted.
pub async fn history(
    conn: &mut PgConnection,
    viewer: Uuid,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<Message>, sqlx::Error> {
    sqlx::query_as!(
        Message,
        r#"SELECT m.id, m.user_id, u.username::text AS "username!",
                  r.total_level AS "total_level?", m.body, m.created_at
           FROM chat_messages m JOIN users u ON u.id = m.user_id
           LEFT JOIN player_rank r ON r.user_id = m.user_id
           WHERE m.deleted_at IS NULL
             AND ($2::bigint IS NULL OR m.id < $2)
             AND NOT EXISTS (SELECT 1 FROM chat_mutes x
                             WHERE x.user_id = $1 AND x.muted_user_id = m.user_id)
           ORDER BY m.id DESC
           LIMIT $3"#,
        viewer,
        before,
        limit
    )
    .fetch_all(conn)
    .await
}

/// A live message's author (`None` if missing or deleted).
pub async fn author(conn: &mut PgConnection, id: i64) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT user_id FROM chat_messages WHERE id = $1 AND deleted_at IS NULL",
        id
    )
    .fetch_optional(conn)
    .await
}

/// Blanks and hides every message of `user` (account deletion). Returns how many.
pub async fn purge_user(
    conn: &mut PgConnection,
    user: Uuid,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE chat_messages SET body = '', deleted_at = $2 WHERE user_id = $1 AND deleted_at IS NULL",
        user,
        at
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM chat_mutes WHERE user_id = $1 OR muted_user_id = $1",
        user
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

// Mutes

#[derive(Debug, Clone)]
pub struct Mute {
    pub user_id: Uuid,
    pub username: String,
    pub since: OffsetDateTime,
}

pub async fn mutes(conn: &mut PgConnection, user: Uuid) -> Result<Vec<Mute>, sqlx::Error> {
    sqlx::query_as!(
        Mute,
        r#"SELECT x.muted_user_id AS user_id, u.username::text AS "username!", x.created_at AS since
           FROM chat_mutes x JOIN users u ON u.id = x.muted_user_id
           WHERE x.user_id = $1
           ORDER BY x.created_at, x.muted_user_id"#,
        user
    )
    .fetch_all(conn)
    .await
}

pub async fn muted_ids(conn: &mut PgConnection, user: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT muted_user_id FROM chat_mutes WHERE user_id = $1",
        user
    )
    .fetch_all(conn)
    .await
}

pub async fn mute_count(conn: &mut PgConnection, user: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM chat_mutes WHERE user_id = $1"#,
        user
    )
    .fetch_one(conn)
    .await
}

/// Returns `true` if the mute is new.
pub async fn mute(
    conn: &mut PgConnection,
    user: Uuid,
    muted: Uuid,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "INSERT INTO chat_mutes (user_id, muted_user_id, created_at) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
        user,
        muted,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Returns `true` if there was a mute.
pub async fn unmute(conn: &mut PgConnection, user: Uuid, muted: Uuid) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "DELETE FROM chat_mutes WHERE user_id = $1 AND muted_user_id = $2",
        user,
        muted
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Serialises a user's mute writes so the limit check can't be raced.
pub async fn lock_user(conn: &mut PgConnection, user: Uuid) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        user
    )
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

pub async fn user_exists(conn: &mut PgConnection, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL) AS "e!""#,
        user
    )
    .fetch_one(conn)
    .await
}

// Reports

/// Unique constraint behind `already_reported`.
pub const REPORT_UNIQUE: &str = "chat_reports_message_id_reporter_id_key";

pub struct NewReport<'a> {
    pub id: Uuid,
    pub message_id: i64,
    pub reporter_id: Uuid,
    pub reason: &'a str,
    pub note: Option<&'a str>,
    pub at: OffsetDateTime,
}

pub async fn insert_report(conn: &mut PgConnection, r: &NewReport<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO chat_reports (id, message_id, reporter_id, reason, note, created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        r.id,
        r.message_id,
        r.reporter_id,
        r.reason,
        r.note,
        r.at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// One report in the operator queue, with the reported message.
#[derive(Debug, Clone)]
pub struct ReportRow {
    pub id: Uuid,
    pub message_id: i64,
    pub reporter_id: Uuid,
    pub reporter: String,
    pub reason: String,
    pub note: Option<String>,
    pub status: String,
    pub created_at: OffsetDateTime,
    pub author_id: Uuid,
    pub author: String,
    pub body: String,
    pub message_deleted: bool,
    pub resolution: Option<String>,
    pub closed_by: Option<String>,
    pub closed_at: Option<OffsetDateTime>,
}

/// Reports with `status`, oldest first (the queue order), after the report `after`
/// (exclusive; `(created_at, id)` order, so reports at the same instant are never skipped).
pub async fn reports(
    conn: &mut PgConnection,
    status: &str,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Vec<ReportRow>, sqlx::Error> {
    sqlx::query_as!(
        ReportRow,
        r#"SELECT r.id, r.message_id, r.reporter_id, ru.username::text AS "reporter!", r.reason,
                  r.note, r.status, r.created_at, m.user_id AS author_id,
                  au.username::text AS "author!", m.body,
                  m.deleted_at IS NOT NULL AS "message_deleted!", r.resolution, r.closed_by,
                  r.closed_at
           FROM chat_reports r
           JOIN chat_messages m ON m.id = r.message_id
           JOIN users ru ON ru.id = r.reporter_id
           JOIN users au ON au.id = m.user_id
           WHERE r.status = $1
             AND ($2::uuid IS NULL
                  OR (r.created_at, r.id) > (SELECT c.created_at, c.id FROM chat_reports c WHERE c.id = $2))
           ORDER BY r.created_at, r.id
           LIMIT $3"#,
        status,
        after,
        limit
    )
    .fetch_all(conn)
    .await
}

/// One report by id.
pub async fn report(conn: &mut PgConnection, id: Uuid) -> Result<Option<ReportRow>, sqlx::Error> {
    sqlx::query_as!(
        ReportRow,
        r#"SELECT r.id, r.message_id, r.reporter_id, ru.username::text AS "reporter!", r.reason,
                  r.note, r.status, r.created_at, m.user_id AS author_id,
                  au.username::text AS "author!", m.body,
                  m.deleted_at IS NOT NULL AS "message_deleted!", r.resolution, r.closed_by,
                  r.closed_at
           FROM chat_reports r
           JOIN chat_messages m ON m.id = r.message_id
           JOIN users ru ON ru.id = r.reporter_id
           JOIN users au ON au.id = m.user_id
           WHERE r.id = $1"#,
        id
    )
    .fetch_optional(conn)
    .await
}

/// Closes every open report on `message_id`. Returns how many.
pub async fn close_reports(
    conn: &mut PgConnection,
    message_id: i64,
    resolution: &str,
    by: &str,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE chat_reports SET status = 'closed', resolution = $2, closed_by = $3, closed_at = $4
         WHERE message_id = $1 AND status = 'open'",
        message_id,
        resolution,
        by,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

/// Blanks and hides one message (operator removal). `false` if it was already gone.
pub async fn delete_message(
    conn: &mut PgConnection,
    id: i64,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE chat_messages SET body = '', deleted_at = $2 WHERE id = $1 AND deleted_at IS NULL",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// A message's author, deleted or not (operator tooling).
pub async fn message_author(conn: &mut PgConnection, id: i64) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT user_id FROM chat_messages WHERE id = $1", id)
        .fetch_optional(conn)
        .await
}
