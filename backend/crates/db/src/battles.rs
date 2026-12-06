//! `battles`: stored fight reports (D37). Read back by their owner only.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

pub struct NewBattle<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub biome: &'a str,
    pub difficulty: &'a str,
    pub monster: &'a str,
    /// The fight's seed (the API draws it in `0..=i64::MAX`, D37).
    pub seed: i64,
    pub won: bool,
    pub energy_spent: i32,
    pub gold: i64,
    pub xp: i64,
    pub report: &'a serde_json::Value,
    pub at: OffsetDateTime,
}

pub async fn insert(conn: &mut PgConnection, b: NewBattle<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO battles (id, user_id, biome, difficulty, monster, seed, won, energy_spent,
                              gold, xp, report, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        b.id,
        b.user_id,
        b.biome,
        b.difficulty,
        b.monster,
        b.seed,
        b.won,
        b.energy_spent,
        b.gold,
        b.xp,
        b.report,
        b.at,
    )
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Stored {
    pub id: Uuid,
    pub report: serde_json::Value,
    pub created_at: OffsetDateTime,
}

/// A battle of `user_id`; another player's battle is `None`, like a missing one.
pub async fn get(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Stored>, sqlx::Error> {
    sqlx::query_as!(
        Stored,
        "SELECT id, report, created_at FROM battles WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .fetch_optional(conn)
    .await
}
