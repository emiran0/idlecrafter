//! Operator actions behind `admin-cli` (SECURITY §6, D46, D47). Library code only: nothing here
//! is routed, so none of it is reachable over HTTP.
//!
//! Every write runs in one transaction with an `audit_log` row (`admin.<action>`, request id
//! `admin-<uuid>`, operator and reason in the payload). With `apply: false` the transaction
//! runs to the end and is rolled back, so a dry run reports exactly what would happen,
//! refusals included.

mod moderation;
mod players;
#[cfg(test)]
mod tests;

pub use moderation::{
    ReportResolution, close_reports, list_reports, mail_test, report, revoke_sessions,
    sanction_add, sanction_lift, sanctions_of,
};
pub use players::{TradeReversal, adjust, reverse_trade, trade, user_summary};

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::core::error::ApiError;
use crate::core::state::AppState;

/// Longest operator name and reason accepted.
pub const MAX_OPERATOR_LEN: usize = 64;
pub const MAX_REASON_LEN: usize = 500;

/// Who acts, and why. Both are stored with every write.
#[derive(Debug, Clone)]
pub struct Operator {
    name: String,
    reason: String,
    request_id: String,
}

impl Operator {
    pub fn new(name: &str, reason: &str) -> Result<Self, ApiError> {
        let name = name.trim();
        let reason = reason.trim();
        if name.is_empty() || name.chars().count() > MAX_OPERATOR_LEN {
            return Err(ApiError::validation(
                "invalid_operator",
                format!("operator name must be 1–{MAX_OPERATOR_LEN} characters"),
            ));
        }
        if reason.chars().count() < 3 || reason.chars().count() > MAX_REASON_LEN {
            return Err(ApiError::validation(
                "invalid_reason",
                format!("reason must be 3–{MAX_REASON_LEN} characters"),
            ));
        }
        if name.chars().chain(reason.chars()).any(char::is_control) {
            return Err(ApiError::validation(
                "invalid_reason",
                "control characters are not allowed",
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            reason: reason.to_owned(),
            request_id: format!("admin-{}", Uuid::new_v4()),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    /// Writes an `admin.<action>` audit row in the caller's transaction.
    async fn audit(
        &self,
        conn: &mut PgConnection,
        user: Option<Uuid>,
        action: &str,
        details: Value,
        at: OffsetDateTime,
    ) -> Result<(), ApiError> {
        db::audit::record(
            conn,
            db::audit::Entry {
                user_id: user,
                action: &format!("admin.{action}"),
                request_id: Some(&self.request_id),
                payload: json!({
                    "operator": self.name,
                    "reason": self.reason,
                    "details": details,
                }),
                at,
            },
        )
        .await?;
        Ok(())
    }
}

/// An account found by username or id.
#[derive(Debug, Clone)]
pub struct Account {
    pub id: Uuid,
    pub username: String,
}

/// Resolves `who` (a UUID or a username) to an active account.
pub async fn find_user(conn: &mut PgConnection, who: &str) -> Result<Account, ApiError> {
    let who = who.trim();
    let user = match Uuid::parse_str(who) {
        Ok(id) => db::users::get(conn, id).await?,
        Err(_) => db::users::by_username(conn, who).await?,
    };
    user.map(|u| Account {
        id: u.id,
        username: u.username,
    })
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "user_not_found", "No such account"))
}

/// Commits when `apply`, otherwise rolls back (a dry run).
async fn finish(tx: db::Transaction<'static, db::Postgres>, apply: bool) -> Result<(), ApiError> {
    if apply {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(())
}

fn now(state: &AppState) -> OffsetDateTime {
    state.clock.now()
}
