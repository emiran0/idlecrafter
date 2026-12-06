//! Phase 8 done-when: the gateway (tickets, heartbeat, caps), player events, and a slow
//! client that can't stall others.

use std::time::Duration;

use axum::http::StatusCode;
use serde_json::json;

use crate::core::realtime::frame;
use crate::test_support::{TestApp, Ws, config, relaxed};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

/// Frames flooded in the slow-client test.
const N: i64 = 400;

fn app_with(pool: db::PgPool, ping_secs: u64, buffer: usize) -> TestApp {
    let mut c = config(relaxed(), "");
    c.ws.ping = Duration::from_secs(ping_secs);
    c.ws.buffer = buffer;
    TestApp::with(pool, c)
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn tickets_are_single_use_and_short_lived(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = app.register("alice").await.token("access_token");

    let t = app.ticket(&alice).await;
    let _ws = Ws::connect(addr, &t).await.unwrap();
    assert_eq!(Ws::connect(addr, &t).await.err(), Some(401), "reused");

    let t = app.ticket(&alice).await;
    app.advance(31);
    assert_eq!(Ws::connect(addr, &t).await.err(), Some(401), "expired");

    assert_eq!(Ws::connect(addr, "garbage").await.err(), Some(401));
    assert_eq!(Ws::connect(addr, &"x".repeat(200)).await.err(), Some(401));
    let no_ticket = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws")).await;
    assert!(matches!(
        no_ticket,
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 401
    ));

    // A ticket from a session that has since logged out is refused.
    let bob = app.register("bob").await.token("access_token");
    let t = app.ticket(&bob).await;
    app.post_empty("/v1/auth/logout", &bob)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(Ws::connect(addr, &t).await.err(), Some(401), "revoked");

    app.post_empty("/v1/ws/ticket", "nope")
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn heartbeat_drops_silent_clients(pool: db::PgPool) {
    let app = app_with(pool, 1, 256);
    let addr = app.serve().await;
    let alice = app.register("alice").await.token("access_token");

    let mut silent = app.ws(addr, &alice).await;
    silent.auto_pong = false;
    let mut alive = app.ws(addr, &alice).await;

    let close = silent.closed().await.expect("close frame");
    assert_eq!(u16::from(close.code), 4000);
    // The ponging client is still open and keeps getting pings.
    assert!(
        alive
            .next_within(Duration::from_millis(2500))
            .await
            .is_err()
    );

    // Logging out ends the session: the socket closes at the next heartbeat.
    app.post_empty("/v1/auth/logout", &alice)
        .await
        .assert(StatusCode::NO_CONTENT);
    let close = alive.closed().await.expect("close frame");
    assert_eq!(u16::from(close.code), 4001);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn per_user_cap_and_bad_frames(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = app.register("alice").await.token("access_token");
    let mut open = Vec::new();
    for _ in 0..app.state.config.ws.max_per_user {
        open.push(app.ws(addr, &alice).await);
    }
    let t = app.ticket(&alice).await;
    assert_eq!(Ws::connect(addr, &t).await.err(), Some(409));
    // Closing one frees a slot.
    drop(open.pop());
    tokio::time::timeout(Duration::from_secs(5), async {
        while app.state.hub.len() >= app.state.config.ws.max_per_user {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let mut ws = app.ws(addr, &alice).await;

    ws.send_raw("not json").await;
    assert_eq!(ws.expect("error").await["data"]["code"], "invalid_frame");
    ws.send_raw(r#"{"type":"nope","ref":"r1"}"#).await;
    let e = ws.expect("error").await;
    assert_eq!(e["data"]["code"], "unknown_type");
    assert_eq!(e["ref"], "r1");
    ws.send_raw(&json!({ "type": "chat.send", "data": {}, "ref": "r2" }).to_string())
        .await;
    assert_eq!(ws.expect("error").await["data"]["code"], "invalid_frame");
    // Too many bad frames: closed.
    for _ in 0..10 {
        ws.send_raw("{").await;
    }
    let close = ws.closed().await.expect("close frame");
    assert_eq!(u16::from(close.code), 1008);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn player_events_reach_the_player(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");
    let mut a = app.ws(addr, &alice).await;
    let mut b = app.ws(addr, &bob).await;

    app.post(
        "/v1/inventory/sell",
        json!({ "item": "mining.stone", "qty": 1 }),
        Some(&alice),
    )
    .await
    .assert(StatusCode::OK);
    let ev = a.expect("player.event").await;
    assert!(ev["seq"].as_i64().is_some());
    assert!(
        ev["data"]["events"]
            .as_array()
            .is_some_and(|e| !e.is_empty())
    );
    assert!(ev["data"].get("user_id").is_none());

    app.post(
        "/v1/friends/requests",
        json!({ "username": "alice" }),
        Some(&bob),
    )
    .await
    .assert(StatusCode::CREATED);
    let ev = a.expect("player.event").await;
    assert_eq!(ev["data"]["friend_event"], "request_received");
    // Bob saw nothing of Alice's.
    assert!(b.next_within(Duration::from_millis(300)).await.is_err());

    let undelivered: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE delivered_at IS NULL")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(undelivered, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_slow_client_cannot_stall_others(pool: db::PgPool) {
    let app = app_with(pool, 25, 8);
    let addr = app.serve().await;
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");
    // Bob never reads.
    let _slow = app.ws(addr, &bob).await;
    let mut fast = app.ws(addr, &alice).await;

    // Each frame waits for the fast client's receipt, so only the slow one can fall behind.
    let (ack_tx, mut ack) = tokio::sync::mpsc::unbounded_channel();
    let reader = tokio::spawn(async move {
        let mut seen = Vec::new();
        while seen.len() < usize::try_from(N).unwrap() {
            let v = fast.next().await.expect("fast client stays open");
            seen.push(v["seq"].as_i64().unwrap());
            let _ = ack_tx.send(());
        }
        seen
    });
    let big = "x".repeat(64 * 1024);
    let started = tokio::time::Instant::now();
    for seq in 1..=N {
        app.state.hub.broadcast_from(
            None,
            &frame("test.flood", Some(seq), &json!({ "pad": big })),
        );
        tokio::time::timeout(Duration::from_secs(5), ack.recv())
            .await
            .expect("fast client keeps up")
            .expect("reader alive");
    }
    let seen = reader.await.unwrap();
    assert_eq!(seen, (1..=N).collect::<Vec<_>>(), "in order, none lost");
    // The slow client was kicked (its queue overflowed) without holding anyone up.
    tokio::time::timeout(Duration::from_secs(10), async {
        while app.state.hub.len() > 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("slow client dropped");
    assert!(started.elapsed() < Duration::from_secs(20));
}
