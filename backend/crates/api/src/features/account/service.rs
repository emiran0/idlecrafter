use auth::apple::Identity;
use auth::password::{PolicyError, check_policy};
use axum::http::StatusCode;
use serde_json::json;

use super::dto::{AppleConfirmation, ChangePasswordRequest, DeleteAccountRequest, Me};
use crate::core::error::ApiError;
use crate::core::extract::{AuthUser, Ctx};
use crate::core::session::{self, TokenPair, audit};
use crate::core::state::AppState;

fn policy_error(e: PolicyError) -> ApiError {
    ApiError::validation("weak_password", e.to_string())
}

pub async fn me(state: &AppState, user: AuthUser) -> Result<Me, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let u = db::users::get(&mut conn, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let apple = db::apple::subject_of(&mut conn, user.user_id).await?;
    Ok(Me {
        id: u.id,
        username: u.username,
        email: u.email,
        email_verified: u.email_verified_at.is_some(),
        has_password: u.password_hash.is_some(),
        apple_connected: apple.is_some(),
        created_at: u.created_at,
    })
}

/// Checks the caller's password with backoff, so a stolen access token can't be used to
/// brute-force it.
async fn confirm_password(
    state: &AppState,
    user: AuthUser,
    password: String,
) -> Result<(), ApiError> {
    let key = format!("pw:{}", user.user_id);
    state.limiters.failures.check(&key, state.now_secs())?;
    let mut conn = state.pool.acquire().await?;
    let u = db::users::get(&mut conn, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    drop(conn);
    if state.verify_password(password, u.password_hash).await? {
        state.limiters.failures.reset(&key);
        Ok(())
    } else {
        state
            .limiters
            .failures
            .record_failure(&key, state.now_secs());
        Err(ApiError::wrong_password())
    }
}

/// How long a deletion waits for Apple before it answers anyway.
const REVOKE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

fn apple_required() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "apple_required",
        "Confirm with Sign in with Apple",
    )
}

/// Checks a fresh Apple sign-in by the same person the account is connected to.
async fn confirm_apple(
    state: &AppState,
    subject: &str,
    a: &AppleConfirmation,
) -> Result<Identity, ApiError> {
    let identity = state
        .apple
        .verify(&a.identity_token, &a.nonce, state.now_secs())
        .await?;
    if identity.subject != subject {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "apple_mismatch",
            "This account is connected to another Apple account",
        ));
    }
    Ok(identity)
}

/// Best effort: the account is gone either way, and the player can also remove the app in their
/// Apple account settings. Runs on its own task, so neither a dropped connection nor a slow Apple
/// stops it: the account is already deleted, and the answer must not end in a timeout.
async fn revoke_apple(state: &AppState, user: AuthUser, code: String) {
    let state = state.clone();
    let task = tokio::spawn(async move {
        if let Err(e) = state.apple.revoke(&code, state.now_secs()).await {
            tracing::warn!(user_id = %user.user_id, error = %e, "revoking Apple access failed");
        }
    });
    let _ = tokio::time::timeout(REVOKE_WAIT, task).await;
}

pub async fn change_password(
    state: &AppState,
    ctx: &Ctx,
    user: AuthUser,
    req: ChangePasswordRequest,
) -> Result<TokenPair, ApiError> {
    check_policy(&req.new_password).map_err(policy_error)?;
    confirm_password(state, user, req.current_password).await?;
    let hash = state.hash_password(req.new_password).await?;
    let mut tx = state.pool.begin().await?;
    db::users::lock(&mut tx, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    db::users::set_password(&mut tx, user.user_id, &hash).await?;
    let revoked = db::sessions::revoke_all(&mut tx, user.user_id, state.clock.now()).await?;
    let pair = session::issue(&mut tx, state, ctx, user.user_id, None).await?;
    audit(
        &mut tx,
        state,
        ctx,
        Some(user.user_id),
        "account.password_changed",
        json!({ "revoked": revoked }),
    )
    .await?;
    tx.commit().await?;
    Ok(pair)
}

pub async fn delete_account(
    state: &AppState,
    ctx: &Ctx,
    user: AuthUser,
    req: DeleteAccountRequest,
) -> Result<(), ApiError> {
    let mut conn = state.pool.acquire().await?;
    let subject = db::apple::subject_of(&mut conn, user.user_id).await?;
    drop(conn);
    let apple = match (subject, req.apple) {
        (Some(subject), Some(a)) => {
            let identity = confirm_apple(state, &subject, &a).await?;
            Some((identity, a.authorization_code))
        }
        (Some(_), None) => return Err(apple_required()),
        (None, _) => {
            confirm_password(state, user, req.password.unwrap_or_default()).await?;
            None
        }
    };
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    if let Some((identity, _)) = &apple {
        crate::core::apple::use_nonce(&mut tx, identity).await?;
    }
    db::users::lock(&mut tx, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    let revoked = db::sessions::revoke_all(&mut tx, user.user_id, now).await?;
    // `~` can't appear in a registered username, so this never collides (D34).
    let anon = format!("~deleted_{}", user.user_id.simple());
    db::users::anonymise(&mut tx, user.user_id, &anon, now).await?;
    db::apple::disconnect(&mut tx, user.user_id).await?;
    // Wait for any in-flight gameplay write of this user (they hold the player row until they
    // commit, rank included), so no rank row comes back after this one is deleted: rank counts
    // rely on deleted accounts having none.
    db::players::lock(&mut tx, user.user_id).await?;
    db::players::delete_rank(&mut tx, user.user_id).await?;
    db::social::forget_user(&mut tx, user.user_id).await?;
    // Active listings are cancelled and their escrow destroyed (SECURITY §2).
    db::market::destroy_listings_of(&mut tx, user.user_id, now).await?;
    // Chat: messages blanked and hidden, mutes both ways gone; clients drop them live (D41).
    if db::chat::purge_user(&mut tx, user.user_id, now).await? > 0 {
        db::outbox::push(
            &mut tx,
            "chat",
            &json!({ "kind": "deleted", "user_id": user.user_id }),
            now,
        )
        .await?;
    }
    audit(
        &mut tx,
        state,
        ctx,
        Some(user.user_id),
        "account.deleted",
        json!({ "revoked": revoked }),
    )
    .await?;
    tx.commit().await?;
    if let Some((_, code)) = apple {
        revoke_apple(state, user, code).await;
    }
    Ok(())
}
