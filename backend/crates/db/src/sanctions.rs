//! `user_sanctions`: global bans, chat mutes and market freezes set by operators (D47).
//!
//! A sanction is active while `lifted_at IS NULL` and `until` is NULL (permanent) or later than
//! now. The partial index `user_sanctions_live_idx` keeps the per-request checks cheap.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// What a sanction blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Sign-in, refresh and every session.
    Ban,
    /// Sending chat messages.
    Mute,
    /// Listing, buying and cancelling on the market.
    MarketFreeze,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Ban, Kind::Mute, Kind::MarketFreeze];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Ban => "ban",
            Kind::Mute => "mute",
            Kind::MarketFreeze => "market_freeze",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone)]
pub struct Sanction {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: String,
    pub reason: String,
    pub until: Option<OffsetDateTime>,
    pub created_by: String,
    pub created_at: OffsetDateTime,
    pub lifted_at: Option<OffsetDateTime>,
    pub lifted_by: Option<String>,
    pub lift_reason: Option<String>,
}

pub struct NewSanction<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: Kind,
    pub reason: &'a str,
    pub until: Option<OffsetDateTime>,
    pub created_by: &'a str,
    pub at: OffsetDateTime,
}

pub async fn insert(conn: &mut PgConnection, s: &NewSanction<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO user_sanctions (id, user_id, kind, reason, until, created_by, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        s.id,
        s.user_id,
        s.kind.as_str(),
        s.reason,
        s.until,
        s.created_by,
        s.at
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// The latest end of `user`'s active sanction of `kind`: `Some(None)` = permanent,
/// `Some(Some(t))` = until `t`, `None` = not sanctioned.
pub async fn active(
    conn: &mut PgConnection,
    user: Uuid,
    kind: Kind,
    now: OffsetDateTime,
) -> Result<Option<Option<OffsetDateTime>>, sqlx::Error> {
    let rows = sqlx::query_scalar!(
        "SELECT until FROM user_sanctions
         WHERE user_id = $1 AND kind = $2 AND lifted_at IS NULL
           AND (until IS NULL OR until > $3)",
        user,
        kind.as_str(),
        now
    )
    .fetch_all(conn)
    .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    // A permanent sanction outlasts any timed one.
    Ok(Some(if rows.iter().any(Option::is_none) {
        None
    } else {
        rows.into_iter().flatten().max()
    }))
}

/// Every sanction of `user`, newest first (active and past).
pub async fn list_for(conn: &mut PgConnection, user: Uuid) -> Result<Vec<Sanction>, sqlx::Error> {
    sqlx::query_as!(
        Sanction,
        "SELECT id, user_id, kind, reason, until, created_by, created_at, lifted_at, lifted_by,
                lift_reason
         FROM user_sanctions WHERE user_id = $1 ORDER BY created_at DESC, id",
        user
    )
    .fetch_all(conn)
    .await
}

/// Lifts every active sanction of `kind` on `user`. Returns how many were lifted.
pub async fn lift(
    conn: &mut PgConnection,
    user: Uuid,
    kind: Kind,
    by: &str,
    reason: &str,
    now: OffsetDateTime,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE user_sanctions SET lifted_at = $3, lifted_by = $4, lift_reason = $5
         WHERE user_id = $1 AND kind = $2 AND lifted_at IS NULL
           AND (until IS NULL OR until > $3)",
        user,
        kind.as_str(),
        now,
        by,
        reason
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}
