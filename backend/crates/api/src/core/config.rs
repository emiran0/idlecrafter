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

#[derive(Debug, Clone)]
pub enum MailerKind {
    /// Codes are written to the server log (dev and staging; D20).
    Log,
    /// Codes are sent through an SMTP relay (prod; D20).
    Smtp(SmtpConfig),
}

/// How the SMTP connection is encrypted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    /// TLS from the first byte (ports 465 and 2465).
    Implicit,
    /// Plain connection upgraded with `STARTTLS`, which is required (ports 587, 2587, 25).
    StartTls,
    /// No encryption. Only accepted for a relay on this machine (a local mail catcher).
    None,
}

/// SMTP relay settings (INFRA §7). The password is a secret and never printed.
#[derive(Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub tls: SmtpTls,
    pub user: String,
    pub password: SecretString,
    /// The `From` mailbox, e.g. `IdleCrafter <noreply@example.com>`.
    pub from: lettre::message::Mailbox,
}

impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("tls", &self.tls)
            .field("user", &self.user)
            .field("password", &"[redacted]")
            .field("from", &self.from.to_string())
            .finish()
    }
}

impl SmtpConfig {
    fn from_lookup(get: &impl Fn(&'static str) -> Option<String>) -> Result<Self, ConfigError> {
        let required = |var: &'static str| {
            get(var).ok_or(ConfigError {
                var,
                reason: "required when MAILER=smtp".into(),
            })
        };
        let host = required("SMTP_HOST")?.trim().to_owned();
        let port: u16 = match get("SMTP_PORT") {
            Some(v) => parse("SMTP_PORT", &v)?,
            None => 465,
        };
        if port == 0 {
            return Err(ConfigError {
                var: "SMTP_PORT",
                reason: "must be at least 1".into(),
            });
        }
        let tls = match get("SMTP_TLS").as_deref().map(str::trim) {
            None => {
                if matches!(port, 465 | 2465) {
                    SmtpTls::Implicit
                } else {
                    SmtpTls::StartTls
                }
            }
            Some("implicit") => SmtpTls::Implicit,
            Some("starttls") => SmtpTls::StartTls,
            Some("none") => SmtpTls::None,
            Some(other) => {
                return Err(ConfigError {
                    var: "SMTP_TLS",
                    reason: format!("unknown mode {other:?} (implicit|starttls|none)"),
                });
            }
        };
        if tls == SmtpTls::None && !matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
            return Err(ConfigError {
                var: "SMTP_TLS",
                reason: "none is only allowed for a relay on localhost".into(),
            });
        }
        let user = required("SMTP_USER")?.trim().to_owned();
        let password = SecretString::from(required("SMTP_PASSWORD")?);
        let from =
            required("MAIL_FROM")?
                .trim()
                .parse()
                .map_err(|e: lettre::address::AddressError| ConfigError {
                    var: "MAIL_FROM",
                    reason: format!("not a mailbox ({e}); use `Name <address@domain>`"),
                })?;
        Ok(Self {
            host,
            port,
            tls,
            user,
            password,
            from,
        })
    }
}

/// Sign in with Apple (INFRA §7, D59). All four or none: without them the server answers
/// `apple_unavailable`.
#[derive(Clone)]
pub struct AppleConfig {
    /// The app's bundle id; Apple's tokens must be issued for it.
    pub client_id: String,
    pub team_id: String,
    pub key_id: String,
    /// The `.p8` key: whole file or its base64 body on one line.
    pub private_key: SecretString,
}

impl std::fmt::Debug for AppleConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleConfig")
            .field("client_id", &self.client_id)
            .field("team_id", &self.team_id)
            .field("key_id", &self.key_id)
            .field("private_key", &"[redacted]")
            .finish()
    }
}

impl AppleConfig {
    fn from_lookup(
        get: &impl Fn(&'static str) -> Option<String>,
    ) -> Result<Option<Self>, ConfigError> {
        const VARS: [&str; 4] = [
            "APPLE_CLIENT_ID",
            "APPLE_TEAM_ID",
            "APPLE_KEY_ID",
            "APPLE_PRIVATE_KEY",
        ];
        if VARS.iter().all(|v| get(v).is_none()) {
            return Ok(None);
        }
        let required = |var: &'static str| {
            get(var)
                .map(|v| v.trim().to_owned())
                .ok_or_else(|| ConfigError {
                    var,
                    reason: "required with the other APPLE_ variables".into(),
                })
        };
        Ok(Some(Self {
            client_id: required(VARS[0])?,
            team_id: required(VARS[1])?,
            key_id: required(VARS[2])?,
            private_key: SecretString::from(required(VARS[3])?),
        }))
    }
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
    /// Public static files (`/assets`), per client IP.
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
            user_per_min: 300,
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
    pub apple: Option<AppleConfig>,
    pub content_dir: PathBuf,
    /// Key for `sessions.ip_hash` (at least 16 bytes).
    pub ip_hash_secret: SecretString,
    /// Serve `/assets/<hash>.png` from the API (dev, staging and prod: D52).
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
            .field("apple", &self.apple)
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
            Some("smtp") => MailerKind::Smtp(SmtpConfig::from_lookup(&get)?),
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
            apple: AppleConfig::from_lookup(&get)?,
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
        assert!(matches!(c.mailer, MailerKind::Log));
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
        assert_eq!(env(&[("MAILER", "smtp")]).unwrap_err().var, "SMTP_HOST");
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

    const SMTP: [(&str, &str); 5] = [
        ("MAILER", "smtp"),
        ("SMTP_HOST", "smtp.example.com"),
        ("SMTP_USER", "mailer"),
        ("SMTP_PASSWORD", "re_unit_test_secret"),
        ("MAIL_FROM", "IdleCrafter <noreply@example.com>"),
    ];

    fn smtp(extra: &[(&'static str, &'static str)]) -> Result<SmtpConfig, ConfigError> {
        let vars: Vec<(&str, &str)> = SMTP.iter().chain(extra).copied().collect();
        match env(&vars)?.mailer {
            MailerKind::Smtp(c) => Ok(c),
            MailerKind::Log => panic!("expected smtp"),
        }
    }

    #[test]
    fn smtp_settings() {
        let c = smtp(&[]).unwrap();
        assert_eq!((c.port, c.tls), (465, SmtpTls::Implicit));
        assert_eq!(c.from.email.to_string(), "noreply@example.com");
        assert_eq!(c.from.name.as_deref(), Some("IdleCrafter"));
        assert_eq!(
            smtp(&[("SMTP_PORT", "2465")]).unwrap().tls,
            SmtpTls::Implicit
        );
        assert_eq!(
            smtp(&[("SMTP_PORT", "587")]).unwrap().tls,
            SmtpTls::StartTls
        );
        assert_eq!(
            smtp(&[("SMTP_PORT", "2587")]).unwrap().tls,
            SmtpTls::StartTls
        );
        assert_eq!(
            smtp(&[("SMTP_PORT", "465"), ("SMTP_TLS", "starttls")])
                .unwrap()
                .tls,
            SmtpTls::StartTls
        );
        let local = smtp(&[("SMTP_HOST", "localhost"), ("SMTP_TLS", "none")]).unwrap();
        assert_eq!(local.tls, SmtpTls::None);

        let dbg = format!("{:?}", env(&SMTP).unwrap());
        assert!(!dbg.contains("re_unit_test_secret"), "{dbg}");
    }

    #[test]
    fn apple_settings() {
        assert!(env(&[]).unwrap().apple.is_none());
        let all = [
            ("APPLE_CLIENT_ID", "com.example.app"),
            ("APPLE_TEAM_ID", "TEAM123456"),
            ("APPLE_KEY_ID", "KEY1234567"),
            ("APPLE_PRIVATE_KEY", "unit-test-apple-key"),
        ];
        let c = env(&all).unwrap();
        assert_eq!(c.apple.as_ref().unwrap().client_id, "com.example.app");
        let dbg = format!("{c:?}");
        assert!(!dbg.contains("unit-test-apple-key"), "{dbg}");
        for (i, (var, _)) in all.iter().enumerate() {
            let mut some = all;
            some[i].1 = "";
            assert_eq!(env(&some).unwrap_err().var, *var);
        }
    }

    #[test]
    fn smtp_fails_fast() {
        for var in ["SMTP_HOST", "SMTP_USER", "SMTP_PASSWORD", "MAIL_FROM"] {
            assert_eq!(smtp(&[(var, "")]).unwrap_err().var, var);
        }
        assert_eq!(smtp(&[("SMTP_PORT", "0")]).unwrap_err().var, "SMTP_PORT");
        assert_eq!(smtp(&[("SMTP_PORT", "x")]).unwrap_err().var, "SMTP_PORT");
        assert_eq!(smtp(&[("SMTP_TLS", "maybe")]).unwrap_err().var, "SMTP_TLS");
        assert_eq!(
            smtp(&[("SMTP_TLS", "none")]).unwrap_err().var,
            "SMTP_TLS",
            "plaintext only to localhost"
        );
        assert_eq!(
            smtp(&[("MAIL_FROM", "not an address")]).unwrap_err().var,
            "MAIL_FROM"
        );
    }
}
