//! Application state shared by every handler.

use std::sync::Arc;

use auth::password::Hasher;
use auth::throttle::{FailureBackoff, RateLimiter};
use tokio::sync::Semaphore;

use super::apple::Apple;
use super::bundle::ContentBundle;
use super::cache::TtlCache;
use super::clock::Clock;
use super::config::{Config, Limits};
use super::error::ApiError;
use super::mailer::Mailer;
use super::realtime::Hub;

/// Cheap to clone: everything lives behind one `Arc`.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

pub struct Inner {
    pub pool: db::PgPool,
    pub config: Config,
    pub content: Arc<content::Content>,
    pub content_version: String,
    pub rules: Arc<domain::Rules>,
    pub bundle: Arc<ContentBundle>,
    pub clock: Arc<dyn Clock>,
    pub mailer: Arc<dyn Mailer>,
    pub apple: Apple,
    pub hasher: Arc<Hasher>,
    pub hash_permits: Semaphore,
    pub limiters: Limiters,
    /// Short-lived response cache (leaderboard first page).
    pub cache: TtlCache,
    /// This instance's sockets (D41).
    pub hub: Arc<Hub>,
}

impl std::ops::Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

/// In-memory throttles (D32).
pub struct Limiters {
    pub auth_ip: RateLimiter,
    pub refresh_ip: RateLimiter,
    pub login_identifier: RateLimiter,
    pub signups: RateLimiter,
    pub user: RateLimiter,
    pub public_ip: RateLimiter,
    pub ws_ip: RateLimiter,
    /// Chat messages per user.
    pub chat: RateLimiter,
    /// Failed password checks, keyed by login identifier or `pw:<user_id>`.
    pub failures: FailureBackoff,
}

impl Limiters {
    pub fn new(l: &Limits) -> Self {
        Self {
            auth_ip: RateLimiter::new(l.auth_per_ip_per_min, 60),
            refresh_ip: RateLimiter::new(l.refresh_per_ip_per_min, 60),
            login_identifier: RateLimiter::new(l.login_per_identifier_per_min, 60),
            signups: RateLimiter::new(l.signups_per_hour, 3600),
            user: RateLimiter::new(l.user_per_min, 60),
            public_ip: RateLimiter::new(l.public_per_ip_per_min, 60),
            ws_ip: RateLimiter::new(l.ws_per_ip_per_min, 60),
            chat: RateLimiter::new(l.chat_per_window, l.chat_window_secs),
            failures: FailureBackoff::new(
                l.login_free_failures,
                l.login_backoff_base_secs,
                l.login_backoff_max_secs,
                24 * 3600,
            ),
        }
    }
}

pub struct Parts {
    pub pool: db::PgPool,
    pub config: Config,
    pub content: Arc<content::Content>,
    pub content_version: String,
    pub rules: Arc<domain::Rules>,
    pub bundle: Arc<ContentBundle>,
    pub clock: Arc<dyn Clock>,
    pub mailer: Arc<dyn Mailer>,
    pub apple: Apple,
    pub hasher: Arc<Hasher>,
}

impl AppState {
    pub fn new(p: Parts) -> Self {
        let limiters = Limiters::new(&p.config.limits);
        let hash_permits = Semaphore::new(p.config.limits.max_concurrent_hashes.max(1));
        Self(Arc::new(Inner {
            pool: p.pool,
            content: p.content,
            content_version: p.content_version,
            rules: p.rules,
            bundle: p.bundle,
            clock: p.clock,
            mailer: p.mailer,
            apple: p.apple,
            hasher: p.hasher,
            hash_permits,
            limiters,
            cache: TtlCache::default(),
            hub: Arc::new(Hub::new(&p.config.ws)),
            config: p.config,
        }))
    }

    /// Current time as Unix seconds, for the throttles.
    pub fn now_secs(&self) -> i64 {
        self.clock.now().unix_timestamp()
    }

    /// Hashes a password off the async runtime, bounded by `max_concurrent_hashes`.
    pub async fn hash_password(&self, password: String) -> Result<String, ApiError> {
        let _permit = self
            .hash_permits
            .acquire()
            .await
            .map_err(|e| ApiError::internal(&e))?;
        let hasher = Arc::clone(&self.hasher);
        tokio::task::spawn_blocking(move || hasher.hash(&password))
            .await
            .map_err(|e| ApiError::internal(&e))?
            .map_err(ApiError::from)
    }

    /// Verifies `password` against `phc`, or burns the same time when there's no account.
    pub async fn verify_password(
        &self,
        password: String,
        phc: Option<String>,
    ) -> Result<bool, ApiError> {
        let _permit = self
            .hash_permits
            .acquire()
            .await
            .map_err(|e| ApiError::internal(&e))?;
        let hasher = Arc::clone(&self.hasher);
        tokio::task::spawn_blocking(move || match phc {
            Some(phc) => hasher.verify(&password, &phc),
            None => hasher.dummy_verify(&password),
        })
        .await
        .map_err(|e| ApiError::internal(&e))
    }
}
