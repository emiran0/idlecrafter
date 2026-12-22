//! Sign in with Apple (D59). Token checks themselves are tested in `auth::apple`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::http::{Method, StatusCode};
use db::email_codes::Purpose;
use serde_json::{Value, json};

use crate::core::apple::Apple;
use crate::test_support::apple::{FakeApple, tap};
use crate::test_support::{IP, PASSWORD, Resp, TestApp, config, email, relaxed};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;
const SUB: &str = "001.alice";

async fn sign_in(app: &TestApp, body: Value) -> Resp {
    app.post("/v1/auth/apple", body, None).await
}

fn named(mut body: Value, name: &str) -> Value {
    body["username"] = json!(name);
    body
}

fn alice(app: &TestApp) -> Value {
    tap(app, SUB, &email("alice"), |_| {})
}

async fn new_alice(app: &TestApp) -> String {
    let r = sign_in(app, named(alice(app), "alice")).await;
    r.assert(StatusCode::OK);
    r.token("access_token")
}

async fn delete(app: &TestApp, token: &str, body: Value) -> Resp {
    app.call(Method::DELETE, "/v1/me", Some(body), Some(token), IP, &[])
        .await
}

fn confirmation(mut body: Value) -> Value {
    body["authorization_code"] = json!("one time/code");
    json!({ "apple": body })
}

async fn audits(app: &TestApp, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_new_player_picks_a_name_then_returns(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let first = alice(&app);
    sign_in(&app, first.clone())
        .await
        .assert_problem(StatusCode::CONFLICT, "username_required");
    app.register("taken").await;
    sign_in(&app, named(first.clone(), "taken"))
        .await
        .assert_problem(StatusCode::CONFLICT, "username_taken");
    sign_in(&app, named(first.clone(), "admin"))
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "reserved_username");
    // The same Apple sign-in is still good, once.
    let r = sign_in(&app, named(first.clone(), "Alice")).await;
    r.assert(StatusCode::OK);
    let me = app.get("/v1/me", &r.token("access_token")).await;
    assert_eq!(me.body["username"], "alice");
    assert_eq!(me.body["email_verified"], true);
    assert_eq!(me.body["has_password"], false);
    assert_eq!(me.body["apple_connected"], true);
    sign_in(&app, first)
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_invalid");

    // Coming back needs no name, and the address may have changed.
    let r = sign_in(&app, tap(&app, SUB, "other@example.com", |_| {})).await;
    r.assert(StatusCode::OK);
    let again = app.get("/v1/me", &r.token("access_token")).await;
    assert_eq!(again.body["id"], me.body["id"]);
    // Apple's keys were fetched once.
    assert_eq!(app.apple.paths(), ["/auth/keys"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn one_sign_in_makes_one_session(pool: db::PgPool) {
    let app = TestApp::new(pool);
    new_alice(&app).await;
    let body = alice(&app);
    let all = app
        .parallel(6, Method::POST, "/v1/auth/apple", Some(body), "", &[])
        .await;
    let ok = all.iter().filter(|r| r.status == StatusCode::OK).count();
    assert_eq!(ok, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn refuses_bad_tokens(pool: db::PgPool) {
    let app = TestApp::new(pool);
    for change in [
        |c: &mut Value| c["aud"] = json!("com.example.other"),
        |c: &mut Value| c["iss"] = json!("https://evil.example"),
        |c: &mut Value| c["iat"] = json!(0),
        |c: &mut Value| c["exp"] = json!(1),
        |c: &mut Value| c["nonce"] = json!("x"),
    ] {
        sign_in(
            &app,
            named(tap(&app, SUB, "a@example.com", change), "alice"),
        )
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_invalid");
    }
    let mut forged = named(alice(&app), "alice");
    let token = forged["identity_token"].as_str().unwrap().to_owned();
    forged["identity_token"] = json!(token[..token.len() - 8]);
    sign_in(&app, forged)
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_invalid");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn connects_to_the_account_with_the_same_verified_email(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let me = app.get("/v1/me", &token).await;
    // Anyone could have typed this address: not until its owner confirms it.
    sign_in(&app, named(alice(&app), "alice2"))
        .await
        .assert_problem(StatusCode::CONFLICT, "email_taken");
    let id = me.body["id"].as_str().unwrap().parse().unwrap();
    app.verify(id).await;
    // Nor when Apple hasn't verified it.
    let unverified = tap(&app, SUB, &email("alice"), |c| {
        c["email_verified"] = json!("false");
    });
    sign_in(&app, named(unverified, "alice2"))
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "apple_email_missing");

    let r = sign_in(&app, tap(&app, SUB, "ALICE@example.com", |_| {})).await;
    r.assert(StatusCode::OK);
    let me = app.get("/v1/me", &r.token("access_token")).await;
    assert_eq!(me.body["id"], json!(id));
    assert_eq!(me.body["has_password"], true);
    assert_eq!(me.body["apple_connected"], true);
    assert_eq!(audits(&app, "account.apple_connected").await, 1);
    app.login("alice", PASSWORD).await.assert(StatusCode::OK);
    // A second Apple identity can't take the account over.
    sign_in(&app, tap(&app, "002.mallory", &email("alice"), |_| {}))
        .await
        .assert_problem(StatusCode::CONFLICT, "email_taken");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn banned_players_stay_out(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = new_alice(&app).await;
    let me = app.get("/v1/me", &token).await;
    let id: uuid::Uuid = me.body["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "INSERT INTO user_sanctions (id, user_id, kind, reason, created_by, created_at)
         VALUES ($1, $1, 'ban', 'test', 'test', now())",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    sign_in(&app, alice(&app))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "account_suspended");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_account_without_a_password_can_get_one(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = new_alice(&app).await;
    for guess in ["!", "", PASSWORD] {
        app.login("alice", guess)
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
        app.post(
            "/v1/me/password",
            json!({ "current_password": guess, "new_password": PASSWORD }),
            Some(&token),
        )
        .await
        .assert_problem(StatusCode::FORBIDDEN, "wrong_password");
    }
    let address = email("alice");
    app.post(
        "/v1/auth/password/forgot",
        json!({ "email": address }),
        None,
    )
    .await
    .assert(StatusCode::ACCEPTED);
    let code = app
        .mailer
        .last_code(&address, Purpose::PasswordReset)
        .unwrap();
    app.post(
        "/v1/auth/password/reset",
        json!({ "email": address, "code": code, "new_password": PASSWORD }),
        None,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    app.login("alice", PASSWORD).await.assert(StatusCode::OK);
    sign_in(&app, alice(&app)).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_needs_the_same_apple_account_and_ends_its_access(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = new_alice(&app).await;
    delete(&app, &token, json!({ "password": "!" }))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_required");
    let mallory = tap(&app, "002.mallory", "m@example.com", |_| {});
    delete(&app, &token, confirmation(mallory))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_mismatch");
    let used = alice(&app);
    sign_in(&app, used.clone()).await.assert(StatusCode::OK);
    delete(&app, &token, confirmation(used))
        .await
        .assert_problem(StatusCode::FORBIDDEN, "apple_invalid");

    delete(&app, &token, confirmation(alice(&app)))
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(
        app.apple.paths(),
        ["/auth/keys", "/auth/token", "/auth/revoke"]
    );
    let calls = app.apple.calls.lock().unwrap().clone();
    assert!(
        calls[1].1.contains("code=one%20time%2Fcode"),
        "{}",
        calls[1].1
    );
    assert!(calls[2].1.contains("token=apple-refresh"), "{}", calls[2].1);

    // Nothing is left: the same Apple account starts over.
    sign_in(&app, alice(&app))
        .await
        .assert_problem(StatusCode::CONFLICT, "username_required");
    new_alice(&app).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_works_while_apple_is_down(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = new_alice(&app).await;
    app.apple.down.store(true, Ordering::Relaxed);
    delete(&app, &token, confirmation(alice(&app)))
        .await
        .assert(StatusCode::NO_CONTENT);
    app.get("/v1/me", &token)
        .await
        .assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_does_not_wait_for_a_slow_apple(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = new_alice(&app).await;
    app.apple.hang.store(true, Ordering::Relaxed);
    let body = confirmation(alice(&app));
    let answer = delete(&app, &token, body);
    tokio::time::timeout(std::time::Duration::from_secs(10), answer)
        .await
        .expect("answers without Apple")
        .assert(StatusCode::NO_CONTENT);
}

/// The previous release doesn't know `apple_identities`: after a rollback it deletes accounts and
/// leaves the row.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_identity_of_a_deleted_account_is_free_again(pool: db::PgPool) {
    let app = TestApp::new(pool);
    new_alice(&app).await;
    sqlx::query(
        "UPDATE users SET username = '~deleted_x', email = NULL, password_hash = NULL,
                email_verified_at = NULL, deleted_at = now()",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sign_in(&app, alice(&app))
        .await
        .assert_problem(StatusCode::CONFLICT, "username_required");
    let token = new_alice(&app).await;
    app.get("/v1/me", &token).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn unavailable_without_keys_or_settings(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.apple.down.store(true, Ordering::Relaxed);
    for _ in 0..3 {
        sign_in(&app, named(alice(&app), "alice"))
            .await
            .assert_problem(StatusCode::SERVICE_UNAVAILABLE, "apple_unavailable");
    }
    // Apple isn't asked again at once.
    assert_eq!(app.apple.paths(), ["/auth/keys"]);
    app.apple.down.store(false, Ordering::Relaxed);
    app.advance(31);
    new_alice(&app).await;

    let off = Apple::new(None, Arc::new(FakeApple::default()));
    let e = off.verify("a.b.c", "n", 0).await.unwrap_err();
    assert_eq!(e.code, "apple_unavailable");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn new_accounts_count_against_the_signup_limit(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        signups_per_hour: 1,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, ""));
    new_alice(&app).await;
    let bob = tap(&app, "002.bob", &email("bob"), |_| {});
    sign_in(&app, named(bob, "bob"))
        .await
        .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    sign_in(&app, alice(&app)).await.assert(StatusCode::OK);
}

/// An account made with Apple keeps working with the previous release after a rollback: it reads
/// `password_hash` as never null.
#[sqlx::test(migrator = "MIGRATOR")]
async fn no_password_is_stored_as_a_marker(pool: db::PgPool) {
    let app = TestApp::new(pool);
    new_alice(&app).await;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(hash, "!");
}
