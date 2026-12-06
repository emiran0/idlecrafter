//! Test harness: the real router over a per-test database, with a fake clock and a
//! capturing mailer.

use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::core::clock::FakeClock;
use crate::core::config::{Config, Limits};
use crate::core::mailer::CaptureMailer;
use crate::core::state::{AppState, Parts};

pub const PASSWORD: &str = "correct horse battery";
pub const IP: &str = "203.0.113.7";

fn content() -> (Arc<content::Content>, String) {
    static C: OnceLock<(Arc<content::Content>, String)> = OnceLock::new();
    C.get_or_init(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
        let (c, _, v) = crate::startup::load_content(&dir).expect("content loads");
        (Arc::new(c), v)
    })
    .clone()
}

fn hasher() -> Arc<auth::password::Hasher> {
    static H: OnceLock<Arc<auth::password::Hasher>> = OnceLock::new();
    H.get_or_init(|| Arc::new(auth::password::Hasher::new().expect("hasher")))
        .clone()
}

/// Limits high enough that only tests about throttling hit them.
pub fn relaxed() -> Limits {
    Limits {
        auth_per_ip_per_min: 1000,
        login_per_identifier_per_min: 1000,
        login_free_failures: 1000,
        signups_per_hour: 1000,
        refresh_per_ip_per_min: 1000,
        user_per_min: 1000,
        ..Limits::default()
    }
}

pub fn config(limits: Limits, trusted_proxies: &str) -> Config {
    let vars = [
        ("DATABASE_URL", "postgres://unused"),
        ("PUBLIC_BASE_URL", "http://localhost:8080"),
        ("ASSET_BASE_URL", "http://localhost:8080/assets"),
        ("IP_HASH_SECRET", "test-ip-hash-secret"),
        ("TRUSTED_PROXIES", trusted_proxies),
    ];
    let mut c = Config::from_lookup(|k| {
        vars.iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| (*v).to_owned())
    })
    .expect("test config");
    c.limits = limits;
    c
}

pub struct TestApp {
    pub router: Router,
    pub clock: Arc<FakeClock>,
    pub mailer: Arc<CaptureMailer>,
    pub pool: db::PgPool,
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Resp {
    pub fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or("")
    }

    pub fn token(&self, which: &str) -> String {
        self.body[which].as_str().expect(which).to_owned()
    }

    #[track_caller]
    pub fn assert(&self, status: StatusCode) -> &Self {
        assert_eq!(self.status, status, "{}", self.body);
        self
    }

    #[track_caller]
    pub fn assert_problem(&self, status: StatusCode, code: &str) -> &Self {
        self.assert(status);
        assert_eq!(self.code(), code, "{}", self.body);
        assert_eq!(
            self.headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        self
    }
}

impl TestApp {
    pub fn new(pool: db::PgPool) -> Self {
        Self::with(pool, config(relaxed(), ""))
    }

    pub fn with(pool: db::PgPool, config: Config) -> Self {
        let clock = Arc::new(FakeClock::new(
            time::macros::datetime!(2027-01-01 12:00 UTC),
        ));
        let mailer = Arc::new(CaptureMailer::default());
        let (content, content_version) = content();
        let state = AppState::new(Parts {
            pool: pool.clone(),
            config,
            content,
            content_version,
            clock: clock.clone(),
            mailer: mailer.clone(),
            hasher: hasher(),
        });
        Self {
            router: crate::router(state),
            clock,
            mailer,
            pool,
        }
    }

    pub async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
        ip: &str,
        headers: &[(&str, &str)],
    ) -> Resp {
        let mut b = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let body = match body {
            Some(v) => {
                b = b.header(header::CONTENT_TYPE, "application/json");
                Body::from(v.to_string())
            }
            None => Body::empty(),
        };
        let mut req = b.body(body).expect("request");
        let peer: SocketAddr = format!("{ip}:40000").parse().expect("ip");
        req.extensions_mut().insert(ConnectInfo(peer));
        let res = self.router.clone().oneshot(req).await.expect("infallible");
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .expect("body");
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        Resp {
            status,
            headers,
            body,
        }
    }

    pub async fn post(&self, path: &str, body: Value, token: Option<&str>) -> Resp {
        self.call(Method::POST, path, Some(body), token, IP, &[])
            .await
    }

    pub async fn post_empty(&self, path: &str, token: &str) -> Resp {
        self.call(Method::POST, path, None, Some(token), IP, &[])
            .await
    }

    pub async fn get(&self, path: &str, token: &str) -> Resp {
        self.call(Method::GET, path, None, Some(token), IP, &[])
            .await
    }

    pub async fn register(&self, name: &str) -> Resp {
        let r = self
            .post(
                "/v1/auth/register",
                json!({ "username": name, "email": email(name), "password": PASSWORD }),
                None,
            )
            .await;
        r.assert(StatusCode::CREATED);
        r
    }

    pub async fn login(&self, identifier: &str, password: &str) -> Resp {
        self.post(
            "/v1/auth/login",
            json!({ "identifier": identifier, "password": password }),
            None,
        )
        .await
    }

    pub fn advance(&self, secs: i64) {
        self.clock.advance(time::Duration::seconds(secs));
    }
}

pub fn email(name: &str) -> String {
    format!("{name}@example.com")
}
