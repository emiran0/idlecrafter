//! Outgoing email behind a trait (BACKEND §1). `MAILER=log` writes codes to the server log
//! (dev and staging only, D20); SMTP arrives when a provider is chosen.

use auth::identity::Email;
use db::email_codes::Purpose;
use uuid::Uuid;

/// A one-time code to deliver.
pub struct CodeMail<'a> {
    pub user_id: Uuid,
    pub to: &'a Email,
    pub purpose: Purpose,
    pub code: &'a str,
}

pub trait Mailer: Send + Sync + 'static {
    /// Delivers (or queues) the mail. Failures are logged by the caller; the user can ask
    /// for a new code.
    fn send_code(&self, mail: &CodeMail<'_>) -> Result<(), String>;
}

/// Writes codes to the log. Never logs the address (SECURITY §1).
#[derive(Debug, Default)]
pub struct LogMailer;

impl Mailer for LogMailer {
    fn send_code(&self, mail: &CodeMail<'_>) -> Result<(), String> {
        tracing::info!(
            user_id = %mail.user_id,
            purpose = mail.purpose.as_str(),
            code = mail.code,
            "email code (MAILER=log)"
        );
        Ok(())
    }
}

/// Keeps every mail in memory (tests).
#[derive(Debug, Default)]
pub struct CaptureMailer(std::sync::Mutex<Vec<Captured>>);

#[derive(Debug, Clone)]
pub struct Captured {
    pub user_id: Uuid,
    pub to: String,
    pub purpose: Purpose,
    pub code: String,
}

impl CaptureMailer {
    pub fn sent(&self) -> Vec<Captured> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The newest code sent to `to` for `purpose`.
    pub fn last_code(&self, to: &str, purpose: Purpose) -> Option<String> {
        self.sent()
            .into_iter()
            .rev()
            .find(|m| m.to.eq_ignore_ascii_case(to) && m.purpose == purpose)
            .map(|m| m.code)
    }
}

impl Mailer for CaptureMailer {
    fn send_code(&self, mail: &CodeMail<'_>) -> Result<(), String> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Captured {
                user_id: mail.user_id,
                to: mail.to.as_str().to_owned(),
                purpose: mail.purpose,
                code: mail.code.to_owned(),
            });
        Ok(())
    }
}
