//! Typed configuration from environment variables (BACKEND §7). Startup fails fast on a
//! missing or invalid value. Secrets are `SecretString` and never printed.

use std::net::SocketAddr;
use std::path::PathBuf;

use auth::ip::TrustedProxies;
use secrecy::{ExposeSecret, SecretString};

#[derive(Debug, thiserror::Error)]
#[error("config: {var}: {reason}")]
pub struct ConfigError {
    pub var: &'static str,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailerKind {
    /// Codes are written to the server log (dev and staging; D20).
    Log,
}

/// Throttle settings (SECURITY §2). Defaults are the production values.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Unauthenticated auth endpoints (register, login, forgot, reset), per client IP.
    pub auth_per_ip_per_min: u32,
    /// Login attempts per identifier.
    pub login_per_identifier_per_min: u32,
    /// Failed logins (or password checks) before exponential backoff starts.
    pub login_free_failures: u32,
    pub login_backoff_base_secs: u32,
    pub login_backoff_max_secs: u32,
    /// Accounts created per hour, server-wide.
    pub signups_per_hour: u32,
    /// `POST /auth/refresh`, per client IP.
    pub refresh_per_ip_per_min: u32,
    /// Every authenticated endpoint, per user.
    pub user_per_min: u32,
    /// Public static files (`/assets`, dev only), per client IP.
    pub public_per_ip_per_min: u32,
    /// Concurrent Argon2 computations (each holds 19 MiB).
    pub max_concurrent_hashes: usize,
    /// Chat messages per user per `chat_window_secs` (D10).
    pub chat_per_window: u32,
    pub chat_window_secs: u32,
    /// `GET /ws` upgrades per client IP per minute.
    pub ws_per_ip_per_min: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            auth_per_ip_per_min: 10,
            login_per_identifier_per_min: 5,
            login_free_failures: 10,
            login_backoff_base_secs: 2,
            login_backoff_max_secs: 15 * 60,
            signups_per_hour: 200,
            refresh_per_ip_per_min: 30,
            user_per_min: 120,
            public_per_ip_per_min: 600,
            max_concurrent_hashes: 4,
            chat_per_window: 5,
            chat_window_secs: 10,
            ws_per_ip_per_min: 60,
        }
    }
}

fn parse<T: std::str::FromStr>(var: &'static str, v: &str) -> Result<T, ConfigError>
where
    T::Err: std::fmt::Display,
{
    v.trim().parse().map_err(|e: T::Err| ConfigError {
        var,
        reason: e.to_string(),
    })
}

pub struct Config {
    pub database_url: SecretString,
    pub database_max_connections: u32,
    pub bind_addr: SocketAddr,
    pub metrics_addr: SocketAddr,
    pub public_base_url: String,
    pub asset_base_url: String,
    pub trusted_proxies: TrustedProxies,
    pub mailer: MailerKind,
    pub content_dir: PathBuf,
    /// Key for `sessions.ip_hash` (at least 16 bytes).
    pub ip_hash_secret: SecretString,
    /// Serve `/assets/<hash>.png` from the API (dev only; Caddy serves them in prod).
    pub serve_assets: bool,
    /// Whole-request timeout, including waiting for the player's row lock.
    pub request_timeout: std::time::Duration,
    pub ws: WsConfig,
    pub limits: Limits,
}

/// `WebSocket` gateway settings (BACKEND §4, D41).
#[derive(Debug, Clone)]
pub struct WsConfig {
    /// Server `ping` interval; two unanswered pings close the socket.
    pub ping: std::time::Duration,
    /// Frames queued per socket before a slow client is dropped.
    pub buffer: usize,
    /// Open sockets on this instance.
    pub max_connections: usize,
    /// Open sockets per user on this instance.
    pub max_per_user: usize,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"[redacted]")
            .field("database_max_connections", &self.database_max_connections)
            .field("bind_addr", &self.bind_addr)
            .field("metrics_addr", &self.metrics_addr)
            .field("public_base_url", &self.public_base_url)
            .field("asset_base_url", &self.asset_base_url)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("mailer", &self.mailer)
            .field("content_dir", &self.content_dir)
            .field("ip_hash_secret", &"[redacted]")
            .field("serve_assets", &self.serve_assets)
            .field("request_timeout", &self.request_timeout)
            .field("ws", &self.ws)
            .field("limits", &self.limits)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Builds the config from any variable source (tests pass a map).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |var: &'static str| get(var).filter(|v| !v.trim().is_empty());
        let required = |var: &'static str| {
            get(var).ok_or(ConfigError {
                var,
                reason: "required".into(),
            })
        };

        let database_url = SecretString::from(required("DATABASE_URL")?);
        let database_max_connections = match get("DATABASE_MAX_CONNECTIONS") {
            Some(v) => parse("DATABASE_MAX_CONNECTIONS", &v)?,
            None => 20,
        };
        let bind_addr = parse(
            "BIND_ADDR",
            &get("BIND_ADDR").unwrap_or("0.0.0.0:8080".into()),
        )?;
        let metrics_addr = parse(
            "METRICS_ADDR",
            &get("METRICS_ADDR").unwrap_or("127.0.0.1:9090".into()),
        )?;
        let public_base_url = required("PUBLIC_BASE_URL")?;
        let asset_base_url = required("ASSET_BASE_URL")?;
        for (var, url) in [
            ("PUBLIC_BASE_URL", &public_base_url),
            ("ASSET_BASE_URL", &asset_base_url),
        ] {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(ConfigError {
                    var,
                    reason: "must start with http:// or https://".into(),
                });
            }
        }
        let trusted_proxies = TrustedProxies::parse(&get("TRUSTED_PROXIES").unwrap_or_default())
            .map_err(|e| ConfigError {
                var: "TRUSTED_PROXIES",
                reason: e.to_string(),
            })?;
        let mailer = match get("MAILER").as_deref() {
            None | Some("log") => MailerKind::Log,
            Some("smtp") => {
                return Err(ConfigError {
                    var: "MAILER",
                    reason:
                        "smtp is not available yet; the provider is pending (D20). Use MAILER=log"
                            .into(),
                });
            }
            Some(other) => {
                return Err(ConfigError {
                    var: "MAILER",
                    reason: format!("unknown mailer {other:?} (log|smtp)"),
                });
            }
        };
        let content_dir = PathBuf::from(get("CONTENT_DIR").unwrap_or("content".into()));
        let ip_hash_secret = SecretString::from(required("IP_HASH_SECRET")?);
        if ip_hash_secret.expose_secret().len() < 16 {
            return Err(ConfigError {
                var: "IP_HASH_SECRET",
                reason: "must be at least 16 characters".into(),
            });
        }
        let serve_assets = match get("SERVE_ASSETS").as_deref() {
            None | Some("false" | "0") => false,
            Some("true" | "1") => true,
            Some(_) => {
                return Err(ConfigError {
                    var: "SERVE_ASSETS",
                    reason: "must be true or false".into(),
                });
            }
        };
        let timeout_secs: u64 = match get("REQUEST_TIMEOUT_SECS") {
            Some(v) => parse("REQUEST_TIMEOUT_SECS", &v)?,
            None => 15,
        };
        if timeout_secs == 0 {
            return Err(ConfigError {
                var: "REQUEST_TIMEOUT_SECS",
                reason: "must be at least 1".into(),
            });
        }
        Ok(Self {
            database_url,
            database_max_connections,
            bind_addr,
            metrics_addr,
            public_base_url,
            asset_base_url,
            trusted_proxies,
            mailer,
            content_dir,
            ip_hash_secret,
            serve_assets,
            request_timeout: std::time::Duration::from_secs(timeout_secs),
            ws: WsConfig::from_lookup(&get)?,
            limits: Limits::from_lookup(&get)?,
        })
    }
}

impl Limits {
    /// The defaults, plus the few overridable ones. Load tests open many sockets from one
    /// address (`WS_UPGRADES_PER_IP_PER_MIN`).
    fn from_lookup(get: &impl Fn(&'static str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut l = Self::default();
        if let Some(v) = get("WS_UPGRADES_PER_IP_PER_MIN") {
            l.ws_per_ip_per_min = parse("WS_UPGRADES_PER_IP_PER_MIN", &v)?;
        }
        Ok(l)
    }
}

impl WsConfig {
    fn from_lookup(get: &impl Fn(&'static str) -> Option<String>) -> Result<Self, ConfigError> {
        let positive = |var: &'static str, default: u64| -> Result<u64, ConfigError> {
            let v: u64 = match get(var) {
                Some(v) => parse(var, &v)?,
                None => default,
            };
            if v == 0 {
                return Err(ConfigError {
                    var,
                    reason: "must be at least 1".into(),
                });
            }
            Ok(v)
        };
        let to_usize = |var: &'static str, v: u64| {
            usize::try_from(v).map_err(|_| ConfigError {
                var,
                reason: "too large".into(),
            })
        };
        Ok(Self {
            ping: std::time::Duration::from_secs(positive("WS_PING_SECS", 25)?),
            buffer: to_usize("WS_BUFFER", positive("WS_BUFFER", 256)?)?,
            max_connections: to_usize("WS_MAX_CONNECTIONS", positive("WS_MAX_CONNECTIONS", 5000)?)?,
            max_per_user: 5,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(extra: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let mut m: HashMap<String, String> = [
            ("DATABASE_URL", "postgres://u:p@localhost/db"),
            ("PUBLIC_BASE_URL", "http://localhost:8080"),
            ("ASSET_BASE_URL", "http://localhost:8080/assets"),
            ("IP_HASH_SECRET", "unit-test-ip-hash-key"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        for (k, v) in extra {
            m.insert((*k).to_owned(), (*v).to_owned());
        }
        Config::from_lookup(|k| m.get(k).cloned())
    }

    #[test]
    fn defaults_and_redaction() {
        let c = env(&[]).unwrap();
        assert_eq!(c.database_max_connections, 20);
        assert_eq!(c.bind_addr.port(), 8080);
        assert_eq!(c.mailer, MailerKind::Log);
        assert!(!c.serve_assets);
        assert_eq!(c.request_timeout.as_secs(), 15);
        assert_eq!(c.ws.ping.as_secs(), 25);
        assert_eq!(c.ws.buffer, 256);
        assert_eq!(c.ws.max_connections, 5000);
        assert_eq!(env(&[("WS_BUFFER", "0")]).unwrap_err().var, "WS_BUFFER");
        assert_eq!(
            env(&[("WS_PING_SECS", "x")]).unwrap_err().var,
            "WS_PING_SECS"
        );
        assert_eq!(env(&[("WS_BUFFER", "8")]).unwrap().ws.buffer, 8);
        assert_eq!(c.limits.ws_per_ip_per_min, 60);
        assert_eq!(
            env(&[("WS_UPGRADES_PER_IP_PER_MIN", "5000")])
                .unwrap()
                .limits
                .ws_per_ip_per_min,
            5000
        );
        assert_eq!(
            env(&[("REQUEST_TIMEOUT_SECS", "0")]).unwrap_err().var,
            "REQUEST_TIMEOUT_SECS"
        );
        assert!(env(&[("SERVE_ASSETS", "true")]).unwrap().serve_assets);
        assert_eq!(
            env(&[("SERVE_ASSETS", "yes")]).unwrap_err().var,
            "SERVE_ASSETS"
        );
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("u:p@"), "{dbg}");
        assert!(!dbg.contains("unit-test-ip-hash-key"), "{dbg}");
    }

    #[test]
    fn fails_fast() {
        assert_eq!(
            env(&[("DATABASE_URL", "")]).unwrap_err().var,
            "DATABASE_URL"
        );
        assert_eq!(env(&[("BIND_ADDR", "nope")]).unwrap_err().var, "BIND_ADDR");
        assert_eq!(env(&[("MAILER", "smtp")]).unwrap_err().var, "MAILER");
        assert_eq!(
            env(&[("MAILER", "carrier-pigeon")]).unwrap_err().var,
            "MAILER"
        );
        assert_eq!(
            env(&[("TRUSTED_PROXIES", "x")]).unwrap_err().var,
            "TRUSTED_PROXIES"
        );
        assert_eq!(
            env(&[("IP_HASH_SECRET", "short")]).unwrap_err().var,
            "IP_HASH_SECRET"
        );
        assert_eq!(
            env(&[("PUBLIC_BASE_URL", "ftp://x")]).unwrap_err().var,
            "PUBLIC_BASE_URL"
        );
        assert_eq!(
            env(&[("DATABASE_MAX_CONNECTIONS", "-1")]).unwrap_err().var,
            "DATABASE_MAX_CONNECTIONS"
        );
    }
}
