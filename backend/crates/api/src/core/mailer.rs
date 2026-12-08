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

    /// A delivery check (`admin-cli mail test`, INFRA §5).
    fn send_test(&self, to: &Email) -> Result<(), String>;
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

    fn send_test(&self, _to: &Email) -> Result<(), String> {
        tracing::info!("test mail (MAILER=log): nothing is sent");
        Ok(())
    }
}

/// Keeps every mail in memory (tests): codes, and test mails apart so they never look like a
/// code.
#[derive(Debug, Default)]
pub struct CaptureMailer {
    codes: std::sync::Mutex<Vec<Captured>>,
    tests: std::sync::Mutex<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct Captured {
    pub user_id: Uuid,
    pub to: String,
    pub purpose: Purpose,
    pub code: String,
}

impl CaptureMailer {
    /// Addresses that got a test mail (`admin-cli mail test`).
    pub fn tests(&self) -> Vec<String> {
        self.tests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn sent(&self) -> Vec<Captured> {
        self.codes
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
        self.codes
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

    fn send_test(&self, to: &Email) -> Result<(), String> {
        self.tests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(to.as_str().to_owned());
        Ok(())
    }
}
