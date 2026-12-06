//! Mirror of the loaded content into `content_versions` / `content_entries` (ARCHITECTURE §8).

use sqlx::PgPool;
use time::OffsetDateTime;

/// One content entry, already converted to JSON by the caller.
pub struct Entry {
    pub kind: String,
    pub key: String,
    pub deprecated: bool,
    pub data: serde_json::Value,
}

/// Records `version` and its entries. Idempotent: an already-mirrored version is left
/// untouched and `false` is returned. Safe against concurrent startups (one transaction,
/// `ON CONFLICT DO NOTHING` on the version row decides who writes).
pub async fn mirror(
    pool: &PgPool,
    version: &str,
    at: OffsetDateTime,
    entries: &[Entry],
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let inserted = sqlx::query!(
        "INSERT INTO content_versions (version, loaded_at) VALUES ($1, $2)
         ON CONFLICT (version) DO NOTHING",
        version,
        at,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(false);
    }
    for e in entries {
        sqlx::query!(
            "INSERT INTO content_entries (key, kind, version, data, deprecated)
             VALUES ($1, $2, $3, $4, $5)",
            e.key,
            e.kind,
            version,
            e.data,
            e.deprecated,
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Number of entries stored for `version`.
pub async fn count_entries(pool: &PgPool, version: &str) -> Result<i64, sqlx::Error> {
    let n = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM content_entries WHERE version = $1"#,
        version
    )
    .fetch_one(pool)
    .await?;
    Ok(n)
}
