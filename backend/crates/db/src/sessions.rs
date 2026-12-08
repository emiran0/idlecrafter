//! `sessions`: one row per issued access/refresh pair (D3, SECURITY §2).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct NewSession<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub access_hash: &'a [u8],
    pub access_expires_at: OffsetDateTime,
    pub refresh_hash: &'a [u8],
    pub refresh_expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
    pub user_agent: Option<&'a str>,
    pub ip_hash: Option<&'a [u8]>,
}

/// The caller behind a valid access token.
#[derive(Debug, Clone, Copy)]
pub struct Authenticated {
    pub session_id: Uuid,
    pub user_id: Uuid,
}

/// A session found by its refresh token (locked).
#[derive(Debug, Clone)]
pub struct RefreshRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub refresh_expires_at: OffsetDateTime,
    pub rotated_at: Option<OffsetDateTime>,
    pub revoked_at: Option<OffsetDateTime>,
    pub user_active: bool,
}

pub async fn insert(conn: &mut PgConnection, s: NewSession<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sessions (id, user_id, family_id, access_hash, access_expires_at,
                               refresh_hash, refresh_expires_at, created_at, user_agent, ip_hash)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        s.id,
        s.user_id,
        s.family_id,
        s.access_hash,
        s.access_expires_at,
        s.refresh_hash,
        s.refresh_expires_at,
        s.created_at,
        s.user_agent,
        s.ip_hash,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Resolves an access token hash. Only live sessions of active, unbanned accounts match: not
/// revoked, not rotated, not expired (D47).
pub async fn authenticate(
    conn: &mut PgConnection,
    access_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Option<Authenticated>, sqlx::Error> {
    sqlx::query_as!(
        Authenticated,
        "SELECT s.id AS session_id, s.user_id
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.access_hash = $1 AND s.revoked_at IS NULL AND s.rotated_at IS NULL
           AND s.access_expires_at > $2 AND u.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM user_sanctions b
                           WHERE b.user_id = u.id AND b.kind = 'ban' AND b.lifted_at IS NULL
                             AND (b.until IS NULL OR b.until > $2))",
        access_hash,
        now
    )
    .fetch_optional(conn)
    .await
}

/// Finds and locks the session holding `refresh_hash`, whatever its state, so the caller can
/// tell reuse (rotated) from an unknown token. `user_active` is false for deleted or banned
/// accounts.
pub async fn lock_by_refresh(
    conn: &mut PgConnection,
    refresh_hash: &[u8],
    now: OffsetDateTime,
) -> Result<Option<RefreshRow>, sqlx::Error> {
    sqlx::query_as!(
        RefreshRow,
        r#"SELECT s.id, s.user_id, s.family_id, s.refresh_expires_at, s.rotated_at, s.revoked_at,
                  (u.deleted_at IS NULL
                   AND NOT EXISTS (SELECT 1 FROM user_sanctions b
                           WHERE b.user_id = u.id AND b.kind = 'ban' AND b.lifted_at IS NULL
                             AND (b.until IS NULL OR b.until > $2))) AS "user_active!"
           FROM sessions s JOIN users u ON u.id = s.user_id
           WHERE s.refresh_hash = $1
           FOR UPDATE OF s"#,
        refresh_hash,
        now
    )
    .fetch_optional(conn)
    .await
}

pub async fn mark_rotated(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!("UPDATE sessions SET rotated_at = $2 WHERE id = $1", id, at)
        .execute(conn)
        .await?;
    Ok(())
}

pub async fn revoke(
    conn: &mut PgConnection,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE sessions SET revoked_at = $2 WHERE id = $1 AND revoked_at IS NULL",
        id,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

pub async fn revoke_family(
    conn: &mut PgConnection,
    family_id: Uuid,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE sessions SET revoked_at = $2 WHERE family_id = $1 AND revoked_at IS NULL",
        family_id,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

pub async fn revoke_all(
    conn: &mut PgConnection,
    user_id: Uuid,
    at: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE sessions SET revoked_at = $2 WHERE user_id = $1 AND revoked_at IS NULL",
        user_id,
        at
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

/// Whether a session family still has a live head: not revoked, not rotated, refresh unexpired,
/// account active and not banned. Open sockets re-check this at every heartbeat, so logout, logout-all,
/// password changes and account deletion close them; a refresh (rotation) does not.
pub async fn family_active(
    conn: &mut PgConnection,
    family_id: Uuid,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id
               WHERE s.family_id = $1 AND s.revoked_at IS NULL AND s.rotated_at IS NULL
                 AND s.refresh_expires_at > $2 AND u.deleted_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM user_sanctions b
                           WHERE b.user_id = u.id AND b.kind = 'ban' AND b.lifted_at IS NULL
                             AND (b.until IS NULL OR b.until > $2))) AS "live!""#,
        family_id,
        now
    )
    .fetch_one(conn)
    .await
}

/// How many sessions of `user_id` can still refresh (operator summaries).
pub async fn live_count(
    conn: &mut PgConnection,
    user_id: Uuid,
    now: OffsetDateTime,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM sessions
           WHERE user_id = $1 AND revoked_at IS NULL AND rotated_at IS NULL
             AND refresh_expires_at > $2"#,
        user_id,
        now
    )
    .fetch_one(conn)
    .await
}
