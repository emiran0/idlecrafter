//! Phase 8 done-when: chat limits, and muted users are invisible to the user who muted them.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::test_support::{IP, PASSWORD, TestApp, Ws};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

struct Player {
    token: String,
    id: uuid::Uuid,
}

async fn player(app: &TestApp, name: &str, verified: bool) -> Player {
    let r = app.register(name).await;
    let p = Player {
        token: r.token("access_token"),
        id: r.user_id(),
    };
    if verified {
        app.verify(p.id).await;
    }
    p
}

fn bodies(page: &Value) -> Vec<String> {
    page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap().to_owned())
        .collect()
}

/// The next chat message's body (skipping nothing: any other frame fails the test).
async fn said(ws: &mut Ws) -> String {
    ws.expect("chat.message").await["data"]["body"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn messages_reach_everyone_and_history(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = player(&app, "alice", true).await;
    let bob = player(&app, "bob", false).await;
    let mut a = app.ws(addr, &alice.token).await;
    // Unverified players can read.
    let mut b = app.ws(addr, &bob.token).await;

    a.chat("  hello\u{0007} wo\u{202E}rld\u{200B}  ", "m1")
        .await;
    let m = b.expect("chat.message").await;
    assert_eq!(m["data"]["body"], "hello world");
    assert_eq!(m["data"]["username"], "alice");
    // Alice hasn't played yet: no level.
    assert!(m["data"]["total_level"].is_null());
    assert_eq!(m["data"]["user_id"], alice.id.to_string());
    assert!(m["data"]["id"].as_i64().is_some());
    assert_eq!(said(&mut a).await, "hello world");

    // 300 characters (multi-byte) is fine; 301 isn't.
    a.chat(&"é".repeat(300), "m2").await;
    assert_eq!(said(&mut b).await.chars().count(), 300);
    a.chat(&"x".repeat(301), "m3").await;
    let e = a.next().await.unwrap();
    // Alice also receives her own 300-char message first.
    assert_eq!(e["type"], "chat.message");
    let e = a.expect("error").await;
    assert_eq!(e["data"]["code"], "message_too_long");
    assert_eq!(e["ref"], "m3");
    a.chat(" \n ", "m4").await;
    assert_eq!(a.expect("error").await["data"]["code"], "empty_message");

    b.chat("hi", "b1").await;
    let e = b.expect("error").await;
    assert_eq!(e["data"]["code"], "email_not_verified");
    assert_eq!(e["ref"], "b1");

    // History: newest first, paged.
    let page = app.get("/v1/chat/history?limit=1", &bob.token).await;
    page.assert(StatusCode::OK);
    assert_eq!(page.body["messages"].as_array().unwrap().len(), 1);
    let before = page.body["next_before"].as_i64().unwrap();
    let page = app
        .get(&format!("/v1/chat/history?before={before}"), &bob.token)
        .await;
    assert_eq!(bodies(&page.body), ["hello world"]);
    assert!(page.body["next_before"].is_null());
    // Once she has played, history shows her total level.
    app.get("/v1/me/state", &alice.token)
        .await
        .assert(StatusCode::OK);
    let page = app
        .get(&format!("/v1/chat/history?before={before}"), &bob.token)
        .await;
    assert!(page.body["messages"][0]["total_level"].as_i64().unwrap() > 0);
    app.get("/v1/chat/history?limit=0", &bob.token)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_limit");
    app.get("/v1/chat/history?limit=101", &bob.token)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_limit");
    app.get("/v1/chat/history?before=x", &bob.token)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_query");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn sending_is_rate_limited(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = player(&app, "alice", true).await;
    let mut a = app.ws(addr, &alice.token).await;
    let limit = app.state.config.limits.chat_per_window;
    for i in 0..limit {
        a.chat(&format!("m{i}"), "x").await;
        assert_eq!(said(&mut a).await, format!("m{i}"));
    }
    a.chat("one too many", "over").await;
    let e = a.expect("error").await;
    assert_eq!(e["data"]["code"], "rate_limited");
    assert!(
        e["data"]["retry_after"].as_u64().is_some_and(|s| s > 0),
        "{e}"
    );
    assert_eq!(e["ref"], "over");
    // The window is on the injected clock.
    app.advance(i64::from(app.state.config.limits.chat_window_secs));
    a.chat("again", "x").await;
    assert_eq!(said(&mut a).await, "again");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn muted_users_are_invisible_to_the_muter(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = player(&app, "alice", true).await;
    let bob = player(&app, "bob", true).await;
    let carol = player(&app, "carol", true).await;
    // Alice on two devices.
    let mut a1 = app.ws(addr, &alice.token).await;
    let mut a2 = app.ws(addr, &alice.token).await;
    let mut b = app.ws(addr, &bob.token).await;
    let mut c = app.ws(addr, &carol.token).await;

    b.chat("before", "x").await;
    for ws in [&mut a1, &mut a2, &mut b, &mut c] {
        assert_eq!(said(ws).await, "before");
    }

    app.post(
        "/v1/chat/mutes",
        json!({ "user_id": bob.id }),
        Some(&alice.token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    for ws in [&mut a1, &mut a2] {
        let m = ws.expect("chat.mute").await;
        assert_eq!(m["data"], json!({ "user_id": bob.id, "muted": true }));
    }

    // Bob's message is committed (he sees it) before Carol speaks.
    b.chat("muted", "x").await;
    assert_eq!(said(&mut b).await, "muted");
    assert_eq!(said(&mut c).await, "muted");
    c.chat("from carol", "x").await;
    for ws in [&mut b, &mut c] {
        assert_eq!(said(ws).await, "from carol");
    }
    // Alice's devices skip straight to Carol's message.
    for ws in [&mut a1, &mut a2] {
        assert_eq!(said(ws).await, "from carol");
    }
    let page = app.get("/v1/chat/history", &alice.token).await;
    assert_eq!(bodies(&page.body), ["from carol"]);
    let page = app.get("/v1/chat/history", &carol.token).await;
    assert_eq!(bodies(&page.body), ["from carol", "muted", "before"]);
    // A socket opened after the mute knows it too.
    let mut a3 = app.ws(addr, &alice.token).await;
    b.chat("still muted", "x").await;
    assert_eq!(said(&mut b).await, "still muted");
    c.chat("carol again", "x").await;
    for ws in [&mut a1, &mut a2, &mut a3] {
        assert_eq!(said(ws).await, "carol again");
    }

    let list = app.get("/v1/chat/mutes", &alice.token).await;
    assert_eq!(list.body["mutes"][0]["username"], "bob");

    app.send(
        Method::DELETE,
        &format!("/v1/chat/mutes/{}", bob.id),
        None,
        &alice.token,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(a1.expect("chat.mute").await["data"]["muted"], false);
    b.chat("visible again", "x").await;
    assert_eq!(said(&mut a1).await, "visible again");
    let page = app.get("/v1/chat/history?limit=2", &alice.token).await;
    assert_eq!(bodies(&page.body), ["visible again", "carol again"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn mute_edge_cases(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = player(&app, "alice", false).await;
    let bob = player(&app, "bob", false).await;
    let mute = |id: uuid::Uuid| json!({ "user_id": id });

    app.post("/v1/chat/mutes", mute(alice.id), Some(&alice.token))
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "cannot_mute_self");
    app.post(
        "/v1/chat/mutes",
        mute(uuid::Uuid::now_v7()),
        Some(&alice.token),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "user_not_found");
    for _ in 0..2 {
        app.post("/v1/chat/mutes", mute(bob.id), Some(&alice.token))
            .await
            .assert(StatusCode::NO_CONTENT);
    }
    let list = app.get("/v1/chat/mutes", &alice.token).await;
    assert_eq!(list.body["mutes"].as_array().unwrap().len(), 1);
    for _ in 0..2 {
        app.send(
            Method::DELETE,
            &format!("/v1/chat/mutes/{}", bob.id),
            None,
            &alice.token,
        )
        .await
        .assert(StatusCode::NO_CONTENT);
    }
    // Only real changes reach the outbox.
    let pushed: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE topic LIKE 'mutes.%'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(pushed, 2);

    // The limit: fill the list, then one more is refused; re-muting someone listed is fine.
    let max = i64::from(app.state.content.config.chat.max_mutes);
    sqlx::query(
        "WITH u AS (
             INSERT INTO users (id, username, email, password_hash, created_at)
             SELECT gen_random_uuid(), 'mute' || i, 'mute' || i || '@example.com', 'x', now()
             FROM generate_series(1, $2) i RETURNING id)
         INSERT INTO chat_mutes (user_id, muted_user_id, created_at) SELECT $1, id, now() FROM u",
    )
    .bind(alice.id)
    .bind(max)
    .execute(&app.pool)
    .await
    .unwrap();
    app.post("/v1/chat/mutes", mute(bob.id), Some(&alice.token))
        .await
        .assert_problem(StatusCode::CONFLICT, "mute_limit");
    let listed: uuid::Uuid =
        sqlx::query_scalar("SELECT muted_user_id FROM chat_mutes WHERE user_id = $1 LIMIT 1")
            .bind(alice.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    app.post("/v1/chat/mutes", mute(listed), Some(&alice.token))
        .await
        .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reports(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = player(&app, "alice", true).await;
    let bob = player(&app, "bob", true).await;
    let carol = player(&app, "carol", false).await;
    let id = super::service::send(&app.state, bob.id, "spam spam")
        .await
        .unwrap();
    let report = |message_id: i64, note: Option<&str>| json!({ "message_id": message_id, "reason": "spam", "note": note });

    app.post("/v1/chat/reports", report(id, None), Some(&bob.token))
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "cannot_report_own");
    app.post(
        "/v1/chat/reports",
        report(id + 99, None),
        Some(&alice.token),
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "message_not_found");
    app.post("/v1/chat/reports", report(id, None), Some(&carol.token))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "email_not_verified");
    app.post(
        "/v1/chat/reports",
        report(id, Some(&"n".repeat(301))),
        Some(&alice.token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "note_too_long");
    app.post(
        "/v1/chat/reports",
        json!({ "message_id": id, "reason": "rude" }),
        Some(&alice.token),
    )
    .await
    .assert(StatusCode::UNPROCESSABLE_ENTITY);

    let r = app
        .post(
            "/v1/chat/reports",
            report(id, Some("ads")),
            Some(&alice.token),
        )
        .await;
    r.assert(StatusCode::CREATED);
    assert!(r.body["report_id"].as_str().is_some());
    app.post("/v1/chat/reports", report(id, None), Some(&alice.token))
        .await
        .assert_problem(StatusCode::CONFLICT, "already_reported");
    let (reason, note, status): (String, Option<String>, String) =
        sqlx::query_as("SELECT reason, note, status FROM chat_reports")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(
        (reason.as_str(), note.as_deref(), status.as_str()),
        ("spam", Some("ads"), "open")
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleted_accounts_leave_chat(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let addr = app.serve().await;
    let alice = player(&app, "alice", true).await;
    let bob = player(&app, "bob", true).await;
    let mut a = app.ws(addr, &alice.token).await;
    let mut b = app.ws(addr, &bob.token).await;
    b.chat("bye", "x").await;
    assert_eq!(said(&mut a).await, "bye");
    app.post(
        "/v1/chat/mutes",
        json!({ "user_id": alice.id }),
        Some(&bob.token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);

    app.call(
        Method::DELETE,
        "/v1/me",
        Some(json!({ "password": PASSWORD })),
        Some(&bob.token),
        IP,
        &[],
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let d = a.expect("chat.deleted").await;
    assert_eq!(d["data"]["user_id"], bob.id.to_string());
    let page = app.get("/v1/chat/history", &alice.token).await;
    assert_eq!(bodies(&page.body), Vec::<String>::new());
    let (body, mutes): (String, i64) = sqlx::query_as(
        "SELECT (SELECT body FROM chat_messages), (SELECT count(*) FROM chat_mutes)",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!((body.as_str(), mutes), ("", 0));
}
