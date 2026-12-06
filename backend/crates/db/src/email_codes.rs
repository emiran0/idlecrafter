//! `email_codes`: hashed one-time codes for email verification and password reset.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    VerifyEmail,
    PasswordReset,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VerifyEmail => "verify_email",
            Self::PasswordReset => "password_reset",
        }
    }
}

pub struct NewCode<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub purpose: Purpose,
    pub code_hash: &'a [u8],
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Clone)]
pub struct Code {
    pub id: Uuid,
    pub code_hash: Vec<u8>,
    pub expires_at: OffsetDateTime,
    pub attempts: i32,
    pub consumed_at: Option<OffsetDateTime>,
}

/// Stores a new code and retires every older unused code of the same purpose, so only the
/// latest code works.
pub async fn insert(conn: &mut PgConnection, c: NewCode<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE email_codes SET consumed_at = $3
         WHERE user_id = $1 AND purpose = $2 AND consumed_at IS NULL",
        c.user_id,
        c.purpose.as_str(),
        c.created_at
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "INSERT INTO email_codes (id, user_id, purpose, code_hash, created_at, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        c.id,
        c.user_id,
        c.purpose.as_str(),
        c.code_hash,
        c.created_at,
        c.expires_at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// The newest code of `purpose`, locked.
pub async fn lock_latest(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: Purpose,
) -> Result<Option<Code>, sqlx::Error> {
    sqlx::query_as!(
        Code,
        "SELECT id, code_hash, expires_at, attempts, consumed_at FROM email_codes
         WHERE user_id = $1 AND purpose = $2
         ORDER BY created_at DESC, id DESC LIMIT 1
         FOR UPDATE",
        user_id,
        purpose.as_str()
    )
    .fetch_optional(conn)
    .await
}

pub async fn record_failed_attempt(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE email_codes SET attempts = attempts + 1 WHERE id = $1",
        id
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn consume(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE email_codes SET consumed_at = $2 WHERE id = $1",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// How many codes of `purpose` were sent since `since`, and when the newest was sent.
pub async fn sent_since(
    conn: &mut PgConnection,
    user_id: Uuid,
    purpose: Purpose,
    since: OffsetDateTime,
) -> Result<(i64, Option<OffsetDateTime>), sqlx::Error> {
    let r = sqlx::query!(
        r#"SELECT count(*) AS "n!", max(created_at) AS last FROM email_codes
           WHERE user_id = $1 AND purpose = $2 AND created_at > $3"#,
        user_id,
        purpose.as_str(),
        since
    )
    .fetch_one(conn)
    .await?;
    Ok((r.n, r.last))
}
