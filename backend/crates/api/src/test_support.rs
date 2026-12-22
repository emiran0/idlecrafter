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

use crate::core::apple::Apple;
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
    pub state: AppState,
    pub clock: Arc<FakeClock>,
    pub mailer: Arc<CaptureMailer>,
    pub apple: Arc<apple::FakeApple>,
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
        let apple = Arc::new(apple::FakeApple::default());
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
            apple: Apple::new(Some(apple::client_key()), apple.clone()),
            hasher: hasher(),
        });
        Self {
            router: crate::router(state.clone()),
            state,
            clock,
            mailer,
            apple,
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

/// Apple's side of Sign in with Apple: its signing key, `/auth/keys` and token revocation.
pub mod apple {
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};

    use auth::apple::{ClientKey, ISSUER};
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use ring::rand::SystemRandom;
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, RSA_PKCS1_SHA256, RsaKeyPair,
        RsaPublicKeyComponents,
    };
    use serde_json::{Value, json};
    use sha2::{Digest as _, Sha256};

    use crate::core::apple::{AppleHttp, Reply};

    pub const APP_ID: &str = "com.example.idlecrafter";

    #[derive(Default)]
    pub struct FakeApple {
        /// Every request fails.
        pub down: AtomicBool,
        /// Every request hangs.
        pub hang: AtomicBool,
        /// Paths asked for, with their form.
        pub calls: Mutex<Vec<(&'static str, String)>>,
    }

    impl FakeApple {
        pub fn paths(&self) -> Vec<&'static str> {
            let calls = self.calls.lock().expect("calls");
            calls.iter().map(|(p, _)| *p).collect()
        }
    }

    impl AppleHttp for FakeApple {
        fn send(&self, path: &'static str, form: Option<String>) -> Reply<'_> {
            self.calls
                .lock()
                .expect("calls")
                .push((path, form.unwrap_or_default()));
            let reply = if self.down.load(Ordering::Relaxed) {
                Err("connection refused".to_owned())
            } else {
                Ok((200, answer(path).to_string().into_bytes()))
            };
            let hang = self.hang.load(Ordering::Relaxed);
            Box::pin(async move {
                if hang {
                    std::future::pending::<()>().await;
                }
                reply
            })
        }
    }

    fn answer(path: &str) -> Value {
        match path {
            "/auth/keys" => {
                let public = RsaPublicKeyComponents::<Vec<u8>>::from(rsa().public());
                json!({ "keys": [{
                    "kty": "RSA", "kid": "k1",
                    "n": URL_SAFE_NO_PAD.encode(public.n), "e": URL_SAFE_NO_PAD.encode(public.e),
                }]})
            }
            "/auth/token" => json!({ "refresh_token": "apple-refresh" }),
            _ => json!({}),
        }
    }

    fn rsa() -> RsaKeyPair {
        RsaKeyPair::from_pkcs8(include_bytes!("../../auth/testdata/apple_test_rsa.der"))
            .expect("test key")
    }

    pub fn client_key() -> Arc<ClientKey> {
        static K: OnceLock<Arc<ClientKey>> = OnceLock::new();
        K.get_or_init(|| {
            let rng = SystemRandom::new();
            let der = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                .expect("generate");
            let key = ClientKey::new(&STANDARD.encode(der), APP_ID, "TEAM", "KID");
            Arc::new(key.expect("client key"))
        })
        .clone()
    }

    /// One tap on the Apple button: a fresh nonce and the token Apple answers with. `change`
    /// edits the claims.
    pub fn tap(
        app: &super::TestApp,
        subject: &str,
        email: &str,
        change: impl FnOnce(&mut Value),
    ) -> Value {
        let nonce = uuid::Uuid::now_v7().simple().to_string();
        let hash = Sha256::digest(&nonce)
            .iter()
            .fold(String::new(), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            });
        let now = app.state.now_secs();
        let mut claims = json!({
            "iss": ISSUER, "aud": APP_ID, "sub": subject, "iat": now, "exp": now + 86_400,
            "nonce": hash, "email": email, "email_verified": true,
        });
        change(&mut claims);
        let signed = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","kid":"k1"}"#),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );
        let key = rsa();
        let mut sig = vec![0; key.public().modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            signed.as_bytes(),
            &mut sig,
        )
        .expect("sign");
        json!({
            "identity_token": format!("{signed}.{}", URL_SAFE_NO_PAD.encode(sig)),
            "nonce": nonce,
        })
    }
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

// ---------- realtime helpers ----------

pub use ws_client::Ws;

impl TestApp {
    /// Serves the real router on a loopback port with the outbox dispatcher running.
    pub async fn serve(&self) -> SocketAddr {
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        tokio::spawn(crate::core::realtime::dispatch::run_with(
            self.state.clone(),
            Some(ready_tx),
        ));
        ready_rx.await.expect("dispatcher listening");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let app = self
            .router
            .clone()
            .into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await });
        addr
    }

    pub async fn ticket(&self, token: &str) -> String {
        let r = self.post_empty("/v1/ws/ticket", token).await;
        r.assert(StatusCode::OK);
        r.token("ticket")
    }

    /// A ticket and a socket for `token`'s user.
    pub async fn ws(&self, addr: SocketAddr, token: &str) -> Ws {
        let t = self.ticket(token).await;
        Ws::connect(addr, &t).await.expect("websocket opens")
    }
}

mod ws_client {
    use std::net::SocketAddr;
    use std::time::Duration;

    use futures_util::{SinkExt as _, StreamExt as _};
    use serde_json::{Value, json};
    use tokio::net::TcpStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

    /// Long enough for slow CI runners; only failing tests wait this long.
    const WAIT: Duration = Duration::from_secs(10);

    pub struct Ws {
        stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
        /// Answer server `ping` frames automatically.
        pub auto_pong: bool,
    }

    impl Ws {
        /// Opens `/v1/ws`; an HTTP refusal comes back as its status.
        pub async fn connect(addr: SocketAddr, ticket: &str) -> Result<Self, u16> {
            let url = format!("ws://{addr}/v1/ws?ticket={ticket}");
            match tokio_tungstenite::connect_async(url).await {
                Ok((stream, _)) => Ok(Self {
                    stream,
                    auto_pong: true,
                }),
                Err(tokio_tungstenite::tungstenite::Error::Http(r)) => Err(r.status().as_u16()),
                Err(e) => panic!("websocket connect: {e}"),
            }
        }

        pub async fn send_raw(&mut self, text: &str) {
            self.stream
                .send(Message::text(text))
                .await
                .expect("ws send");
        }

        pub async fn chat(&mut self, text: &str, r#ref: &str) {
            let v = json!({ "type": "chat.send", "data": { "text": text }, "ref": r#ref });
            self.send_raw(&v.to_string()).await;
        }

        /// The next frame other than `ping` (answered when `auto_pong`), or `None` on close.
        pub async fn next(&mut self) -> Option<Value> {
            self.next_within(WAIT).await.expect("a frame in time")
        }

        /// `Err(())` on timeout.
        pub async fn next_within(&mut self, wait: Duration) -> Result<Option<Value>, ()> {
            let deadline = tokio::time::Instant::now() + wait;
            loop {
                let msg = tokio::time::timeout_at(deadline, self.stream.next())
                    .await
                    .map_err(|_| ())?;
                match msg {
                    None | Some(Err(_) | Ok(Message::Close(_))) => return Ok(None),
                    Some(Ok(Message::Text(t))) => {
                        let v: Value = serde_json::from_str(&t).expect("json frame");
                        if v["type"] == "ping" {
                            if self.auto_pong {
                                self.send_raw(r#"{"type":"pong"}"#).await;
                            }
                            continue;
                        }
                        return Ok(Some(v));
                    }
                    Some(Ok(_)) => {}
                }
            }
        }

        /// The next frame, which must have this type.
        pub async fn expect(&mut self, kind: &str) -> Value {
            let v = self
                .next()
                .await
                .unwrap_or_else(|| panic!("closed while waiting for {kind}"));
            assert_eq!(v["type"], kind, "{v}");
            v
        }

        /// Reads until the server closes; returns the close frame.
        pub async fn closed(&mut self) -> Option<CloseFrame> {
            let deadline = tokio::time::Instant::now() + WAIT;
            loop {
                let msg = tokio::time::timeout_at(deadline, self.stream.next())
                    .await
                    .expect("socket closes in time");
                match msg {
                    None | Some(Err(_)) => return None,
                    Some(Ok(Message::Close(f))) => return f,
                    Some(Ok(Message::Text(t))) => {
                        if self.auto_pong && t.contains(r#""type":"ping""#) {
                            let _ = self.stream.send(Message::text(r#"{"type":"pong"}"#)).await;
                        }
                    }
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}
