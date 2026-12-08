//! `api-load`: open-loop HTTP load against a running API (BACKEND §8, Phase 11).
//!
//! **Dev and staging only.** It writes straight to the database named by `DATABASE_URL`.
//!
//! - `run`: seeds N verified throwaway users with a session each (`apiload_<run>_<i>`), warms
//!   their players up, then sends `--rps` requests per second for `--seconds` over a weighted
//!   mix of reads and gameplay writes (fights, production toggles, sells, quests, market,
//!   leaderboard, chat history, content with `If-None-Match`). Requests start on a fixed
//!   schedule whatever the server does, and latency counts from the scheduled start, so a
//!   slow server can't hide behind fewer requests. Prints percentiles per endpoint and exits
//!   1 if the gameplay p95 reaches `--p95-ms`. Deletes its users at the end.
//! - `seed-dataset`: adds a production-sized background (players on the leaderboard, market
//!   listings and trades, chat, sessions, audit rows) under the `apiload_bg_` prefix, for
//!   index work (`EXPLAIN ANALYZE`) and for `run` to go against.
//! - `cleanup`: removes everything both commands created.
//!
//! ```bash
//! cargo run --release -p api-load -- seed-dataset --players 10000
//! cargo run --release -p api-load -- run --url http://127.0.0.1:8080 --users 500 --rps 200 --seconds 60
//! cargo run --release -p api-load -- cleanup
//! ```

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::Mutex;

type Http = Client<HttpConnector, Full<Bytes>>;

/// Users made by `run` and the background of `seed-dataset`.
const RUN_PREFIX: &str = "apiload_";
const BG_PREFIX: &str = "apiload_bg_";

struct Args {
    command: String,
    url: String,
    users: usize,
    rps: u64,
    seconds: u64,
    p95_ms: u64,
    players: i64,
}

fn args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let command = it
        .next()
        .ok_or("usage: api-load run|seed-dataset|cleanup [flags]")?;
    let mut a = Args {
        command,
        url: "http://127.0.0.1:8080".into(),
        users: 500,
        rps: 200,
        seconds: 60,
        p95_ms: 100,
        players: 10_000,
    };
    while let Some(flag) = it.next() {
        let v = it.next().ok_or(format!("{flag} needs a value"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|e| format!("{flag}: {e}"));
        match flag.as_str() {
            "--url" => v.trim_end_matches('/').clone_into(&mut a.url),
            "--users" => a.users = usize::try_from(num(&v)?).map_err(|e| e.to_string())?,
            "--rps" => a.rps = num(&v)?,
            "--seconds" => a.seconds = num(&v)?,
            "--p95-ms" => a.p95_ms = num(&v)?,
            "--players" => a.players = i64::try_from(num(&v)?).map_err(|e| e.to_string())?,
            other => return Err(format!("unknown flag {other}")),
        }
    }
    if a.users == 0 || a.rps == 0 || a.seconds == 0 {
        return Err("--users, --rps and --seconds must be at least 1".into());
    }
    Ok(a)
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::from(1),
        Err(e) => {
            eprintln!("api-load: {e}");
            std::process::ExitCode::from(2)
        }
    }
}

async fn run() -> Result<bool, String> {
    let args = args()?;
    let db_url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set")?;
    let pool = PgPool::connect(&db_url).await.map_err(|e| e.to_string())?;
    match args.command.as_str() {
        "seed-dataset" => {
            seed_dataset(&pool, args.players)
                .await
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
        "cleanup" => {
            cleanup(&pool, RUN_PREFIX)
                .await
                .map_err(|e| e.to_string())?;
            println!("removed every {RUN_PREFIX}* user and their rows");
            Ok(true)
        }
        "run" => {
            let run_id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
            let prefix = format!("{RUN_PREFIX}{run_id}_");
            let tokens = seed_users(&pool, &prefix, args.users)
                .await
                .map_err(|e| format!("seeding: {e}"))?;
            let result = drive(&args, tokens).await;
            cleanup(&pool, &prefix)
                .await
                .map_err(|e| format!("cleanup: {e}"))?;
            result
        }
        other => Err(format!(
            "unknown command {other}: run, seed-dataset or cleanup"
        )),
    }
}

/// Deletes users starting with `prefix` (exact prefix: `_` is not a wildcard) and the audit
/// rows `seed-dataset` wrote.
async fn cleanup(pool: &PgPool, prefix: &str) -> Result<(), sqlx::Error> {
    // Only rows this tool made: a real account could have the same prefix, but never the
    // placeholder password hash `x` (real ones are Argon2 PHC strings).
    sqlx::query("DELETE FROM users WHERE starts_with(username::text, $1) AND password_hash = 'x'")
        .bind(prefix)
        .execute(pool)
        .await?;
    if prefix == RUN_PREFIX {
        sqlx::query("DELETE FROM audit_log WHERE action = 'load.background'")
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Verified users with one live session each. The access token is `a<session id>` (only its
/// SHA-256 is stored, like real tokens).
async fn seed_users(pool: &PgPool, prefix: &str, n: usize) -> Result<Vec<String>, sqlx::Error> {
    let names: Vec<String> = (0..n).map(|i| format!("{prefix}{i}")).collect();
    let sids: Vec<uuid::Uuid> = (0..n).map(|_| uuid::Uuid::new_v4()).collect();
    sqlx::query(
        "WITH u AS (
             INSERT INTO users (id, username, email, password_hash, created_at, email_verified_at)
             SELECT gen_random_uuid(), name, name || '@load.invalid', 'x', now(), now()
             FROM unnest($1::text[]) AS t(name)
             RETURNING id, username)
         INSERT INTO sessions (id, user_id, family_id, access_hash, access_expires_at,
                               refresh_hash, refresh_expires_at, created_at)
         SELECT t.sid, u.id, t.sid, sha256(convert_to('a' || t.sid::text, 'UTF8')),
                now() + interval '1 hour', sha256(convert_to('r' || t.sid::text, 'UTF8')),
                now() + interval '1 day', now()
         FROM u JOIN unnest($1::text[], $2::uuid[]) AS t(name, sid) ON t.name = u.username::text",
    )
    .bind(&names)
    .bind(&sids)
    .execute(pool)
    .await?;
    Ok(sids.iter().map(|s| format!("a{s}")).collect())
}

/// A production-sized background: `players` ranked users, 5 listings, 20 trades and 10 chat
/// messages per 1 000 … scaled from `players`, plus sessions and audit rows. Idempotent per
/// prefix: run `cleanup` first to re-seed.
async fn seed_dataset(pool: &PgPool, players: i64) -> Result<(), sqlx::Error> {
    let started = Instant::now();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, created_at, email_verified_at)
         SELECT gen_random_uuid(), $1 || g, $1 || g || '@load.invalid', 'x',
                now() - (g % 365) * interval '1 day', now()
         FROM generate_series(1, $2) g",
    )
    .bind(BG_PREFIX)
    .bind(players)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "CREATE TEMP TABLE bg ON COMMIT DROP AS
         SELECT id, row_number() OVER (ORDER BY id) AS n FROM users
         WHERE starts_with(username::text, $1)",
    )
    .bind(BG_PREFIX)
    .execute(&mut *tx)
    .await?;
    for q in [
        // Leaderboard: levels clustered low with ties, like a real population.
        "INSERT INTO player_rank (user_id, total_level, total_xp, reached_at)
         SELECT id, 5 + (n * 7919 % 120), (n * 104729 % 500000), now() - (n % 1000) * interval '1 minute'
         FROM bg",
        // Two live sessions and three dead ones per player.
        "INSERT INTO sessions (id, user_id, family_id, access_hash, access_expires_at, refresh_hash,
                               refresh_expires_at, created_at, revoked_at)
         SELECT sid, id, sid, sha256(convert_to('ba' || sid::text, 'UTF8')), now() + interval '1 hour',
                sha256(convert_to('br' || sid::text, 'UTF8')), now() + interval '20 days',
                now() - interval '1 day', CASE WHEN k > 2 THEN now() END
         FROM (SELECT gen_random_uuid() AS sid, id, k FROM bg, generate_series(1, 5) k) s",
        // Market: 5 listings per player (most sold out or expired), over 12 items.
        "INSERT INTO market_listings (id, seller_id, item_key, qty_total, qty_remaining, unit_price,
                                      status, created_at, expires_at, closed_at)
         SELECT gen_random_uuid(), id, 'mining.item_' || ((n + k) % 12), 10,
                CASE WHEN k = 1 THEN 10 ELSE 0 END, 1 + (n * k * 31 % 500),
                CASE WHEN k = 1 THEN 'active' WHEN k = 2 THEN 'expired' ELSE 'sold_out' END,
                now() - (n % 72) * interval '1 hour', now() + interval '2 days',
                CASE WHEN k > 1 THEN now() END
         FROM bg, generate_series(1, 5) k",
        // 4 trades per sold listing, spread over 90 days, paid out.
        "INSERT INTO market_trades (id, listing_id, buyer_id, seller_id, item_key, qty, unit_price,
                                    fee, proceeds, created_at, paid_out_at)
         SELECT gen_random_uuid(), l.id, b.id, l.seller_id, l.item_key, 2, l.unit_price,
                (2 * l.unit_price) / 20, 2 * l.unit_price - (2 * l.unit_price) / 20,
                now() - (k * 7 + (b.n % 90)) % 90 * interval '1 day', now()
         FROM market_listings l
         JOIN bg s ON s.id = l.seller_id
         CROSS JOIN generate_series(1, 4) k
         JOIN bg b ON b.n = 1 + (s.n + k * 97) % (SELECT count(*) FROM bg)
         WHERE l.status = 'sold_out'",
        // Chat: 10 messages per player over 30 days.
        "INSERT INTO chat_messages (user_id, body, created_at)
         SELECT id, 'background message ' || k, now() - (n * k % 43200) * interval '1 minute'
         FROM bg, generate_series(1, 10) k",
        // A few personal mutes.
        "INSERT INTO chat_mutes (user_id, muted_user_id, created_at)
         SELECT a.id, b.id, now() FROM bg a JOIN bg b ON b.n = a.n + 1 WHERE a.n % 10 = 0",
        // Audit trail: 50 rows per player.
        "INSERT INTO audit_log (user_id, action, request_id, payload, created_at)
         SELECT id, 'load.background', NULL, '{}'::jsonb, now() - (n * k % 43200) * interval '1 minute'
         FROM bg, generate_series(1, 50) k",
    ] {
        sqlx::query(q).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    sqlx::query("ANALYZE").execute(pool).await?;
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT 'users', count(*) FROM users UNION ALL
         SELECT 'sessions', count(*) FROM sessions UNION ALL
         SELECT 'player_rank', count(*) FROM player_rank UNION ALL
         SELECT 'market_listings', count(*) FROM market_listings UNION ALL
         SELECT 'market_trades', count(*) FROM market_trades UNION ALL
         SELECT 'chat_messages', count(*) FROM chat_messages UNION ALL
         SELECT 'audit_log', count(*) FROM audit_log",
    )
    .fetch_all(pool)
    .await?;
    let counts: BTreeMap<String, i64> = counts.into_iter().collect();
    println!(
        "{:#}",
        json!({ "seconds": started.elapsed().as_secs(), "rows": counts })
    );
    Ok(())
}

/// One request of the mix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Op {
    State,
    Me,
    Quests,
    Achievements,
    Biomes,
    Fight,
    Toggle,
    Sell,
    MarketMe,
    MarketBrowse,
    Leaderboard,
    LeaderboardMe,
    ChatHistory,
    Content,
}

impl Op {
    /// Weights out of 100.
    const MIX: [(Op, u32); 14] = [
        (Op::State, 24),
        (Op::Me, 4),
        (Op::Quests, 7),
        (Op::Achievements, 4),
        (Op::Biomes, 4),
        (Op::Fight, 12),
        (Op::Toggle, 10),
        (Op::Sell, 6),
        (Op::MarketMe, 4),
        (Op::MarketBrowse, 6),
        (Op::Leaderboard, 6),
        (Op::LeaderboardMe, 3),
        (Op::ChatHistory, 7),
        (Op::Content, 3),
    ];

    fn name(self) -> &'static str {
        match self {
            Op::State => "GET /me/state",
            Op::Me => "GET /me",
            Op::Quests => "GET /quests",
            Op::Achievements => "GET /achievements",
            Op::Biomes => "GET /combat/biomes",
            Op::Fight => "POST /combat/fights",
            Op::Toggle => "PATCH /equipment/{id}",
            Op::Sell => "POST /inventory/sell",
            Op::MarketMe => "GET /market/me",
            Op::MarketBrowse => "GET /market/listings",
            Op::Leaderboard => "GET /leaderboard",
            Op::LeaderboardMe => "GET /leaderboard/me",
            Op::ChatHistory => "GET /chat/history",
            Op::Content => "GET /content",
        }
    }

    /// Gameplay endpoints: they lock, settle and persist a player (the BACKEND §8 target).
    fn gameplay(self) -> bool {
        matches!(
            self,
            Op::State
                | Op::Quests
                | Op::Achievements
                | Op::Biomes
                | Op::Fight
                | Op::Toggle
                | Op::Sell
                | Op::MarketMe
        )
    }

    fn pick(roll: u32) -> Op {
        let mut acc = 0;
        for (op, w) in Self::MIX {
            acc += w;
            if roll % 100 < acc {
                return op;
            }
        }
        Op::State
    }
}

/// What a user can act on, read once from their state.
#[derive(Clone)]
struct User {
    token: String,
    instance: Option<u64>,
    sell_item: Option<String>,
}

struct Shared {
    url: String,
    http: Http,
    users: Vec<User>,
    biome: String,
    difficulty: String,
    etag: String,
    samples: Mutex<BTreeMap<Op, Vec<u64>>>,
    statuses: Mutex<BTreeMap<(Op, u16), u64>>,
    failures: AtomicU64,
}

async fn send(
    http: &Http,
    url: &str,
    method: Method,
    path: &str,
    token: &str,
    body: Option<&Value>,
    extra: Option<(&str, &str)>,
) -> Result<(StatusCode, Bytes), String> {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("{url}/v1{path}"))
        .header("authorization", format!("Bearer {token}"));
    if let Some((k, v)) = extra {
        req = req.header(k, v);
    }
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Full::new(Bytes::from(b.to_string()))
        }
        None => Full::new(Bytes::new()),
    };
    let resp = http
        .request(req.body(body).map_err(|e| e.to_string())?)
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    Ok((status, bytes))
}

/// Creates every player (`GET /me/state`) and reads what each can act on, 50 at a time.
async fn warm_up(http: &Http, url: &str, tokens: Vec<String>) -> Result<Vec<User>, String> {
    let mut users = Vec::with_capacity(tokens.len());
    for chunk in tokens.chunks(50) {
        let tasks: Vec<_> = chunk
            .iter()
            .map(|t| tokio::spawn(warm_one(http.clone(), url.to_owned(), t.clone())))
            .collect();
        for t in tasks {
            users.push(t.await.map_err(|e| e.to_string())??);
        }
    }
    Ok(users)
}

async fn warm_one(http: Http, url: String, token: String) -> Result<User, String> {
    let (status, body) = send(&http, &url, Method::GET, "/me/state", &token, None, None).await?;
    if status != StatusCode::OK {
        return Err(format!("warm-up: {status}"));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let state = &v["state"];
    let instance = state["instances"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|i| i["id"].as_u64());
    let sell_item = state["inventory"]
        .as_object()
        .and_then(|o| o.keys().next().cloned());
    Ok(User {
        token,
        instance,
        sell_item,
    })
}

async fn drive(args: &Args, tokens: Vec<String>) -> Result<bool, String> {
    let mut connector = HttpConnector::new();
    connector.set_nodelay(true);
    let http: Http = Client::builder(TokioExecutor::new())
        .pool_max_idle_per_host(512)
        .build(connector);
    let probe = tokens.first().ok_or("no users")?.clone();
    let (_, body) = send(
        &http,
        &args.url,
        Method::GET,
        "/combat/biomes",
        &probe,
        None,
        None,
    )
    .await?;
    let biomes: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    // A new player's first open fight (biome and difficulty unlocked).
    let (biome, difficulty) = biomes["biomes"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|b| {
            let d = b["difficulties"]
                .as_array()?
                .iter()
                .find(|d| d["unlocked"] == true)?;
            Some((b["key"].as_str()?.to_owned(), d["key"].as_str()?.to_owned()))
        })
        .ok_or("no unlocked fight in /combat/biomes")?;
    let content = http
        .request(
            Request::get(format!("{}/v1/content", args.url))
                .header("authorization", format!("Bearer {probe}"))
                .body(Full::new(Bytes::new()))
                .map_err(|e| e.to_string())?,
        )
        .await
        .map_err(|e| e.to_string())?;
    let etag = content
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let warm = Instant::now();
    let users = warm_up(&http, &args.url, tokens).await?;
    eprintln!(
        "warmed up {} players in {} ms; {} req/s for {} s…",
        users.len(),
        warm.elapsed().as_millis(),
        args.rps,
        args.seconds
    );

    let shared = Arc::new(Shared {
        url: args.url.clone(),
        http,
        users,
        biome,
        difficulty,
        etag,
        samples: Mutex::new(BTreeMap::new()),
        statuses: Mutex::new(BTreeMap::new()),
        failures: AtomicU64::new(0),
    });
    let total = args.rps * args.seconds;
    let gap = Duration::from_secs_f64(1.0 / f64::from(u32::try_from(args.rps).unwrap_or(u32::MAX)));
    let start = tokio::time::Instant::now();
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15 ^ u64::from(std::process::id()));
    let mut tasks = Vec::with_capacity(usize::try_from(total).unwrap_or(0));
    for i in 0..total {
        let at = start + gap * u32::try_from(i).unwrap_or(u32::MAX);
        let op = Op::pick(u32::try_from(rng.next() % 100).unwrap_or(0));
        let user = usize::try_from(rng.next()).unwrap_or(0) % shared.users.len();
        let flip = rng.next().is_multiple_of(2);
        let s = Arc::clone(&shared);
        tokio::time::sleep_until(at).await;
        tasks.push(tokio::spawn(async move {
            one(&s, op, user, flip, at.into_std()).await;
        }));
    }
    for t in tasks {
        let _ = t.await;
    }
    let wall = start.elapsed().as_secs_f64();
    report(&shared, args, total, wall).await
}

/// Method, path, body and extra header of one request.
fn request_for(
    s: &Shared,
    op: Op,
    u: &User,
    flip: bool,
) -> (
    Method,
    String,
    Option<Value>,
    Option<(&'static str, String)>,
) {
    let get = |p: &str| (Method::GET, p.to_owned(), None, None);
    match op {
        Op::State => get("/me/state"),
        Op::Me => get("/me"),
        Op::Quests => get("/quests"),
        Op::Achievements => get("/achievements"),
        Op::Biomes => get("/combat/biomes"),
        Op::MarketMe => get("/market/me"),
        Op::MarketBrowse => get("/market/listings?limit=50"),
        Op::Leaderboard if flip => get("/leaderboard"),
        Op::Leaderboard => get("/leaderboard?limit=100"),
        Op::LeaderboardMe => get("/leaderboard/me"),
        Op::ChatHistory => get("/chat/history"),
        Op::Content => (
            Method::GET,
            "/content".to_owned(),
            None,
            Some(("if-none-match", s.etag.clone())),
        ),
        Op::Fight => (
            Method::POST,
            "/combat/fights".to_owned(),
            Some(json!({ "biome": s.biome, "difficulty": s.difficulty })),
            None,
        ),
        Op::Toggle => (
            Method::PATCH,
            format!("/equipment/{}", u.instance.unwrap_or(1)),
            Some(json!({ "enabled": flip })),
            None,
        ),
        Op::Sell => (
            Method::POST,
            "/inventory/sell".to_owned(),
            Some(json!({ "item": u.sell_item.as_deref().unwrap_or("mining.stone"), "qty": 1 })),
            None,
        ),
    }
}

async fn one(shared: &Shared, op: Op, user: usize, flip: bool, scheduled: Instant) {
    let player = &shared.users[user];
    let (method, path, body, header) = request_for(shared, op, player, flip);
    let header = header.as_ref().map(|(k, v)| (*k, v.as_str()));
    let result = send(
        &shared.http,
        &shared.url,
        method,
        &path,
        &player.token,
        body.as_ref(),
        header,
    )
    .await;
    let us = u64::try_from(scheduled.elapsed().as_micros()).unwrap_or(u64::MAX);
    match result {
        Ok((status, _)) => {
            shared.samples.lock().await.entry(op).or_default().push(us);
            *shared
                .statuses
                .lock()
                .await
                .entry((op, status.as_u16()))
                .or_default() += 1;
        }
        Err(e) => {
            if shared.failures.fetch_add(1, Ordering::Relaxed) < 5 {
                eprintln!("request failed: {e}");
            }
        }
    }
}

fn pct(sorted: &[u64], p: usize) -> f64 {
    let v = sorted
        .get(sorted.len().saturating_sub(1) * p / 100)
        .copied()
        .unwrap_or(0);
    // Microseconds → milliseconds with one decimal.
    #[allow(clippy::cast_precision_loss)]
    let ms = v as f64 / 1000.0;
    (ms * 10.0).round() / 10.0
}

async fn report(s: &Shared, args: &Args, total: u64, wall: f64) -> Result<bool, String> {
    let samples = s.samples.lock().await;
    let statuses = s.statuses.lock().await;
    let mut endpoints = serde_json::Map::new();
    let mut gameplay = Vec::new();
    let mut all = Vec::new();
    for (op, v) in samples.iter() {
        let mut v = v.clone();
        v.sort_unstable();
        let codes: BTreeMap<String, u64> = statuses
            .iter()
            .filter(|((o, _), _)| o == op)
            .map(|((_, c), n)| (c.to_string(), *n))
            .collect();
        endpoints.insert(
            op.name().to_owned(),
            json!({
                "count": v.len(),
                "status": codes,
                "ms": { "p50": pct(&v, 50), "p95": pct(&v, 95), "p99": pct(&v, 99), "max": pct(&v, 100) },
            }),
        );
        if op.gameplay() {
            gameplay.extend_from_slice(&v);
        }
        all.extend_from_slice(&v);
    }
    gameplay.sort_unstable();
    all.sort_unstable();
    let server_errors: u64 = statuses
        .iter()
        .filter(|((_, c), _)| *c >= 500)
        .map(|(_, n)| n)
        .sum();
    let failures = s.failures.load(Ordering::Relaxed);
    let gameplay_p95 = pct(&gameplay, 95);
    #[allow(clippy::cast_precision_loss)]
    let achieved = all.len() as f64 / wall;
    #[allow(clippy::cast_precision_loss)]
    let ok = gameplay_p95 < args.p95_ms as f64 && server_errors == 0 && failures == 0;
    println!(
        "{:#}",
        json!({
            "users": s.users.len(),
            "target_rps": args.rps,
            "achieved_rps": (achieved * 10.0).round() / 10.0,
            "requests": total,
            "completed": all.len(),
            "transport_failures": failures,
            "server_errors": server_errors,
            "all_ms": { "p50": pct(&all, 50), "p95": pct(&all, 95), "p99": pct(&all, 99), "max": pct(&all, 100) },
            "gameplay_ms": { "p50": pct(&gameplay, 50), "p95": gameplay_p95, "p99": pct(&gameplay, 99), "max": pct(&gameplay, 100) },
            "target_gameplay_p95_ms": args.p95_ms,
            "pass": ok,
            "endpoints": endpoints,
        })
    );
    Ok(ok)
}

/// Request mix randomness: reproducible enough, no dependency.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}
