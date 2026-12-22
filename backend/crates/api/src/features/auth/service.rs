//! Auth orchestration: validation, throttles, one transaction per change, audit, mail.

use auth::code::{CODE_TTL_SECS, MAX_ATTEMPTS, MAX_SENDS_PER_HOUR, RESEND_INTERVAL_SECS};
use auth::identity::{Email, Identifier, IdentityError, Username};
use auth::password::{PolicyError, check_policy};
use axum::http::StatusCode;
use db::email_codes::{self, Purpose};
use serde_json::json;
use sqlx::PgConnection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::dto::{LoginRequest, RefreshRequest, RegisterRequest, ResetPasswordRequest};
use crate::core::error::ApiError;
use crate::core::extract::{AuthUser, Ctx};
use crate::core::mailer::CodeMail;
use crate::core::sanction;
use crate::core::session::{self, TokenPair, audit, new_id};
use crate::core::state::AppState;
use db::sanctions::Kind;

pub(super) fn identity_error(e: IdentityError) -> ApiError {
    let code = match e {
        IdentityError::InvalidUsername => "invalid_username",
        IdentityError::ReservedUsername => "reserved_username",
        IdentityError::InvalidEmail => "invalid_email",
    };
    ApiError::validation(code, e.to_string())
}

fn policy_error(e: PolicyError) -> ApiError {
    ApiError::validation("weak_password", e.to_string())
}

fn invalid_code() -> ApiError {
    ApiError::new(
        StatusCode::BAD_REQUEST,
        "invalid_code",
        "Invalid or expired code",
    )
}

fn refresh_invalid() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "refresh_invalid",
        "Invalid refresh token",
    )
}

pub(super) fn email_taken() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "email_taken",
        "An account with this email already exists",
    )
}

pub(super) async fn insert_user(
    conn: &mut PgConnection,
    id: Uuid,
    username: &Username,
    email: &Email,
    password_hash: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), ApiError> {
    let new = db::users::NewUser {
        id,
        username: username.as_str(),
        email: email.as_str(),
        password_hash,
        created_at: now,
    };
    db::users::insert(conn, new)
        .await
        .map_err(|e| match db::unique_violation(&e) {
            Some(db::users::USERNAME_UNIQUE) => ApiError::new(
                StatusCode::CONFLICT,
                "username_taken",
                "Username is already taken",
            ),
            Some(db::users::EMAIL_UNIQUE) => email_taken(),
            _ => e.into(),
        })
}

pub async fn register(
    state: &AppState,
    ctx: &Ctx,
    req: RegisterRequest,
) -> Result<TokenPair, ApiError> {
    let username = Username::parse(&req.username).map_err(identity_error)?;
    let email = Email::parse(&req.email).map_err(identity_error)?;
    check_policy(&req.password).map_err(policy_error)?;
    // Only accounts actually created count against the global budget, so failed attempts
    // (taken names) can't use it up.
    state.limiters.signups.check("signup", state.now_secs())?;
    let hash = state.hash_password(req.password).await?;

    let now = state.clock.now();
    let user_id = new_id(now);
    let mut tx = state.pool.begin().await?;
    insert_user(&mut tx, user_id, &username, &email, Some(&hash), now).await?;
    let pair = session::issue(&mut tx, state, ctx, user_id, None).await?;
    let code = new_code(&mut tx, state, user_id, Purpose::VerifyEmail).await?;
    audit(
        &mut tx,
        state,
        ctx,
        Some(user_id),
        "account.registered",
        json!({}),
    )
    .await?;
    tx.commit().await?;
    // Created anyway: a full window now only refuses the next signup.
    let _ = state.limiters.signups.hit("signup", state.now_secs());
    send(state, user_id, &email, Purpose::VerifyEmail, &code);
    Ok(pair)
}

pub async fn login(state: &AppState, ctx: &Ctx, req: LoginRequest) -> Result<TokenPair, ApiError> {
    let Some(identifier) = Identifier::parse(&req.identifier) else {
        return Err(ApiError::invalid_credentials());
    };
    let key = identifier.throttle_key();
    // Backoff is per identifier *and* IP, so a stranger's wrong guesses can't lock the owner
    // out; the per-identifier rate limit still caps distributed guessing.
    let failure_key = format!("{key}|{}", ctx.ip);
    let now_secs = state.now_secs();
    state.limiters.failures.check(&failure_key, now_secs)?;
    state.limiters.login_identifier.hit(&key, now_secs)?;

    let mut conn = state.pool.acquire().await?;
    let user = match &identifier {
        Identifier::Email(e) => db::users::by_email(&mut conn, e).await?,
        Identifier::Username(u) => db::users::by_username(&mut conn, u).await?,
    };
    drop(conn);
    // No password (D59) answers like no account.
    let phc = user.as_ref().and_then(|u| u.password_hash.clone());
    let ok = state.verify_password(req.password, phc).await?;
    let Some(user) = user.filter(|_| ok) else {
        state
            .limiters
            .failures
            .record_failure(&failure_key, state.now_secs());
        return Err(ApiError::invalid_credentials());
    };
    state.limiters.failures.reset(&failure_key);

    let mut tx = state.pool.begin().await?;
    // Only after the password matched, so a ban never reveals that an account exists.
    sanction::ensure_clear(&mut tx, user.id, Kind::Ban, state.clock.now()).await?;
    let pair = session::issue(&mut tx, state, ctx, user.id, None).await?;
    tx.commit().await?;
    Ok(pair)
}

pub async fn refresh(
    state: &AppState,
    ctx: &Ctx,
    req: RefreshRequest,
) -> Result<TokenPair, ApiError> {
    let token = req.refresh_token.trim();
    if token.is_empty() || token.len() > auth::token::MAX_TOKEN_LEN {
        return Err(refresh_invalid());
    }
    let hash = auth::token::hash_token(token);
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(row) = db::sessions::lock_by_refresh(&mut tx, &hash, now).await? else {
        return Err(refresh_invalid());
    };
    if row.revoked_at.is_some() {
        return Err(refresh_invalid());
    }
    if row.rotated_at.is_some() {
        // Theft detection: a rotated token came back. Kill the family and tell the client.
        let revoked = db::sessions::revoke_family(&mut tx, row.family_id, now).await?;
        audit(
            &mut tx,
            state,
            ctx,
            Some(row.user_id),
            "session.refresh_reused",
            json!({ "family_id": row.family_id, "revoked": revoked }),
        )
        .await?;
        tx.commit().await?;
        tracing::warn!(user_id = %row.user_id, family_id = %row.family_id, "refresh token reuse; family revoked");
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "refresh_reused",
            "Refresh token was already used; please log in again",
        ));
    }
    if !row.user_active || row.refresh_expires_at <= now {
        return Err(refresh_invalid());
    }
    db::sessions::mark_rotated(&mut tx, row.id, now).await?;
    let pair = session::issue(&mut tx, state, ctx, row.user_id, Some(row.family_id)).await?;
    tx.commit().await?;
    Ok(pair)
}

pub async fn logout(state: &AppState, user: AuthUser) -> Result<(), ApiError> {
    let mut conn = state.pool.acquire().await?;
    db::sessions::revoke(&mut conn, user.session_id, state.clock.now()).await?;
    Ok(())
}

pub async fn logout_all(state: &AppState, ctx: &Ctx, user: AuthUser) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let n = db::sessions::revoke_all(&mut tx, user.user_id, state.clock.now()).await?;
    audit(
        &mut tx,
        state,
        ctx,
        Some(user.user_id),
        "session.logout_all",
        json!({ "revoked": n }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn verify_email(state: &AppState, user: AuthUser, code: &str) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let account = db::users::lock(&mut tx, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    if account.email_verified_at.is_some() {
        return Ok(());
    }
    if !check_code(&mut tx, state, user.user_id, Purpose::VerifyEmail, code).await? {
        tx.commit().await?; // keep the attempt count
        return Err(invalid_code());
    }
    db::users::mark_email_verified(&mut tx, user.user_id, state.clock.now()).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn resend_verification(state: &AppState, user: AuthUser) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    let account = db::users::lock(&mut tx, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    if account.email_verified_at.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "already_verified",
            "Email is already verified",
        ));
    }
    send_limit(&mut tx, state, user.user_id, Purpose::VerifyEmail).await?;
    let code = new_code(&mut tx, state, user.user_id, Purpose::VerifyEmail).await?;
    tx.commit().await?;
    let email = Email::parse(&account.email).map_err(|e| ApiError::internal(&e))?;
    send(state, user.user_id, &email, Purpose::VerifyEmail, &code);
    Ok(())
}

/// Always succeeds for a well-formed address, so the answer never reveals an account.
pub async fn forgot_password(state: &AppState, email: &str) -> Result<(), ApiError> {
    let email = Email::parse(email).map_err(identity_error)?;
    let mut tx = state.pool.begin().await?;
    let Some(account) = db::users::by_email(&mut tx, email.as_str()).await? else {
        return Ok(());
    };
    let Some(account) = db::users::lock(&mut tx, account.id).await? else {
        return Ok(());
    };
    if send_limit(&mut tx, state, account.id, Purpose::PasswordReset)
        .await
        .is_err()
    {
        return Ok(()); // silently: a 429 here would reveal the account
    }
    let code = new_code(&mut tx, state, account.id, Purpose::PasswordReset).await?;
    tx.commit().await?;
    send(state, account.id, &email, Purpose::PasswordReset, &code);
    Ok(())
}

pub async fn reset_password(
    state: &AppState,
    ctx: &Ctx,
    req: ResetPasswordRequest,
) -> Result<(), ApiError> {
    check_policy(&req.new_password).map_err(policy_error)?;
    let email = Email::parse(&req.email).map_err(|_| invalid_code())?;
    if !auth::code::is_well_formed(&req.code) {
        return Err(invalid_code());
    }
    let mut tx = state.pool.begin().await?;
    let Some(account) = db::users::by_email(&mut tx, email.as_str()).await? else {
        return Err(invalid_code());
    };
    let Some(account) = db::users::lock(&mut tx, account.id).await? else {
        return Err(invalid_code());
    };
    if !check_code(
        &mut tx,
        state,
        account.id,
        Purpose::PasswordReset,
        &req.code,
    )
    .await?
    {
        tx.commit().await?; // keep the attempt count
        return Err(invalid_code());
    }
    // The code is consumed inside this transaction, so hashing while it's open can't be
    // raced by a second request with the same code (it waits on the row lock).
    let hash = state.hash_password(req.new_password).await?;
    let now = state.clock.now();
    db::users::set_password(&mut tx, account.id, &hash).await?;
    // Receiving the code proves control of the inbox.
    db::users::mark_email_verified(&mut tx, account.id, now).await?;
    let revoked = db::sessions::revoke_all(&mut tx, account.id, now).await?;
    audit(
        &mut tx,
        state,
        ctx,
        Some(account.id),
        "account.password_reset",
        json!({ "revoked": revoked }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Creates a code (retiring older ones) and returns it for mailing after commit.
async fn new_code(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    purpose: Purpose,
) -> Result<String, ApiError> {
    let now = state.clock.now();
    let id = new_id(now);
    let code = auth::code::new_code()?;
    let hash = auth::code::hash_code(id.as_bytes(), &code);
    email_codes::insert(
        conn,
        email_codes::NewCode {
            id,
            user_id,
            purpose,
            code_hash: &hash,
            created_at: now,
            expires_at: now + Duration::seconds(CODE_TTL_SECS),
        },
    )
    .await?;
    Ok(code)
}

/// At most one code per minute and five per hour, per purpose.
async fn send_limit(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    purpose: Purpose,
) -> Result<(), ApiError> {
    let now = state.clock.now();
    let (count, last) =
        email_codes::sent_since(conn, user_id, purpose, now - Duration::hours(1)).await?;
    if let Some(last) = last {
        let wait = RESEND_INTERVAL_SECS - (now - last).whole_seconds();
        if wait > 0 {
            return Err(ApiError::rate_limited(u64::try_from(wait).unwrap_or(1)));
        }
    }
    if count >= MAX_SENDS_PER_HOUR {
        return Err(ApiError::rate_limited(60));
    }
    Ok(())
}

/// Checks `input` against the newest code of `purpose`. A wrong guess counts an attempt; a
/// match consumes the code. Expired, used and exhausted codes never match.
async fn check_code(
    conn: &mut PgConnection,
    state: &AppState,
    user_id: Uuid,
    purpose: Purpose,
    input: &str,
) -> Result<bool, ApiError> {
    let Some(row) = email_codes::lock_latest(conn, user_id, purpose).await? else {
        return Ok(false);
    };
    let now = state.clock.now();
    if row.consumed_at.is_some() || row.expires_at <= now || row.attempts >= MAX_ATTEMPTS {
        return Ok(false);
    }
    let matches = auth::code::is_well_formed(input)
        && auth::ct_eq(
            &row.code_hash,
            &auth::code::hash_code(row.id.as_bytes(), input),
        );
    if matches {
        email_codes::consume(conn, row.id, now).await?;
    } else {
        email_codes::record_failed_attempt(conn, row.id).await?;
    }
    Ok(matches)
}

fn send(state: &AppState, user_id: Uuid, to: &Email, purpose: Purpose, code: &str) {
    let mail = CodeMail {
        user_id,
        to,
        purpose,
        code,
    };
    if let Err(e) = state.mailer.send_code(&mail) {
        tracing::error!(user_id = %user_id, purpose = purpose.as_str(), error = %e, "sending code failed");
    }
}
