//! Sign in with Apple (D59): which Apple identity belongs to which account, and the nonces
//! already used. No Apple tokens are stored.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// The active account connected to an Apple identity.
pub async fn user_by_subject(
    conn: &mut PgConnection,
    subject: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT a.user_id FROM apple_identities a JOIN users u ON u.id = a.user_id
         WHERE a.subject = $1 AND u.deleted_at IS NULL",
        subject
    )
    .fetch_optional(conn)
    .await
}

pub async fn subject_of(
    conn: &mut PgConnection,
    user: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT subject FROM apple_identities WHERE user_id = $1",
        user
    )
    .fetch_optional(conn)
    .await
}

pub async fn connect(
    conn: &mut PgConnection,
    subject: &str,
    user: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    // A release without this table (after a rollback) deletes accounts but leaves this row.
    sqlx::query!(
        "DELETE FROM apple_identities a USING users u
         WHERE u.id = a.user_id AND a.subject = $1 AND u.deleted_at IS NOT NULL",
        subject
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "INSERT INTO apple_identities (subject, user_id, created_at) VALUES ($1, $2, $3)",
        subject,
        user,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Forgets the identity when its account is deleted (the `users` row stays, anonymised).
pub async fn disconnect(conn: &mut PgConnection, user: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM apple_identities WHERE user_id = $1", user)
        .execute(conn)
        .await?;
    Ok(())
}

/// Marks a nonce as used. `false` if it already was. A concurrent use waits for this
/// transaction, so only one of them wins.
pub async fn use_nonce(
    conn: &mut PgConnection,
    hash: &[u8],
    expires_at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "INSERT INTO apple_nonces (nonce_hash, expires_at) VALUES ($1, $2)
         ON CONFLICT DO NOTHING",
        hash,
        expires_at
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}
