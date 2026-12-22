//! Talking to Apple for Sign in with Apple (D59): public keys, and token revocation when an
//! account is deleted. The checks themselves are in `auth::apple`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use auth::apple::{self, AppleError, ClientKey, Identity, Keys};
use axum::body::Bytes;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use sqlx::PgConnection;
use time::OffsetDateTime;
use tokio::sync::Mutex;

use super::error::ApiError;

/// Apple rotates its keys rarely; a day-old set is fine while it has the key we need.
const KEYS_TTL_SECS: i64 = 24 * 3600;
/// Tokens naming unknown keys can't make us ask Apple more often than this.
const KEYS_RETRY_SECS: i64 = 30;
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: usize = 64 * 1024;

pub type Reply<'a> = Pin<Box<dyn Future<Output = Result<(u16, Vec<u8>), String>> + Send + 'a>>;

/// Requests to `appleid.apple.com` (tests answer them locally).
pub trait AppleHttp: Send + Sync {
    /// `GET path`, or a form `POST` when there is a body. Errors never contain the body.
    fn send(&self, path: &'static str, form: Option<String>) -> Reply<'_>;
}

pub struct LiveAppleHttp(Client<hyper_rustls::HttpsConnector<HttpConnector>, Full<Bytes>>);

impl LiveAppleHttp {
    #[expect(
        deprecated,
        reason = "the replacement takes a rustls type, so rustls would become a direct dependency; \
                  this one picks ring, the only provider in the tree (tested below)"
    )]
    pub fn new() -> Result<Self, String> {
        let https = hyper_rustls::HttpsConnectorBuilder::new()
            .with_native_roots()
            .map_err(|e| format!("system certificates: {e}"))?
            .https_only()
            .enable_http1()
            .build();
        Ok(Self(Client::builder(TokioExecutor::new()).build(https)))
    }
}

impl AppleHttp for LiveAppleHttp {
    fn send(&self, path: &'static str, form: Option<String>) -> Reply<'_> {
        Box::pin(async move {
            let mut req = Request::builder()
                .uri(format!("{}{path}", apple::ISSUER))
                .header(header::ACCEPT, "application/json");
            if form.is_some() {
                req = req
                    .method(Method::POST)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            }
            let req = req
                .body(Full::from(form.unwrap_or_default()))
                .map_err(|e| e.to_string())?;
            let exchange = async {
                let res = self.0.request(req).await.map_err(|e| e.to_string())?;
                let status = res.status().as_u16();
                let body = Limited::new(res.into_body(), MAX_BODY)
                    .collect()
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((status, body.to_bytes().to_vec()))
            };
            tokio::time::timeout(TIMEOUT, exchange)
                .await
                .map_err(|_| "timed out".to_owned())?
        })
    }
}

#[derive(Default)]
struct KeyCache {
    keys: Option<Arc<Keys>>,
    fetched_at: i64,
    tried_at: Option<i64>,
}

/// Sign in with Apple, or nothing when the server has no Apple settings.
pub struct Apple {
    key: Option<Arc<ClientKey>>,
    http: Arc<dyn AppleHttp>,
    cache: Mutex<KeyCache>,
}

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "apple_unavailable",
        "Sign in with Apple is not available right now",
    )
}

/// `403`, not `401`: the session of a player who confirms a deletion is fine, and the app would
/// end it on a `401`.
fn invalid() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "apple_invalid",
        "Apple sign-in could not be confirmed",
    )
}

/// Uses up the sign-in's nonce: an identity token works once.
pub async fn use_nonce(conn: &mut PgConnection, identity: &Identity) -> Result<(), ApiError> {
    let expires =
        OffsetDateTime::from_unix_timestamp(identity.expires_at).map_err(|_| invalid())?;
    if db::apple::use_nonce(conn, &identity.nonce_hash, expires).await? {
        Ok(())
    } else {
        Err(invalid())
    }
}

impl Apple {
    pub fn new(key: Option<Arc<ClientKey>>, http: Arc<dyn AppleHttp>) -> Self {
        Self {
            key,
            http,
            cache: Mutex::default(),
        }
    }

    /// Checks an identity token. The caller must still use up its nonce.
    pub async fn verify(&self, token: &str, nonce: &str, now: i64) -> Result<Identity, ApiError> {
        let key = self.key.as_ref().ok_or_else(unavailable)?;
        let refused = |e: AppleError| {
            tracing::info!(reason = %e, "apple identity token refused");
            invalid()
        };
        let kid = apple::key_id(token).map_err(refused)?;
        let keys = self.keys_with(&kid, now).await?;
        apple::verify(token, &keys, key.client_id(), nonce, now).map_err(refused)
    }

    /// Apple's keys, fetched again when old or when `kid` isn't among them.
    async fn keys_with(&self, kid: &str, now: i64) -> Result<Arc<Keys>, ApiError> {
        let mut c = self.cache.lock().await;
        let known = c.keys.as_ref().is_some_and(|k| k.contains(kid));
        let stale = !known || now - c.fetched_at >= KEYS_TTL_SECS;
        if stale && c.tried_at.is_none_or(|t| now - t >= KEYS_RETRY_SECS) {
            c.tried_at = Some(now);
            let fetched = match self.http.send("/auth/keys", None).await {
                Ok((200, body)) => Keys::parse(&body).map_err(|e| e.to_string()),
                Ok((status, _)) => Err(format!("status {status}")),
                Err(e) => Err(e),
            };
            match fetched {
                Ok(k) => {
                    c.keys = Some(Arc::new(k));
                    c.fetched_at = now;
                }
                // Old keys still work: Apple keeps signing with them for a while.
                Err(e) => tracing::warn!(error = %e, "fetching Apple's keys failed"),
            }
        }
        c.keys.clone().ok_or_else(unavailable)
    }

    /// Ends the app's access to this Apple account: trades the one-time code of a fresh sign-in
    /// for a token and revokes it (App Store Review Guideline 5.1.1(v)).
    pub async fn revoke(&self, code: &str, now: i64) -> Result<(), String> {
        #[derive(serde::Deserialize)]
        struct Tokens {
            refresh_token: String,
        }
        let key = self.key.as_ref().ok_or("not configured")?;
        let secret = key.client_secret(now).map_err(|e| e.to_string())?;
        let id = key.client_id();
        let form = form(&[
            ("client_id", id),
            ("client_secret", &secret),
            ("grant_type", "authorization_code"),
            ("code", code),
        ]);
        let tokens: Tokens = match self.http.send("/auth/token", Some(form)).await? {
            (200, body) => serde_json::from_slice(&body).map_err(|_| "unexpected token reply")?,
            (status, _) => return Err(format!("token: status {status}")),
        };
        let form = self::form(&[
            ("client_id", id),
            ("client_secret", &secret),
            ("token", &tokens.refresh_token),
            ("token_type_hint", "refresh_token"),
        ]);
        match self.http.send("/auth/revoke", Some(form)).await? {
            (200, _) => Ok(()),
            (status, _) => Err(format!("revoke: status {status}")),
        }
    }
}

/// `application/x-www-form-urlencoded`.
fn form(fields: &[(&str, &str)]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for (k, v) in fields {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(k);
        out.push('=');
        for b in v.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                out.push(char::from(b));
            } else {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_live_client_can_be_built() {
        assert!(super::LiveAppleHttp::new().is_ok());
    }

    #[test]
    fn form_escapes_values() {
        assert_eq!(
            super::form(&[("a", "x y&z=é"), ("b", "1.2-3_~")]),
            "a=x%20y%26z%3D%C3%A9&b=1.2-3_~"
        );
    }
}
