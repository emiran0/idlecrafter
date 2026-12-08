//! Global chat, personal mutes and reports (GAME_DESIGN §12, D10, D41). Messages and mute
//! changes go out through the outbox, so every instance and device sees them.

use axum::http::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::dto::{
    ChatMessage, HistoryPage, HistoryQuery, MutedUser, MutesResponse, ReportCreated, ReportRequest,
};
use crate::core::error::ApiError;
use crate::core::extract::AuthUser;
use crate::core::sanction;
use crate::core::session::new_id;
use crate::core::state::AppState;
use db::sanctions::Kind;

const DEFAULT_PAGE: u32 = 50;

fn not_verified() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "email_not_verified",
        "Verify your email to use chat",
    )
}

/// Invisible characters that reorder or hide text (bidi controls, zero-width marks).
const fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Drops control characters (newlines and tabs are kept), invisible format characters and
/// surrounding whitespace.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| (!c.is_control() || matches!(c, '\n' | '\t')) && !is_invisible_format(*c))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Posts a message to global chat (`chat.send` over the socket). Returns its id.
pub async fn send(state: &AppState, user: Uuid, text: &str) -> Result<i64, ApiError> {
    let max = state.content.config.chat.max_len as usize;
    let body = clean(text);
    if body.is_empty() {
        return Err(ApiError::validation(
            "empty_message",
            "the message is empty",
        ));
    }
    if body.chars().count() > max {
        return Err(ApiError::validation(
            "message_too_long",
            format!("at most {max} characters"),
        ));
    }
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let sender = db::chat::sender(&mut tx, user)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    if !sender.verified {
        return Err(not_verified());
    }
    sanction::ensure_clear(&mut tx, user, Kind::Mute, now).await?;
    state
        .limiters
        .chat
        .hit(&user.to_string(), state.now_secs())?;
    let id = db::chat::insert(&mut tx, user, &body, now).await?;
    let payload = json!({
        "kind": "message",
        "id": id,
        "user_id": user,
        "username": sender.username,
        "total_level": sender.total_level,
        "body": body,
        "created_at": now.format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| ApiError::internal(&e))?,
    });
    db::outbox::push(&mut tx, "chat", &payload, now).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn history(
    state: &AppState,
    user: AuthUser,
    q: HistoryQuery,
) -> Result<HistoryPage, ApiError> {
    let max = state.content.config.chat.history_page_max;
    let limit = q.limit.unwrap_or(DEFAULT_PAGE.min(max));
    if limit == 0 || limit > max {
        return Err(ApiError::validation(
            "invalid_limit",
            format!("limit must be 1..={max}"),
        ));
    }
    let mut conn = state.pool.acquire().await?;
    let rows = db::chat::history(&mut conn, user.user_id, q.before, i64::from(limit) + 1).await?;
    let more = rows.len() > limit as usize;
    let messages: Vec<ChatMessage> = rows
        .into_iter()
        .take(limit as usize)
        .map(|m| ChatMessage {
            id: m.id,
            user_id: m.user_id,
            username: m.username,
            total_level: m.total_level,
            body: m.body,
            created_at: m.created_at,
        })
        .collect();
    let next_before = if more {
        messages.last().map(|m| m.id)
    } else {
        None
    };
    Ok(HistoryPage {
        messages,
        next_before,
    })
}

pub async fn mutes(state: &AppState, user: AuthUser) -> Result<MutesResponse, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let mutes = db::chat::mutes(&mut conn, user.user_id)
        .await?
        .into_iter()
        .map(|m| MutedUser {
            user_id: m.user_id,
            username: m.username,
            since: m.since,
        })
        .collect();
    Ok(MutesResponse { mutes })
}

/// Idempotent. Hides `other`'s messages from the caller on every device, live and in history.
pub async fn mute(state: &AppState, user: AuthUser, other: Uuid) -> Result<(), ApiError> {
    if other == user.user_id {
        return Err(ApiError::validation(
            "cannot_mute_self",
            "you can't mute yourself",
        ));
    }
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    if !db::chat::lock_user(&mut tx, user.user_id).await? {
        return Err(ApiError::unauthorized());
    }
    if !db::chat::user_exists(&mut tx, other).await? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "user_not_found",
            "Not found",
        ));
    }
    let max = i64::from(state.content.config.chat.max_mutes);
    if db::chat::mute_count(&mut tx, user.user_id).await? >= max
        && !db::chat::muted_ids(&mut tx, user.user_id)
            .await?
            .contains(&other)
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "mute_limit",
            "Mute list is full",
        ));
    }
    if db::chat::mute(&mut tx, user.user_id, other, now).await? {
        push_mute(&mut tx, state, user.user_id, other, true).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Idempotent.
pub async fn unmute(state: &AppState, user: AuthUser, other: Uuid) -> Result<(), ApiError> {
    let mut tx = state.pool.begin().await?;
    if db::chat::unmute(&mut tx, user.user_id, other).await? {
        push_mute(&mut tx, state, user.user_id, other, false).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn push_mute(
    conn: &mut sqlx::PgConnection,
    state: &AppState,
    user: Uuid,
    other: Uuid,
    muted: bool,
) -> Result<(), ApiError> {
    db::outbox::push(
        conn,
        &format!("mutes.{user}"),
        &json!({ "user_id": other, "muted": muted }),
        state.clock.now(),
    )
    .await?;
    Ok(())
}

pub async fn report(
    state: &AppState,
    user: AuthUser,
    req: ReportRequest,
) -> Result<ReportCreated, ApiError> {
    let note = req.note.as_deref().map(clean).filter(|n| !n.is_empty());
    if note.as_ref().is_some_and(|n| n.chars().count() > 300) {
        return Err(ApiError::validation(
            "note_too_long",
            "the note is at most 300 characters",
        ));
    }
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let sender = db::chat::sender(&mut conn, user.user_id)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
    if !sender.verified {
        return Err(not_verified());
    }
    let author = db::chat::author(&mut conn, req.message_id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "message_not_found", "Not found"))?;
    if author == user.user_id {
        return Err(ApiError::validation(
            "cannot_report_own",
            "you can't report your own message",
        ));
    }
    let id = new_id(now);
    let inserted = db::chat::insert_report(
        &mut conn,
        &db::chat::NewReport {
            id,
            message_id: req.message_id,
            reporter_id: user.user_id,
            reason: req.reason.as_str(),
            note: note.as_deref(),
            at: now,
        },
    )
    .await;
    match inserted {
        Ok(()) => Ok(ReportCreated { report_id: id }),
        Err(e) if db::unique_violation(&e) == Some(db::chat::REPORT_UNIQUE) => Err(ApiError::new(
            StatusCode::CONFLICT,
            "already_reported",
            "You already reported this message",
        )),
        Err(e) => Err(e.into()),
    }
}
