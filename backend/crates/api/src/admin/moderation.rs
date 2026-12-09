//! Sessions, sanctions, chat reports and the mail check.

use auth::identity::Email;
use axum::http::StatusCode;
use db::chat::ReportRow;
use db::sanctions::{Kind, Sanction};
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::{Account, Operator, find_user, finish, now};
use crate::core::error::ApiError;
use crate::core::session::new_id;
use crate::core::state::AppState;

/// Revokes every session of `who` (open sockets close at their next heartbeat). Returns the
/// account and how many sessions were live.
pub async fn revoke_sessions(
    state: &AppState,
    op: &Operator,
    who: &str,
    apply: bool,
) -> Result<(Account, u64), ApiError> {
    let at = now(state);
    let mut tx = state.pool.begin().await?;
    let user = find_user(&mut tx, who).await?;
    let n = db::sessions::revoke_all(&mut tx, user.id, at).await?;
    op.audit(
        &mut tx,
        Some(user.id),
        "sessions_revoke",
        json!({ "revoked": n }),
        at,
    )
    .await?;
    finish(tx, apply).await?;
    Ok((user, n))
}

/// Adds a sanction. A ban also revokes every session. `until` must be in the future; `None`
/// is permanent (until lifted).
pub async fn sanction_add(
    state: &AppState,
    op: &Operator,
    who: &str,
    kind: Kind,
    until: Option<OffsetDateTime>,
    apply: bool,
) -> Result<(Account, Uuid), ApiError> {
    let at = now(state);
    if until.is_some_and(|u| u <= at) {
        return Err(ApiError::validation(
            "invalid_until",
            "the end must be in the future",
        ));
    }
    let mut tx = state.pool.begin().await?;
    let user = find_user(&mut tx, who).await?;
    let id = new_id(at);
    db::sanctions::insert(
        &mut tx,
        &db::sanctions::NewSanction {
            id,
            user_id: user.id,
            kind,
            reason: op.reason(),
            until,
            created_by: op.name(),
            at,
        },
    )
    .await?;
    let revoked = if kind == Kind::Ban {
        db::sessions::revoke_all(&mut tx, user.id, at).await?
    } else {
        0
    };
    op.audit(
        &mut tx,
        Some(user.id),
        "sanction_add",
        json!({
            "sanction": id,
            "kind": kind.as_str(),
            "until": until.and_then(|u| u.format(&Rfc3339).ok()),
            "sessions_revoked": revoked,
        }),
        at,
    )
    .await?;
    finish(tx, apply).await?;
    Ok((user, id))
}

/// Lifts every active sanction of `kind`. Returns how many.
pub async fn sanction_lift(
    state: &AppState,
    op: &Operator,
    who: &str,
    kind: Kind,
    apply: bool,
) -> Result<(Account, u64), ApiError> {
    let at = now(state);
    let mut tx = state.pool.begin().await?;
    let user = find_user(&mut tx, who).await?;
    let n = db::sanctions::lift(&mut tx, user.id, kind, op.name(), op.reason(), at).await?;
    if n == 0 {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "no_active_sanction",
            "No active sanction of that kind",
        ));
    }
    op.audit(
        &mut tx,
        Some(user.id),
        "sanction_lift",
        json!({ "kind": kind.as_str(), "lifted": n }),
        at,
    )
    .await?;
    finish(tx, apply).await?;
    Ok((user, n))
}

/// Every sanction of `who`, newest first.
pub async fn sanctions_of(
    state: &AppState,
    who: &str,
) -> Result<(Account, Vec<Sanction>), ApiError> {
    let mut conn = state.pool.acquire().await?;
    let user = find_user(&mut conn, who).await?;
    let list = db::sanctions::list_for(&mut conn, user.id).await?;
    Ok((user, list))
}

/// Report queue, oldest first, after the report `after`. `status` is `open` or `closed`.
pub async fn list_reports(
    state: &AppState,
    status: &str,
    after: Option<Uuid>,
    limit: u32,
) -> Result<Vec<ReportRow>, ApiError> {
    if !matches!(status, "open" | "closed") {
        return Err(ApiError::validation(
            "invalid_status",
            "status is open or closed",
        ));
    }
    let mut conn = state.pool.acquire().await?;
    Ok(db::chat::reports(&mut conn, status, after, i64::from(limit.clamp(1, 500))).await?)
}

pub async fn report(state: &AppState, id: Uuid) -> Result<ReportRow, ApiError> {
    let mut conn = state.pool.acquire().await?;
    db::chat::report(&mut conn, id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "report_not_found", "No such report"))
}

/// How an operator closes the reports on a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportResolution {
    /// Nothing wrong.
    Dismissed,
    /// The message is blanked and removed from every open chat (`chat.removed`).
    MessageDeleted,
    /// The author was sanctioned separately (`sanction add`).
    Sanctioned,
}

impl ReportResolution {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dismissed => "dismissed",
            Self::MessageDeleted => "message_deleted",
            Self::Sanctioned => "sanctioned",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Dismissed, Self::MessageDeleted, Self::Sanctioned]
            .into_iter()
            .find(|r| r.as_str() == s.replace('-', "_"))
    }
}

/// Closes every open report on `message_id`. Returns how many were closed.
pub async fn close_reports(
    state: &AppState,
    op: &Operator,
    message_id: i64,
    resolution: ReportResolution,
    apply: bool,
) -> Result<u64, ApiError> {
    let at = now(state);
    let mut tx = state.pool.begin().await?;
    let n =
        db::chat::close_reports(&mut tx, message_id, resolution.as_str(), op.name(), at).await?;
    if n == 0 {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "report_not_found",
            "No open report on that message",
        ));
    }
    let author = db::chat::message_author(&mut tx, message_id)
        .await?
        .ok_or_else(|| ApiError::internal(&"reported message vanished"))?;
    let mut removed = false;
    if resolution == ReportResolution::MessageDeleted {
        removed = db::chat::delete_message(&mut tx, message_id, at).await?;
        if removed {
            db::outbox::push(
                &mut tx,
                "chat",
                &json!({ "kind": "removed", "id": message_id }),
                at,
            )
            .await?;
        }
    }
    op.audit(
        &mut tx,
        Some(author),
        "reports_close",
        json!({
            "message_id": message_id,
            "resolution": resolution.as_str(),
            "closed": n,
            "message_removed": removed,
        }),
        at,
    )
    .await?;
    finish(tx, apply).await?;
    Ok(n)
}

/// Sends a test mail through the configured mailer (INFRA §5). Audited; the address is not
/// stored or logged (SECURITY §1).
pub async fn mail_test(state: &AppState, op: &Operator, to: &str) -> Result<(), ApiError> {
    let email = Email::parse(to)
        .map_err(|_| ApiError::validation("invalid_email", "not a valid email address"))?;
    state.mailer.send_test(&email).await.map_err(|e| {
        ApiError::new(StatusCode::BAD_GATEWAY, "mail_failed", "The mailer refused").detail(e)
    })?;
    let mut conn = state.pool.acquire().await?;
    op.audit(&mut conn, None, "mail_test", json!({}), now(state))
        .await
}
