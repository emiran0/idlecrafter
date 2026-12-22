//! `POST /v1/auth/apple`: sign in, connect or create an account with an Apple identity (D59).

use auth::apple::Identity;
use auth::identity::{Email, Username};
use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::dto::AppleRequest;
use super::service::{email_taken, identity_error, insert_user};
use crate::core::apple;
use crate::core::error::ApiError;
use crate::core::extract::Ctx;
use crate::core::sanction;
use crate::core::session::{self, TokenPair, audit, new_id};
use crate::core::state::AppState;
use db::sanctions::Kind;

pub async fn sign_in(
    state: &AppState,
    ctx: &Ctx,
    req: AppleRequest,
) -> Result<TokenPair, ApiError> {
    let identity = state
        .apple
        .verify(&req.identity_token, &req.nonce, state.now_secs())
        .await?;
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let known = match db::apple::user_by_subject(&mut tx, &identity.subject).await? {
        Some(id) => Some(id),
        None => connect_by_email(&mut tx, state, ctx, &identity, now).await?,
    };
    let created = known.is_none();
    let user_id = if let Some(id) = known {
        id
    } else {
        create(&mut tx, state, ctx, &identity, req.username.as_deref(), now).await?
    };
    // Last, so that "choose a name" can be answered with the same Apple sign-in.
    apple::use_nonce(&mut tx, &identity).await?;
    sanction::ensure_clear(&mut tx, user_id, Kind::Ban, now).await?;
    let pair = session::issue(&mut tx, state, ctx, user_id, None).await?;
    tx.commit().await?;
    if created {
        let _ = state.limiters.signups.hit("signup", state.now_secs());
    }
    Ok(pair)
}

/// Connects the identity to the account with the same address, if both sides verified it.
/// An unverified account is refused instead: somebody else may have typed that address.
async fn connect_by_email(
    conn: &mut PgConnection,
    state: &AppState,
    ctx: &Ctx,
    identity: &Identity,
    now: OffsetDateTime,
) -> Result<Option<Uuid>, ApiError> {
    let Some(email) = &identity.verified_email else {
        return Ok(None);
    };
    let Some(found) = db::users::by_email(conn, email).await? else {
        return Ok(None);
    };
    let account = db::users::lock(conn, found.id)
        .await?
        .filter(|u| u.email_verified_at.is_some())
        .ok_or_else(email_taken)?;
    connect(conn, identity, account.id, now).await?;
    audit(
        conn,
        state,
        ctx,
        Some(account.id),
        "account.apple_connected",
        json!({}),
    )
    .await?;
    Ok(Some(account.id))
}

async fn create(
    conn: &mut PgConnection,
    state: &AppState,
    ctx: &Ctx,
    identity: &Identity,
    username: Option<&str>,
    now: OffsetDateTime,
) -> Result<Uuid, ApiError> {
    let email = identity.verified_email.as_deref().ok_or_else(|| {
        ApiError::validation(
            "apple_email_missing",
            "Apple did not share a verified email address",
        )
    })?;
    let email = Email::parse(email).map_err(identity_error)?;
    let username = username.ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "username_required",
            "Choose a username to create the account",
        )
    })?;
    let username = Username::parse(username).map_err(identity_error)?;
    state.limiters.signups.check("signup", state.now_secs())?;
    let id = new_id(now);
    insert_user(conn, id, &username, &email, None, now).await?;
    // Apple verified the address.
    db::users::mark_email_verified(conn, id, now).await?;
    connect(conn, identity, id, now).await?;
    audit(
        conn,
        state,
        ctx,
        Some(id),
        "account.registered",
        json!({ "method": "apple" }),
    )
    .await?;
    Ok(id)
}

async fn connect(
    conn: &mut PgConnection,
    identity: &Identity,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(), ApiError> {
    db::apple::connect(conn, &identity.subject, user, now)
        .await
        .map_err(|e| match db::unique_violation(&e) {
            // The account already belongs to another Apple identity.
            Some(_) => email_taken(),
            None => e.into(),
        })
}
