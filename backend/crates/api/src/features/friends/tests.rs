//! Phase 6 done-when: friend edge cases (self, duplicate, reverse-pending, limits).

use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::test_support::{Resp, TestApp, insert_user};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

async fn send(app: &TestApp, token: &str, to: &str) -> Resp {
    app.post(
        "/v1/friends/requests",
        json!({ "username": to }),
        Some(token),
    )
    .await
}

fn friend_names(r: &Resp) -> Vec<String> {
    r.body["friends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["username"].as_str().unwrap().to_owned())
        .collect()
}

async fn count(app: &TestApp, table: &str) -> i64 {
    let sql = match table {
        "friendships" => "SELECT count(*) FROM friendships",
        "friend_requests" => "SELECT count(*) FROM friend_requests",
        other => panic!("unexpected table {other}"),
    };
    sqlx::query_scalar(sql).fetch_one(&app.pool).await.unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn request_flow_and_edge_cases(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");

    send(&app, &alice, "ALICE")
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "cannot_friend_self");
    send(&app, &alice, "nobody")
        .await
        .assert_problem(StatusCode::NOT_FOUND, "user_not_found");

    let r = send(&app, &alice, "Bob").await;
    r.assert(StatusCode::CREATED);
    assert_eq!(r.body["status"], "pending");
    send(&app, &alice, "bob")
        .await
        .assert_problem(StatusCode::CONFLICT, "request_exists");

    let inbox = app.get("/v1/friends/requests", &bob).await;
    assert_eq!(inbox.body["incoming"][0]["username"], "alice");
    assert_eq!(
        app.get("/v1/friends/requests", &alice).await.body["outgoing"][0]["username"],
        "bob"
    );

    // Bob asks back: auto-accept, nothing left pending.
    let r = send(&app, &bob, "alice").await;
    r.assert(StatusCode::OK);
    assert_eq!(r.body["status"], "accepted");
    assert_eq!(count(&app, "friend_requests").await, 0);
    assert_eq!(friend_names(&app.get("/v1/friends", &alice).await), ["bob"]);
    assert_eq!(friend_names(&app.get("/v1/friends", &bob).await), ["alice"]);
    send(&app, &alice, "bob")
        .await
        .assert_problem(StatusCode::CONFLICT, "already_friends");

    // Remove.
    let bob_id = app.get("/v1/friends", &alice).await.body["friends"][0]["user_id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.send(
        Method::DELETE,
        &format!("/v1/friends/{bob_id}"),
        None,
        &alice,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    app.send(
        Method::DELETE,
        &format!("/v1/friends/{bob_id}"),
        None,
        &alice,
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "not_friends");
    assert_eq!(
        friend_names(&app.get("/v1/friends", &bob).await),
        Vec::<String>::new()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn only_the_right_side_resolves_a_request(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");
    let carol = app.register("carol").await.token("access_token");
    let id = send(&app, &alice, "bob").await.body["request_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The sender can't accept or decline; the recipient can't cancel; strangers see nothing.
    for (token, method, path) in [
        (
            &alice,
            Method::POST,
            format!("/v1/friends/requests/{id}/accept"),
        ),
        (
            &alice,
            Method::POST,
            format!("/v1/friends/requests/{id}/decline"),
        ),
        (&bob, Method::DELETE, format!("/v1/friends/requests/{id}")),
        (
            &carol,
            Method::POST,
            format!("/v1/friends/requests/{id}/accept"),
        ),
    ] {
        app.send(method, &path, None, token)
            .await
            .assert_problem(StatusCode::NOT_FOUND, "request_not_found");
    }
    app.send(
        Method::POST,
        &format!("/v1/friends/requests/{id}/decline"),
        None,
        &bob,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    // Declined: alice may ask again (D39), then cancel.
    let id = send(&app, &alice, "bob").await.body["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.send(
        Method::DELETE,
        &format!("/v1/friends/requests/{id}"),
        None,
        &alice,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let id = send(&app, &alice, "bob").await.body["request_id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.send(
        Method::POST,
        &format!("/v1/friends/requests/{id}/accept"),
        None,
        &bob,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(friend_names(&app.get("/v1/friends", &bob).await), ["alice"]);
    app.send(
        Method::POST,
        &format!("/v1/friends/requests/{id}/accept"),
        None,
        &bob,
    )
    .await
    .assert_problem(StatusCode::NOT_FOUND, "request_not_found");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn limits(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let max = i64::from(app_friends(&app).0);
    let max_pending = app_friends(&app).1;
    let alice_r = app.register("alice").await;
    let alice = alice_r.token("access_token");
    let alice_id = alice_r.user_id();
    let bob = app.register("bob").await;
    let bob_id = bob.user_id();
    let carol = app.register("carol").await.token("access_token");

    // pending_limit: max_pending outgoing requests, then one more.
    for i in 0..max_pending {
        let name = format!("pend_{i}");
        insert_user(&app.pool, &name).await;
        send(&app, &carol, &name).await.assert(StatusCode::CREATED);
    }
    insert_user(&app.pool, "pend_last").await;
    send(&app, &carol, "pend_last")
        .await
        .assert_problem(StatusCode::CONFLICT, "pending_limit");

    // friend_limit on the sender: fill alice's list.
    for i in 0..max {
        let f = insert_user(&app.pool, &format!("fa_{i}")).await;
        befriend(&app, alice_id, f).await;
    }
    send(&app, &alice, "bob")
        .await
        .assert_problem(StatusCode::CONFLICT, "friend_limit");

    // friend_limit on the target: fill bob's list; carol (with room) can't add him.
    for i in 0..max {
        let f = insert_user(&app.pool, &format!("fb_{i}")).await;
        befriend(&app, bob_id, f).await;
    }
    sqlx::query("DELETE FROM friend_requests")
        .execute(&app.pool)
        .await
        .unwrap();
    send(&app, &carol, "bob")
        .await
        .assert_problem(StatusCode::CONFLICT, "friend_limit");
}

fn app_friends(_app: &TestApp) -> (u32, u32) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content");
    let (c, _, _) = crate::startup::load_content(&dir).unwrap();
    (c.config.friends.max, c.config.friends.max_pending)
}

async fn befriend(app: &TestApp, a: uuid::Uuid, b: uuid::Uuid) {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    sqlx::query("INSERT INTO friendships (user_low, user_high, since) VALUES ($1, $2, now())")
        .bind(lo)
        .bind(hi)
        .execute(&app.pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn crossing_requests_make_one_friendship(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");
    let (a, b) = tokio::join!(send(&app, &alice, "bob"), send(&app, &bob, "alice"));
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CREATED],
        "{} / {}",
        a.body,
        b.body
    );
    assert_eq!(count(&app, "friendships").await, 1);
    assert_eq!(count(&app, "friend_requests").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleted_accounts_leave_no_trace(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let alice = app.register("alice").await.token("access_token");
    let bob = app.register("bob").await.token("access_token");
    app.register("carol").await;
    send(&app, &alice, "bob").await;
    send(&app, &bob, "alice").await.assert(StatusCode::OK);
    send(&app, &alice, "carol")
        .await
        .assert(StatusCode::CREATED);
    app.call(
        Method::DELETE,
        "/v1/me",
        Some(json!({ "password": crate::test_support::PASSWORD })),
        Some(&alice),
        crate::test_support::IP,
        &[],
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(
        friend_names(&app.get("/v1/friends", &bob).await),
        Vec::<String>::new()
    );
    assert_eq!(count(&app, "friend_requests").await, 0);
    send(&app, &bob, "alice")
        .await
        .assert_problem(StatusCode::NOT_FOUND, "user_not_found");
}
