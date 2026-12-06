//! Issuing session token pairs (shared by the auth and account features).

use serde::Serialize;
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use super::error::ApiError;
use super::extract::Ctx;
use super::state::AppState;

/// Opaque tokens (D3). Send the access token as `Authorization: Bearer …`.
#[derive(Serialize, ToSchema)]
pub struct TokenPair {
    pub user_id: Uuid,
    /// Always `Bearer`.
    pub token_type: &'static str,
    pub access_token: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub access_expires_at: OffsetDateTime,
    pub refresh_token: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub refresh_expires_at: OffsetDateTime,
}

/// A v7 UUID from the injected clock (no wall-clock read).
pub fn new_id(now: OffsetDateTime) -> Uuid {
    let nanos = now.unix_timestamp_nanos();
    let secs = u64::try_from(nanos.div_euclid(1_000_000_000)).unwrap_or(0);
    let sub = u32::try_from(nanos.rem_euclid(1_000_000_000)).unwrap_or(0);
    Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, secs, sub))
}

/// Creates a session row and returns its tokens. `family` is `None` for a new login and the
/// old session's family for a refresh.
pub async fn issue(
    conn: &mut PgConnection,
    state: &AppState,
    ctx: &Ctx,
    user_id: Uuid,
    family: Option<Uuid>,
) -> Result<TokenPair, ApiError> {
    let now = state.clock.now();
    let access = auth::token::new_token()?;
    let refresh = auth::token::new_token()?;
    let id = new_id(now);
    let access_expires_at = now + Duration::seconds(auth::token::ACCESS_TTL_SECS);
    let refresh_expires_at = now + Duration::seconds(auth::token::REFRESH_TTL_SECS);
    let ip_hash = ctx.ip_hash(state);
    db::sessions::insert(
        conn,
        db::sessions::NewSession {
            id,
            user_id,
            family_id: family.unwrap_or(id),
            access_hash: &access.hash,
            access_expires_at,
            refresh_hash: &refresh.hash,
            refresh_expires_at,
            created_at: now,
            user_agent: ctx.user_agent.as_deref(),
            ip_hash: Some(&ip_hash),
        },
    )
    .await?;
    Ok(TokenPair {
        user_id,
        token_type: "Bearer",
        access_token: access.secret,
        access_expires_at,
        refresh_token: refresh.secret,
        refresh_expires_at,
    })
}

/// Writes an audit row in the caller's transaction.
pub async fn audit(
    conn: &mut PgConnection,
    state: &AppState,
    ctx: &Ctx,
    user_id: Option<Uuid>,
    action: &str,
    payload: serde_json::Value,
) -> Result<(), ApiError> {
    db::audit::record(
        conn,
        db::audit::Entry {
            user_id,
            action,
            request_id: ctx.request_id.as_deref(),
            payload,
            at: state.clock.now(),
        },
    )
    .await?;
    Ok(())
}
