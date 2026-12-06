//! Friends and friend requests (GAME_DESIGN §12, D39). Callers lock both users first with
//! [`lock_users`] so crossing requests and limit checks can't race.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Locks the given active users in id order. Returns the ids that exist and aren't deleted.
pub async fn lock_users(conn: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sqlx::query_scalar!(
        "SELECT id FROM users WHERE id = ANY($1) AND deleted_at IS NULL ORDER BY id FOR UPDATE",
        &sorted
    )
    .fetch_all(conn)
    .await
}

/// An active user's id by username (case-insensitive).
pub async fn user_by_name(
    conn: &mut PgConnection,
    username: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM users WHERE username = $1::text::citext AND deleted_at IS NULL",
        username
    )
    .fetch_optional(conn)
    .await
}

fn pair(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a < b { (a, b) } else { (b, a) }
}

pub async fn are_friends(conn: &mut PgConnection, a: Uuid, b: Uuid) -> Result<bool, sqlx::Error> {
    let (lo, hi) = pair(a, b);
    let n = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM friendships WHERE user_low = $1 AND user_high = $2"#,
        lo,
        hi
    )
    .fetch_one(conn)
    .await?;
    Ok(n > 0)
}

pub async fn friend_count(conn: &mut PgConnection, user: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM friendships WHERE user_low = $1 OR user_high = $1"#,
        user
    )
    .fetch_one(conn)
    .await
}

pub async fn outgoing_count(conn: &mut PgConnection, user: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM friend_requests WHERE from_id = $1"#,
        user
    )
    .fetch_one(conn)
    .await
}

pub async fn befriend(
    conn: &mut PgConnection,
    a: Uuid,
    b: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let (lo, hi) = pair(a, b);
    sqlx::query!(
        "INSERT INTO friendships (user_low, user_high, since) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
        lo,
        hi,
        at
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn unfriend(conn: &mut PgConnection, a: Uuid, b: Uuid) -> Result<bool, sqlx::Error> {
    let (lo, hi) = pair(a, b);
    let r = sqlx::query!(
        "DELETE FROM friendships WHERE user_low = $1 AND user_high = $2",
        lo,
        hi
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() > 0)
}

#[derive(Debug, Clone)]
pub struct Request {
    pub id: Uuid,
    pub from_id: Uuid,
    pub to_id: Uuid,
    pub created_at: OffsetDateTime,
}

/// The pending request from `from` to `to`, if any.
pub async fn request_between(
    conn: &mut PgConnection,
    from: Uuid,
    to: Uuid,
) -> Result<Option<Request>, sqlx::Error> {
    sqlx::query_as!(
        Request,
        "SELECT id, from_id, to_id, created_at FROM friend_requests WHERE from_id = $1 AND to_id = $2",
        from,
        to
    )
    .fetch_optional(conn)
    .await
}

pub async fn request_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Request>, sqlx::Error> {
    sqlx::query_as!(
        Request,
        "SELECT id, from_id, to_id, created_at FROM friend_requests WHERE id = $1",
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn insert_request(conn: &mut PgConnection, r: &Request) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO friend_requests (id, from_id, to_id, created_at) VALUES ($1, $2, $3, $4)",
        r.id,
        r.from_id,
        r.to_id,
        r.created_at
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn delete_request(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM friend_requests WHERE id = $1", id)
        .execute(conn)
        .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Friend {
    pub user_id: Uuid,
    pub username: String,
    pub since: OffsetDateTime,
    pub total_level: Option<i64>,
}

pub async fn friends(conn: &mut PgConnection, user: Uuid) -> Result<Vec<Friend>, sqlx::Error> {
    sqlx::query_as!(
        Friend,
        r#"SELECT u.id AS "user_id!", u.username::text AS "username!", f.since AS "since!",
                  r.total_level AS "total_level?"
           FROM friendships f
           JOIN users u ON u.id = CASE WHEN f.user_low = $1 THEN f.user_high ELSE f.user_low END
           LEFT JOIN player_rank r ON r.user_id = u.id
           WHERE (f.user_low = $1 OR f.user_high = $1) AND u.deleted_at IS NULL
           ORDER BY lower(u.username::text)"#,
        user
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct RequestRow {
    pub id: Uuid,
    /// The other side: sender for incoming, recipient for outgoing.
    pub user_id: Uuid,
    pub username: String,
    pub created_at: OffsetDateTime,
}

pub async fn incoming(conn: &mut PgConnection, user: Uuid) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        r#"SELECT r.id, u.id AS "user_id!", u.username::text AS "username!", r.created_at
           FROM friend_requests r JOIN users u ON u.id = r.from_id
           WHERE r.to_id = $1 AND u.deleted_at IS NULL ORDER BY r.created_at, r.id"#,
        user
    )
    .fetch_all(conn)
    .await
}

pub async fn outgoing(conn: &mut PgConnection, user: Uuid) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        r#"SELECT r.id, u.id AS "user_id!", u.username::text AS "username!", r.created_at
           FROM friend_requests r JOIN users u ON u.id = r.to_id
           WHERE r.from_id = $1 AND u.deleted_at IS NULL ORDER BY r.created_at, r.id"#,
        user
    )
    .fetch_all(conn)
    .await
}

/// Account deletion: drop every friendship and request of `user`.
pub async fn forget_user(conn: &mut PgConnection, user: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM friendships WHERE user_low = $1 OR user_high = $1",
        user
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM friend_requests WHERE from_id = $1 OR to_id = $1",
        user
    )
    .execute(conn)
    .await?;
    Ok(())
}
