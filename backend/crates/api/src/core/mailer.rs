//! Outgoing email behind a trait (BACKEND §1). `MAILER=log` writes codes to the server log
//! (dev and staging only); `MAILER=smtp` sends through an SMTP relay (D20).

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use auth::identity::Email;
use db::email_codes::Purpose;
use lettre::message::{Mailbox, Message, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use secrecy::ExposeSecret;
use uuid::Uuid;

use super::config::{SmtpConfig, SmtpTls};

/// What `send_test` returns: it waits for the relay's answer.
pub type TestFuture<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

/// A one-time code to deliver.
pub struct CodeMail<'a> {
    pub user_id: Uuid,
    pub to: &'a Email,
    pub purpose: Purpose,
    pub code: &'a str,
}

pub trait Mailer: Send + Sync + 'static {
    /// Delivers or queues the mail without waiting for the network, so a request never
    /// waits on the relay (and an existing email doesn't make `forgot` slower). An error means
    /// it could not even be queued; the caller logs it and the user can ask for a new code.
    fn send_code(&self, mail: &CodeMail<'_>) -> Result<(), String>;

    /// A delivery check (`admin-cli mail test`, INFRA §8): waits for the relay's answer.
    fn send_test<'a>(&'a self, to: &'a Email) -> TestFuture<'a>;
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

    fn send_test<'a>(&'a self, _to: &'a Email) -> TestFuture<'a> {
        tracing::info!("test mail (MAILER=log): nothing is sent");
        Box::pin(async { Ok(()) })
    }
}

/// Gives up on a relay that stops answering.
const SMTP_TIMEOUT: Duration = Duration::from_secs(20);

/// Sends plain-text mails through an SMTP relay (Resend in prod, D20). Connections are
/// pooled; code mails go out on a background task.
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl std::fmt::Debug for SmtpMailer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpMailer").finish_non_exhaustive()
    }
}

impl SmtpMailer {
    pub fn new(c: &SmtpConfig) -> Result<Self, String> {
        let builder = match c.tls {
            SmtpTls::Implicit => AsyncSmtpTransport::<Tokio1Executor>::relay(&c.host),
            SmtpTls::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&c.host),
            SmtpTls::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
                &c.host,
            )),
        }
        .map_err(|e| format!("smtp: {}", describe(&e)))?;
        let transport = builder
            .port(c.port)
            .credentials(Credentials::new(
                c.user.clone(),
                c.password.expose_secret().to_owned(),
            ))
            // Greet as the sending domain rather than this machine's name.
            .hello_name(ClientId::Domain(c.from.email.domain().to_owned()))
            .timeout(Some(SMTP_TIMEOUT))
            .build();
        Ok(Self {
            transport,
            from: c.from.clone(),
        })
    }

    fn message(&self, to: &Email, subject: &str, body: String) -> Result<Message, String> {
        let to: Mailbox = to
            .as_str()
            .parse()
            .map_err(|_| "recipient is not a valid mailbox".to_owned())?;
        Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(body)
            .map_err(|e| format!("building the mail: {e}"))
    }
}

/// The subject and plain-text body of a code mail.
fn code_text(purpose: Purpose, code: &str) -> (&'static str, String) {
    let minutes = auth::code::CODE_TTL_SECS / 60;
    let (subject, what) = match purpose {
        Purpose::VerifyEmail => (
            "Your IdleCrafter verification code",
            "verify your email address",
        ),
        Purpose::PasswordReset => (
            "Your IdleCrafter password reset code",
            "reset your password",
        ),
    };
    let body = format!(
        "Your code to {what} is:\n\n    {code}\n\n\
         Enter it in the app. It expires in {minutes} minutes and works once.\n\n\
         If you didn't ask for this, ignore this email. Nobody from IdleCrafter will ever ask \
         you for this code.\n"
    );
    (subject, body)
}

/// A relay error without its free text: SMTP replies can echo the recipient's address, and
/// addresses never reach the logs (SECURITY §1).
fn describe(e: &lettre::transport::smtp::Error) -> String {
    if let Some(code) = e.status() {
        let kind = if e.is_permanent() {
            "permanent"
        } else {
            "transient"
        };
        format!("relay answered {code} ({kind})")
    } else if e.is_timeout() {
        "relay timed out".into()
    } else if e.is_tls() {
        "TLS failed".into()
    } else if e.is_client() {
        "client error".into()
    } else {
        "connection or protocol error".into()
    }
}

impl Mailer for SmtpMailer {
    fn send_code(&self, mail: &CodeMail<'_>) -> Result<(), String> {
        let (subject, body) = code_text(mail.purpose, mail.code);
        let message = self.message(mail.to, subject, body)?;
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| "no async runtime to send on".to_owned())?;
        let transport = self.transport.clone();
        let (user_id, purpose) = (mail.user_id, mail.purpose.as_str());
        runtime.spawn(async move {
            match transport.send(message).await {
                Ok(_) => tracing::info!(user_id = %user_id, purpose, "email code sent"),
                Err(e) => tracing::error!(
                    user_id = %user_id,
                    purpose,
                    error = %describe(&e),
                    "sending code failed"
                ),
            }
        });
        Ok(())
    }

    fn send_test<'a>(&'a self, to: &'a Email) -> TestFuture<'a> {
        Box::pin(async move {
            let message = self.message(
                to,
                "IdleCrafter test mail",
                "This is a test from IdleCrafter's admin-cli. Mail delivery works.\n".into(),
            )?;
            self.transport
                .send(message)
                .await
                .map(|_| ())
                .map_err(|e| describe(&e))
        })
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

    fn send_test<'a>(&'a self, to: &'a Email) -> TestFuture<'a> {
        self.tests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(to.as_str().to_owned());
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use secrecy::SecretString;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn code_mails_are_plain_and_name_the_code() {
        let (subject, body) = code_text(Purpose::VerifyEmail, "042137");
        assert!(subject.contains("verification"));
        assert!(body.contains("    042137\n"));
        assert!(body.contains("15 minutes"));
        let (subject, body) = code_text(Purpose::PasswordReset, "000001");
        assert!(subject.contains("password reset"));
        assert!(body.contains("reset your password"));
    }

    /// What the fake relay saw, and whether it rejects recipients.
    #[derive(Default)]
    struct Relay {
        log: Mutex<Vec<String>>,
        reject_rcpt: bool,
    }

    /// A minimal SMTP server on localhost: enough of the protocol for lettre to send.
    async fn fake_relay(reject_rcpt: bool) -> (u16, Arc<Relay>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let relay = Arc::new(Relay {
            reject_rcpt,
            ..Relay::default()
        });
        let seen = relay.clone();
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    return;
                };
                let seen = seen.clone();
                tokio::spawn(async move {
                    let (r, mut w) = sock.into_split();
                    let mut lines = BufReader::new(r).lines();
                    w.write_all(b"220 fake ESMTP\r\n").await.unwrap();
                    let mut in_data = false;
                    while let Ok(Some(line)) = lines.next_line().await {
                        seen.log.lock().unwrap().push(line.clone());
                        let reply: &[u8] = if in_data {
                            if line == "." {
                                in_data = false;
                                b"250 queued\r\n"
                            } else {
                                continue;
                            }
                        } else {
                            match line
                                .split(' ')
                                .next()
                                .unwrap_or("")
                                .to_ascii_uppercase()
                                .as_str()
                            {
                                "EHLO" => b"250-fake\r\n250 AUTH PLAIN LOGIN\r\n",
                                "AUTH" => b"235 ok\r\n",
                                "RCPT" if seen.reject_rcpt => {
                                    b"550 5.1.1 <someone@example.com> no such user\r\n"
                                }
                                "DATA" => {
                                    in_data = true;
                                    b"354 go\r\n"
                                }
                                "QUIT" => {
                                    let _ = w.write_all(b"221 bye\r\n").await;
                                    return;
                                }
                                _ => b"250 ok\r\n",
                            }
                        };
                        w.write_all(reply).await.unwrap();
                    }
                });
            }
        });
        (port, relay)
    }

    fn mailer(port: u16) -> SmtpMailer {
        SmtpMailer::new(&SmtpConfig {
            host: "localhost".into(),
            port,
            tls: SmtpTls::None,
            user: "resend".into(),
            password: SecretString::from("re_test"),
            from: "IdleCrafter <noreply@example.com>".parse().unwrap(),
        })
        .unwrap()
    }

    #[tokio::test]
    async fn sends_through_the_relay() {
        let (port, relay) = fake_relay(false).await;
        let m = mailer(port);
        let to = Email::parse("player@example.com").unwrap();
        m.send_test(&to).await.unwrap();
        m.send_code(&CodeMail {
            user_id: Uuid::nil(),
            to: &to,
            purpose: Purpose::VerifyEmail,
            code: "123456",
        })
        .unwrap();
        // The code goes out on a background task.
        for _ in 0..100 {
            if relay
                .log
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("123456"))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let log = relay.log.lock().unwrap().join("\n");
        assert!(log.contains("EHLO example.com"), "{log}");
        assert!(log.contains("AUTH"), "{log}");
        assert!(log.contains("MAIL FROM:<noreply@example.com>"), "{log}");
        assert!(log.contains("RCPT TO:<player@example.com>"), "{log}");
        assert!(
            log.contains("From: IdleCrafter <noreply@example.com>"),
            "{log}"
        );
        assert!(log.contains("Subject: IdleCrafter test mail"), "{log}");
        assert!(log.contains("Content-Type: text/plain"), "{log}");
        assert!(log.contains("    123456"), "{log}");
    }

    #[tokio::test]
    async fn relay_errors_never_carry_the_address() {
        let (port, _) = fake_relay(true).await;
        let to = Email::parse("someone@example.com").unwrap();
        let err = mailer(port).send_test(&to).await.unwrap_err();
        assert!(err.contains("550") && err.contains("permanent"), "{err}");
        assert!(!err.contains('@'), "{err}");
    }

    #[tokio::test]
    async fn unreachable_relay_is_an_error() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        let to = Email::parse("someone@example.com").unwrap();
        assert!(mailer(port).send_test(&to).await.is_err());
    }
}
