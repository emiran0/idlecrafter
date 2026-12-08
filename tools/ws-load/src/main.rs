//! `ws-load`: opens N `WebSocket`s against a running API and measures global chat fan-out.
//!
//! **Dev and staging only.** It writes straight to the database named by `DATABASE_URL`: N
//! throwaway users (`wsload_<run>_<i>`), a session each and a ticket each, and deletes them at
//! the end. One of them is verified and chats at the rate limit; every socket answers pings.
//!
//! ```bash
//! ulimit -n 8192
//! cargo run --release -p ws-load -- --clients 1000 --seconds 60 --url ws://127.0.0.1:8080
//! ```
//! Measure the server's memory alongside (`ps -o rss= -p <api pid>`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;

struct Args {
    url: String,
    clients: usize,
    seconds: u64,
    /// Seconds between chat messages (the default limit is 5 per 10 s).
    every: f64,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        url: "ws://127.0.0.1:8080".into(),
        clients: 1000,
        seconds: 60,
        every: 2.2,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let v = it.next().ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--url" => a.url = v,
            "--clients" => a.clients = v.parse().map_err(|e| format!("--clients: {e}"))?,
            "--seconds" => a.seconds = v.parse().map_err(|e| format!("--seconds: {e}"))?,
            "--every" => a.every = v.parse().map_err(|e| format!("--every: {e}"))?,
            other => return Err(format!("unknown flag {other}")),
        }
    }
    if a.clients == 0 {
        return Err("--clients must be at least 1".into());
    }
    Ok(a)
}

#[derive(Default)]
struct Stats {
    latencies_us: Mutex<Vec<u64>>,
    frames: AtomicU64,
    closed_early: AtomicU64,
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ws-load: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let args = args()?;
    let db_url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set")?;
    let pool = PgPool::connect(&db_url).await.map_err(|e| e.to_string())?;
    let run_id = uuid::Uuid::new_v4().simple().to_string()[..8].to_owned();
    let prefix = format!("wsload_{run_id}_");
    let tickets = seed(&pool, &prefix, args.clients)
        .await
        .map_err(|e| format!("seeding: {e}"))?;
    let result = drive(&args, tickets).await;
    // Exact prefix (not LIKE, where `_` is a wildcard).
    // Only rows this tool made: a real account could have the same prefix, but never the
    // placeholder password hash `x` (real ones are Argon2 PHC strings).
    sqlx::query("DELETE FROM users WHERE starts_with(username::text, $1) AND password_hash = 'x'")
        .bind(&prefix)
        .execute(&pool)
        .await
        .map_err(|e| format!("cleanup: {e}"))?;
    result
}

/// Creates the users, sessions and tickets; returns the ticket secrets (index 0 is verified).
async fn seed(pool: &PgPool, prefix: &str, n: usize) -> Result<Vec<String>, sqlx::Error> {
    let secrets: Vec<String> = (0..n)
        .map(|_| uuid::Uuid::new_v4().simple().to_string())
        .collect();
    let names: Vec<String> = (0..n).map(|i| format!("{prefix}{i}")).collect();
    sqlx::query(
        "WITH u AS (
             INSERT INTO users (id, username, email, password_hash, created_at, email_verified_at)
             SELECT gen_random_uuid(), name, name || '@load.invalid', 'x', now(),
                    CASE WHEN ord = 1 THEN now() END
             FROM unnest($1::text[]) WITH ORDINALITY AS t(name, ord)
             RETURNING id, username),
         s AS (
             INSERT INTO sessions (id, user_id, family_id, access_hash, access_expires_at,
                                   refresh_hash, refresh_expires_at, created_at)
             SELECT sid, u.id, sid, sha256(convert_to('a' || sid::text, 'UTF8')), now() + interval '1 hour',
                    sha256(convert_to('r' || sid::text, 'UTF8')), now() + interval '1 day', now()
             FROM (SELECT gen_random_uuid() AS sid, id, username FROM u) u
             RETURNING id, user_id)
         INSERT INTO ws_tickets (hash, user_id, session_id, expires_at)
         SELECT sha256(convert_to(t.secret, 'UTF8')), s.user_id, s.id, now() + interval '10 minutes'
         FROM s JOIN u ON u.id = s.user_id
         JOIN unnest($1::text[], $2::text[]) AS t(name, secret) ON t.name = u.username::text",
    )
    .bind(&names)
    .bind(&secrets)
    .execute(pool)
    .await?;
    Ok(secrets)
}

async fn drive(args: &Args, tickets: Vec<String>) -> Result<(), String> {
    let stats = Arc::new(Stats::default());
    let start = Instant::now();
    let deadline = start + Duration::from_secs(args.seconds);

    // Connect everyone, 100 at a time.
    let connect_started = Instant::now();
    let mut sockets = Vec::with_capacity(tickets.len());
    for chunk in tickets.chunks(100) {
        let opens = chunk.iter().map(|t| {
            let url = format!("{}/v1/ws?ticket={t}", args.url);
            async move { tokio_tungstenite::connect_async(url).await }
        });
        for r in futures_util::future::join_all(opens).await {
            sockets.push(r.map_err(|e| format!("connect: {e}"))?.0);
        }
    }
    let connect_ms = connect_started.elapsed().as_millis();
    let mut sockets = sockets.into_iter();
    let mut sender = sockets.next().ok_or("no sockets")?;

    let readers: Vec<_> = sockets
        .map(|ws| tokio::spawn(read(ws, Arc::clone(&stats), start, deadline)))
        .collect();

    // The sender chats until the deadline, answering pings in between.
    let mut sent = 0u64;
    let every = Duration::from_secs_f64(args.every);
    let mut tick = tokio::time::interval(every);
    while Instant::now() + every < deadline {
        tokio::select! {
            _ = tick.tick() => {
                let at = u64::try_from(start.elapsed().as_micros()).unwrap_or(0);
                let frame = json!({ "type": "chat.send", "data": { "text": format!("t={at}") } });
                sender.send(Message::text(frame.to_string())).await.map_err(|e| e.to_string())?;
                sent += 1;
            }
            msg = sender.next() => {
                if let Some(Ok(Message::Text(t))) = msg
                    && t.contains(r#""type":"ping""#)
                {
                    let _ = sender.send(Message::text(r#"{"type":"pong"}"#)).await;
                }
            }
        }
    }
    for r in readers {
        let _ = r.await;
    }

    let mut lat = stats.latencies_us.lock().await.clone();
    lat.sort_unstable();
    let pct = |p: usize| {
        lat.get(lat.len().saturating_sub(1) * p / 100)
            .copied()
            .unwrap_or(0)
    };
    let receivers = (tickets.len() - 1) as u64;
    let report = json!({
        "clients": tickets.len(),
        "connect_all_ms": connect_ms,
        "messages_sent": sent,
        "deliveries_expected": sent * receivers,
        "deliveries": lat.len(),
        "latency_us": { "p50": pct(50), "p95": pct(95), "max": pct(100) },
        "frames_received": stats.frames.load(Ordering::Relaxed),
        "closed_early": stats.closed_early.load(Ordering::Relaxed),
    });
    println!("{report:#}");
    Ok(())
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// One receiving client: answers pings and records chat delivery latency until the deadline.
async fn read(mut ws: Socket, stats: Arc<Stats>, start: Instant, deadline: Instant) {
    loop {
        let Ok(msg) = tokio::time::timeout_at(deadline.into(), ws.next()).await else {
            return;
        };
        let Some(Ok(Message::Text(t))) = msg else {
            if !matches!(msg, Some(Ok(_))) {
                stats.closed_early.fetch_add(1, Ordering::Relaxed);
                return;
            }
            continue;
        };
        stats.frames.fetch_add(1, Ordering::Relaxed);
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            continue;
        };
        match v["type"].as_str() {
            Some("ping") => {
                let _ = ws.send(Message::text(r#"{"type":"pong"}"#)).await;
            }
            Some("chat.message") => {
                let sent = v["data"]["body"]
                    .as_str()
                    .and_then(|b| b.strip_prefix("t="))
                    .and_then(|b| b.parse::<u64>().ok());
                if let Some(sent) = sent {
                    let now = u64::try_from(start.elapsed().as_micros()).unwrap_or(0);
                    stats
                        .latencies_us
                        .lock()
                        .await
                        .push(now.saturating_sub(sent));
                }
            }
            _ => {}
        }
    }
}
