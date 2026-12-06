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

pub const ASSET_BASE: &str = "http://localhost:8080/assets";

type Loaded = (
    Arc<content::Content>,
    String,
    Arc<domain::Rules>,
    Arc<crate::core::bundle::ContentBundle>,
);

fn content() -> Loaded {
    static C: OnceLock<Loaded> = OnceLock::new();
    C.get_or_init(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
        let (c, sources, v) = crate::startup::load_content(&dir).expect("content loads");
        let rules = Arc::new(c.rules().expect("rules"));
        let bundle = Arc::new(
            crate::core::bundle::ContentBundle::build(&c, &sources, &v, ASSET_BASE)
                .expect("bundle"),
        );
        (Arc::new(c), v, rules, bundle)
    })
    .clone()
}

/// The engine rules of the real content (for deriving test expectations).
pub fn rules() -> Arc<domain::Rules> {
    content().2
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
        public_per_ip_per_min: 1000,
        ..Limits::default()
    }
}

pub fn config(limits: Limits, trusted_proxies: &str) -> Config {
    let vars = [
        ("DATABASE_URL", "postgres://unused"),
        ("PUBLIC_BASE_URL", "http://localhost:8080"),
        ("IP_HASH_SECRET", "test-ip-hash-secret"),
        ("TRUSTED_PROXIES", trusted_proxies),
        ("ASSET_BASE_URL", ASSET_BASE),
        ("SERVE_ASSETS", "true"),
        // Shared CI runners are slow; tests check behaviour, not latency.
        ("REQUEST_TIMEOUT_SECS", "300"),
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
        let (content, content_version, rules, bundle) = content();
        let state = AppState::new(Parts {
            pool: pool.clone(),
            config,
            content,
            content_version,
            rules,
            bundle,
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
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        send(
            self.router.clone(),
            method,
            path.to_owned(),
            body,
            token.map(str::to_owned),
            ip.to_owned(),
            headers,
        )
        .await
    }

    /// Starts a request on its own task (for races between different users).
    pub fn spawn_call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        token: &str,
    ) -> tokio::task::JoinHandle<Resp> {
        tokio::spawn(send(
            self.router.clone(),
            method,
            path.to_owned(),
            body,
            Some(token.to_owned()),
            IP.to_owned(),
            Vec::new(),
        ))
    }

    /// Test-only: marks an account's email verified (the market needs it, D22).
    pub async fn verify(&self, user: uuid::Uuid) {
        sqlx::query("UPDATE users SET email_verified_at = now() WHERE id = $1")
            .bind(user)
            .execute(&self.pool)
            .await
            .expect("verify");
    }

    /// Fires `n` copies of a request at once (each on its own task) and returns all responses.
    pub async fn parallel(
        &self,
        n: usize,
        method: Method,
        path: &str,
        body: Option<Value>,
        token: &str,
        headers: &[(&str, &str)],
    ) -> Vec<Resp> {
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let tasks: Vec<_> = (0..n)
            .map(|_| {
                tokio::spawn(send(
                    self.router.clone(),
                    method.clone(),
                    path.to_owned(),
                    body.clone(),
                    Some(token.to_owned()),
                    IP.to_owned(),
                    headers.clone(),
                ))
            })
            .collect();
        let mut out = Vec::new();
        for t in tasks {
            out.push(t.await.expect("task"));
        }
        out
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

async fn send(
    router: Router,
    method: Method,
    path: String,
    body: Option<Value>,
    token: Option<String>,
    ip: String,
    headers: Vec<(String, String)>,
) -> Resp {
    let mut b = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    for (k, v) in &headers {
        b = b.header(k.as_str(), v.as_str());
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
    let res = router.oneshot(req).await.expect("infallible");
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

pub fn email(name: &str) -> String {
    format!("{name}@example.com")
}

// ---------- gameplay helpers ----------

pub fn key(s: &str) -> domain::ContentKey {
    domain::ContentKey::new(s).expect("content key")
}

impl Resp {
    pub fn user_id(&self) -> uuid::Uuid {
        self.body["user_id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .expect("user_id")
    }

    /// `state.inventory[item]`, 0 when absent.
    pub fn qty(&self, item: &str) -> u64 {
        self.body["state"]["inventory"][item].as_u64().unwrap_or(0)
    }

    pub fn gold(&self) -> i64 {
        self.body["state"]["gold"].as_i64().expect("gold")
    }

    /// Instance ids in the state with this content key.
    pub fn instances(&self, key: &str) -> Vec<u64> {
        self.body["state"]["instances"]
            .as_array()
            .map_or_else(Vec::new, |a| {
                a.iter()
                    .filter(|i| i["key"] == key)
                    .filter_map(|i| i["id"].as_u64())
                    .collect()
            })
    }

    pub fn instance(&self, id: u64) -> Value {
        self.body["state"]["instances"]
            .as_array()
            .and_then(|a| a.iter().find(|i| i["id"] == id).cloned())
            .unwrap_or(Value::Null)
    }
}

/// Smallest XP that reaches `level` in `category`.
pub fn xp_for(category: &str, level: u32) -> u64 {
    let rules = rules();
    let c = key(category);
    let mut hi = 1u64;
    while domain::progression::level(&rules, &c, hi) < level {
        hi = hi.checked_mul(2).expect("level reachable");
    }
    let mut lo = 0u64;
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if domain::progression::level(&rules, &c, mid) >= level {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

impl TestApp {
    /// Registers `name` and creates its player (via `GET /me/state`).
    pub async fn player(&self, name: &str) -> (String, uuid::Uuid) {
        let r = self.register(name).await;
        let token = r.token("access_token");
        self.get("/v1/me/state", &token)
            .await
            .assert(StatusCode::OK);
        (token, r.user_id())
    }

    /// Test-only: changes a stored player directly (grants items, XP, gold).
    pub async fn edit_player(&self, user: uuid::Uuid, f: impl FnOnce(&mut domain::PlayerState)) {
        let raw: Value = sqlx::query_scalar("SELECT state FROM players WHERE user_id = $1")
            .bind(user)
            .fetch_one(&self.pool)
            .await
            .expect("player exists");
        let mut s: domain::PlayerState = serde_json::from_value(raw).expect("state");
        f(&mut s);
        sqlx::query("UPDATE players SET state = $2, gold = $3, energy = $4 WHERE user_id = $1")
            .bind(user)
            .bind(serde_json::to_value(&s).expect("json"))
            .bind(s.gold.get())
            .bind(i64::from(s.energy))
            .execute(&self.pool)
            .await
            .expect("update");
    }

    pub async fn give(&self, user: uuid::Uuid, items: &[(&str, u64)]) {
        let items: Vec<(domain::ContentKey, u64)> =
            items.iter().map(|(k, q)| (key(k), *q)).collect();
        self.edit_player(user, |s| {
            for (k, q) in &items {
                s.add_item(k, *q).expect("add");
            }
        })
        .await;
    }

    pub async fn set_level(&self, user: uuid::Uuid, category: &str, level: u32) {
        let xp = xp_for(category, level);
        let c = key(category);
        self.edit_player(user, |s| {
            s.xp.insert(c, xp);
        })
        .await;
    }

    pub async fn state(&self, token: &str) -> Resp {
        let r = self.get("/v1/me/state", token).await;
        r.assert(StatusCode::OK);
        r
    }

    pub async fn send(&self, method: Method, path: &str, body: Option<Value>, token: &str) -> Resp {
        self.call(method, path, body, Some(token), IP, &[]).await
    }

    /// Crafts tier 1 of `key`, waits for it and returns the instance id.
    pub async fn craft_ready(&self, token: &str, user: uuid::Uuid, equipment: &str) -> u64 {
        let rules = rules();
        let def = &rules.equipment[&key(equipment)];
        let craft = def
            .tier(1)
            .and_then(|t| t.craft.clone())
            .expect("craftable");
        let items: Vec<(String, u64)> = craft
            .inputs
            .iter()
            .map(|(k, q)| (k.as_str().to_owned(), *q))
            .collect();
        let refs: Vec<(&str, u64)> = items.iter().map(|(k, q)| (k.as_str(), *q)).collect();
        self.give(user, &refs).await;
        if let Some(cat) = &def.category {
            let lvl = def.tier(1).map_or(0, |t| t.level_req);
            if lvl > 1 {
                self.set_level(user, cat.as_str(), lvl).await;
            }
        }
        if craft.gold.get() > 0 {
            let g = craft.gold;
            self.edit_player(user, |s| s.gold = s.gold.checked_add(g).expect("gold"))
                .await;
        }
        let r = self
            .post(
                "/v1/equipment/craft",
                json!({ "key": equipment, "tier": 1 }),
                Some(token),
            )
            .await;
        r.assert(StatusCode::OK);
        self.advance(i64::try_from(craft.seconds).expect("secs"));
        *r.instances(equipment).last().expect("new instance")
    }
}

/// Test-only: an active account inserted directly (no password hashing), for filling limits.
pub async fn insert_user(pool: &db::PgPool, name: &str) -> uuid::Uuid {
    let id = uuid::Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, created_at)
         VALUES ($1, $2, $3, 'x', now())",
    )
    .bind(id)
    .bind(name)
    .bind(format!("{name}@example.com"))
    .execute(pool)
    .await
    .expect("insert user");
    id
}
