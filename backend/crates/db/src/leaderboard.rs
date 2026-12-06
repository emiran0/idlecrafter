//! Leaderboard reads over the `player_rank` projection (GAME_DESIGN §10). Order: total
//! level ↓, total XP ↓, `reached_at` ↑, `user_id` ↑ (the last only makes paging total).

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// A position in the order; also the paging cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub total_level: i64,
    pub total_xp: i64,
    pub reached_at: OffsetDateTime,
    pub user_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub user_id: Uuid,
    pub username: String,
    pub total_level: i64,
    pub total_xp: i64,
    pub reached_at: OffsetDateTime,
}

impl Row {
    pub fn key(&self) -> Key {
        Key {
            total_level: self.total_level,
            total_xp: self.total_xp,
            reached_at: self.reached_at,
            user_id: self.user_id,
        }
    }
}

/// Up to `limit` rows after `after` (or from the top). Two separate queries, so each one
/// walks `player_rank_order_idx` instead of a generic plan with an optional filter.
pub async fn page(
    conn: &mut PgConnection,
    after: Option<Key>,
    limit: i64,
) -> Result<Vec<Row>, sqlx::Error> {
    match after {
        None => {
            sqlx::query_as!(
                Row,
                r#"SELECT r.user_id, u.username::text AS "username!", r.total_level, r.total_xp,
                          r.reached_at
                   FROM player_rank r JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL
                   ORDER BY r.total_level DESC, r.total_xp DESC, r.reached_at, r.user_id
                   LIMIT $1"#,
                limit
            )
            .fetch_all(conn)
            .await
        }
        Some(k) => {
            sqlx::query_as!(
                Row,
                r#"SELECT r.user_id, u.username::text AS "username!", r.total_level, r.total_xp,
                          r.reached_at
                   FROM player_rank r JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL
                   WHERE r.total_level <= $1
                     AND (r.total_level < $1
                          OR r.total_xp < $2
                          OR (r.total_xp = $2 AND r.reached_at > $3)
                          OR (r.total_xp = $2 AND r.reached_at = $3 AND r.user_id > $4))
                   ORDER BY r.total_level DESC, r.total_xp DESC, r.reached_at, r.user_id
                   LIMIT $5"#,
                k.total_level,
                k.total_xp,
                k.reached_at,
                k.user_id,
                limit
            )
            .fetch_all(conn)
            .await
        }
    }
}

/// Players strictly ahead of `k` (better level, XP or earlier `reached_at`).
pub async fn ahead_of(conn: &mut PgConnection, k: &Key) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!"
           FROM player_rank r JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL
           WHERE r.total_level > $1
              OR (r.total_level = $1 AND r.total_xp > $2)
              OR (r.total_level = $1 AND r.total_xp = $2 AND r.reached_at < $3)"#,
        k.total_level,
        k.total_xp,
        k.reached_at
    )
    .fetch_one(conn)
    .await
}

/// Players tied with `k` that come before it in the paging order (smaller `user_id`).
pub async fn ties_before(conn: &mut PgConnection, k: &Key) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!"
           FROM player_rank r JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL
           WHERE r.total_level = $1 AND r.total_xp = $2 AND r.reached_at = $3 AND r.user_id < $4"#,
        k.total_level,
        k.total_xp,
        k.reached_at,
        k.user_id
    )
    .fetch_one(conn)
    .await
}

pub async fn of_user(conn: &mut PgConnection, user: Uuid) -> Result<Option<Row>, sqlx::Error> {
    sqlx::query_as!(
        Row,
        r#"SELECT r.user_id, u.username::text AS "username!", r.total_level, r.total_xp, r.reached_at
           FROM player_rank r JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL
           WHERE r.user_id = $1"#,
        user
    )
    .fetch_optional(conn)
    .await
}

pub async fn players(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM player_rank r
           JOIN users u ON u.id = r.user_id AND u.deleted_at IS NULL"#
    )
    .fetch_one(conn)
    .await
}
