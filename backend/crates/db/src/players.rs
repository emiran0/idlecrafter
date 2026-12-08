//! `players` (whole `PlayerState` as jsonb, D35) and the `player_rank` projection.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Copied columns written next to the state.
pub struct Columns {
    pub gold: i64,
    pub energy: i64,
}

/// Inserts a player unless one exists. Returns whether this call created it.
pub async fn create_if_missing(
    conn: &mut PgConnection,
    user_id: Uuid,
    state: &serde_json::Value,
    cols: &Columns,
    at: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "INSERT INTO players (user_id, state, gold, energy, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (user_id) DO NOTHING",
        user_id,
        state,
        cols.gold,
        cols.energy,
        at,
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Locks the player row (`SELECT … FOR UPDATE`) and returns its state.
pub async fn lock(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT state FROM players WHERE user_id = $1 FOR UPDATE",
        user_id
    )
    .fetch_optional(conn)
    .await
}

pub async fn save(
    conn: &mut PgConnection,
    user_id: Uuid,
    state: &serde_json::Value,
    cols: &Columns,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE players SET state = $2, gold = $3, energy = $4, version = version + 1,
                updated_at = $5
         WHERE user_id = $1",
        user_id,
        state,
        cols.gold,
        cols.energy,
        at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub struct Rank {
    pub total_level: i64,
    pub total_xp: i64,
    pub reached_at: OffsetDateTime,
}

/// Writes the leaderboard projection. Deleted accounts never get a row back (an operator can
/// still change their player, D47), so rank counts need no join with `users`.
pub async fn upsert_rank(
    conn: &mut PgConnection,
    user_id: Uuid,
    r: &Rank,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO player_rank (user_id, total_level, total_xp, reached_at)
         SELECT $1, $2, $3, $4
         FROM users WHERE id = $1 AND deleted_at IS NULL
         ON CONFLICT (user_id) DO UPDATE
         SET total_level = EXCLUDED.total_level, total_xp = EXCLUDED.total_xp,
             reached_at = EXCLUDED.reached_at
         WHERE (player_rank.total_level, player_rank.total_xp, player_rank.reached_at)
               IS DISTINCT FROM (EXCLUDED.total_level, EXCLUDED.total_xp, EXCLUDED.reached_at)",
        user_id,
        r.total_level,
        r.total_xp,
        r.reached_at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Removes a deleted account from the leaderboard.
pub async fn delete_rank(conn: &mut PgConnection, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM player_rank WHERE user_id = $1", user_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Gold and energy as last persisted (operator summaries; not settled).
#[derive(Debug, Clone)]
pub struct Summary {
    pub gold: i64,
    pub energy: i64,
    pub updated_at: OffsetDateTime,
}

pub async fn summary(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<Summary>, sqlx::Error> {
    sqlx::query_as!(
        Summary,
        "SELECT gold, energy, updated_at FROM players WHERE user_id = $1",
        user_id
    )
    .fetch_optional(conn)
    .await
}
