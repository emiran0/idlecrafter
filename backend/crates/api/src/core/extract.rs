//! Request extractors: the authenticated caller, the client IP and request metadata.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request};
use axum::http::header;
use axum::http::request::Parts;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::error::{ApiError, REQUEST_ID};
use super::state::AppState;

/// The caller behind a valid bearer access token. Also applies the per-user rate limit.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser {
    pub user_id: Uuid,
    pub session_id: Uuid,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if let Some(u) = parts.extensions.get::<Self>() {
            return Ok(*u);
        }
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, t)| t.trim())
            .filter(|t| !t.is_empty() && t.len() <= auth::token::MAX_TOKEN_LEN)
            .ok_or_else(ApiError::unauthorized)?;
        let hash = auth::token::hash_token(token);
        let mut conn = state.pool.acquire().await?;
        let found = db::sessions::authenticate(&mut conn, &hash, state.clock.now())
            .await?
            .ok_or_else(ApiError::unauthorized)?;
        state
            .limiters
            .user
            .hit(&found.user_id.to_string(), state.now_secs())?;
        let user = Self {
            user_id: found.user_id,
            session_id: found.session_id,
        };
        parts.extensions.insert(user);
        Ok(user)
    }
}

/// Who is calling and from where. Resolves `X-Forwarded-For` only from trusted proxies.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub ip: IpAddr,
    pub user_agent: Option<String>,
    pub request_id: Option<String>,
}

impl Ctx {
    pub fn from_parts(parts: &Parts, state: &AppState) -> Self {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |c| c.0.ip());
        let xff = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok());
        let ip = state.config.trusted_proxies.client_ip(peer, xff);
        let user_agent = parts
            .headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.chars().take(256).collect());
        let request_id = parts
            .headers
            .get(REQUEST_ID)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Self {
            ip,
            user_agent,
            request_id,
        }
    }

    pub fn ip_hash(&self, state: &AppState) -> [u8; 32] {
        use secrecy::ExposeSecret;
        auth::ip::ip_hash(
            state.config.ip_hash_secret.expose_secret().as_bytes(),
            self.ip,
        )
    }
}

impl FromRequestParts<AppState> for Ctx {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> impl Future<Output = Result<Self, ApiError>> + Send {
        std::future::ready(Ok(Self::from_parts(parts, state)))
    }
}

/// `axum::Json` whose rejections are problem documents.
#[derive(Debug, Clone, Copy, Default)]
pub struct Json<T>(pub T);

impl<T, S> FromRequest<S> for Json<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        axum::Json::<T>::from_request(req, state)
            .await
            .map(|axum::Json(v)| Self(v))
            .map_err(ApiError::from)
    }
}

/// `axum::extract::Path` whose rejections are problem documents.
#[derive(Debug, Clone, Copy, Default)]
pub struct Path<T>(pub T);

impl<T, S> FromRequestParts<S> for Path<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        axum::extract::Path::<T>::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(v)| Self(v))
            .map_err(|_| {
                ApiError::new(
                    axum::http::StatusCode::BAD_REQUEST,
                    "invalid_path",
                    "Invalid path parameter",
                )
            })
    }
}

/// Parses a content key from client input (format and length only; the engine checks it
/// exists).
pub fn content_key(raw: &str) -> Result<domain::ContentKey, ApiError> {
    domain::ContentKey::new(raw)
        .map_err(|_| ApiError::validation("invalid_key", "not a valid content key"))
}
