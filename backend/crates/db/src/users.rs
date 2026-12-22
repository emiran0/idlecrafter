//! `users`: accounts. Deleted accounts keep their row (anonymised) so foreign keys and
//! anonymised history stay valid (SECURITY §2).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Unique constraint names, used to map violations to stable API error codes.
pub const USERNAME_UNIQUE: &str = "users_username_key";
pub const EMAIL_UNIQUE: &str = "users_email_key";

/// Stored instead of a hash when there is no password; it matches none (migration 0011).
const NO_PASSWORD: &str = "!";

pub struct NewUser<'a> {
    pub id: Uuid,
    pub username: &'a str,
    pub email: &'a str,
    /// `None`: no password (made with Apple, D59).
    pub password_hash: Option<&'a str>,
    pub created_at: OffsetDateTime,
}

/// An active (not deleted) account.
#[derive(Debug, Clone)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub email_verified_at: Option<OffsetDateTime>,
    /// `None`: the account has no password (D59).
    pub password_hash: Option<String>,
    pub created_at: OffsetDateTime,
}

pub async fn insert(conn: &mut PgConnection, u: NewUser<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO users (id, username, email, password_hash, created_at)
         VALUES ($1, $2::text::citext, $3::text::citext, $4, $5)",
        u.id,
        u.username,
        u.email,
        u.password_hash.unwrap_or(NO_PASSWORD),
        u.created_at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn by_username(
    conn: &mut PgConnection,
    username: &str,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as!(
        User,
        r#"SELECT id, username::text AS "username!", email::text AS "email!",
                  email_verified_at, NULLIF(password_hash, '!') AS password_hash, created_at
           FROM users WHERE deleted_at IS NULL AND username = $1::text::citext"#,
        username
    )
    .fetch_optional(conn)
    .await
}

pub async fn by_email(conn: &mut PgConnection, email: &str) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as!(
        User,
        r#"SELECT id, username::text AS "username!", email::text AS "email!",
                  email_verified_at, NULLIF(password_hash, '!') AS password_hash, created_at
           FROM users WHERE deleted_at IS NULL AND email = $1::text::citext"#,
        email
    )
    .fetch_optional(conn)
    .await
}

/// Locks and returns an active account (`SELECT … FOR UPDATE`).
pub async fn lock(conn: &mut PgConnection, id: Uuid) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as!(
        User,
        r#"SELECT id, username::text AS "username!", email::text AS "email!",
                  email_verified_at, NULLIF(password_hash, '!') AS password_hash, created_at
           FROM users WHERE deleted_at IS NULL AND id = $1 FOR UPDATE"#,
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as!(
        User,
        r#"SELECT id, username::text AS "username!", email::text AS "email!",
                  email_verified_at, NULLIF(password_hash, '!') AS password_hash, created_at
           FROM users WHERE deleted_at IS NULL AND id = $1"#,
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn set_password(
    conn: &mut PgConnection,
    id: Uuid,
    hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET password_hash = $2 WHERE id = $1",
        id,
        hash
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn mark_email_verified(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET email_verified_at = COALESCE(email_verified_at, $2) WHERE id = $1",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Deletes the personal data of an account: the username is replaced, email and password
/// hash are removed, and `deleted_at` is set.
pub async fn anonymise(
    conn: &mut PgConnection,
    id: Uuid,
    new_username: &str,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET username = $2::text::citext, email = NULL, password_hash = NULL,
                email_verified_at = NULL, deleted_at = $3
         WHERE id = $1",
        id,
        new_username,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}
