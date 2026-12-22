use axum::http::{Method, StatusCode};
use serde_json::json;

use crate::core::clock::Clock;
use crate::test_support::{IP, PASSWORD, TestApp, email};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;
const NEW: &str = "another long passphrase";

#[sqlx::test(migrator = "MIGRATOR")]
async fn change_password_revokes_others_and_returns_a_fresh_pair(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let a = app.register("alice").await;
    let b = app.login("alice", PASSWORD).await;
    let token = a.token("access_token");
    app.post(
        "/v1/me/password",
        json!({ "current_password": "not my password", "new_password": NEW }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::FORBIDDEN, "wrong_password");
    app.post(
        "/v1/me/password",
        json!({ "current_password": PASSWORD, "new_password": "short" }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "weak_password");
    let fresh = app
        .post(
            "/v1/me/password",
            json!({ "current_password": PASSWORD, "new_password": NEW }),
            Some(&token),
        )
        .await;
    fresh.assert(StatusCode::OK);
    app.get("/v1/me", &token)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.get("/v1/me", &b.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.get("/v1/me", &fresh.token("access_token"))
        .await
        .assert(StatusCode::OK);
    app.login("alice", PASSWORD)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.login("alice", NEW).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn delete_account_anonymises_and_frees_the_names(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let a = app.register("alice").await;
    let token = a.token("access_token");
    let del = |pw: &'static str| {
        let app = &app;
        let token = token.clone();
        async move {
            app.call(
                Method::DELETE,
                "/v1/me",
                Some(json!({ "password": pw })),
                Some(&token),
                IP,
                &[],
            )
            .await
        }
    };
    del("not my password")
        .await
        .assert_problem(StatusCode::FORBIDDEN, "wrong_password");
    del(PASSWORD).await.assert(StatusCode::NO_CONTENT);
    app.get("/v1/me", &token)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": a.token("refresh_token") }),
        None,
    )
    .await
    .assert(StatusCode::UNAUTHORIZED);
    app.login("alice", PASSWORD)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.login(&email("alice"), PASSWORD)
        .await
        .assert(StatusCode::UNAUTHORIZED);

    let row: (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT username::text, email::text, password_hash FROM users")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert!(row.0.starts_with("~deleted_"), "{}", row.0);
    assert_eq!((row.1, row.2), (None, None));

    // Username and email can be registered again.
    app.register("alice").await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn wrong_password_checks_back_off(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        login_free_failures: 2,
        ..crate::test_support::relaxed()
    };
    let app = TestApp::with(pool, crate::test_support::config(limits, ""));
    let token = app.register("alice").await.token("access_token");
    for _ in 0..3 {
        app.call(
            Method::DELETE,
            "/v1/me",
            Some(json!({ "password": "guess guess guess" })),
            Some(&token),
            IP,
            &[],
        )
        .await
        .assert(StatusCode::FORBIDDEN);
    }
    app.call(
        Method::DELETE,
        "/v1/me",
        Some(json!({ "password": PASSWORD })),
        Some(&token),
        IP,
        &[],
    )
    .await
    .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn authenticated_calls_are_limited_per_user(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        user_per_min: 3,
        ..crate::test_support::relaxed()
    };
    let app = TestApp::with(pool, crate::test_support::config(limits, ""));
    let token = app.register("alice").await.token("access_token");
    for _ in 0..3 {
        app.get("/v1/me", &token).await.assert(StatusCode::OK);
    }
    app.get("/v1/me", &token)
        .await
        .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
}

/// The privacy policy promises this (D61).
#[sqlx::test(migrator = "MIGRATOR")]
async fn action_history_is_deleted_after_a_year(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let day = 86_400;
    app.register("alice").await;
    app.advance(day);
    app.register("bob").await;
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_log")
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    assert_eq!(count().await, 2);
    let purge = || async {
        db::housekeeping::run(&app.pool, app.clock.now())
            .await
            .unwrap()
            .unwrap()
            .audit_log
    };
    // Alice's entry is exactly a year old: still kept.
    app.advance((db::housekeeping::AUDIT_RETENTION_DAYS - 1) * day);
    assert_eq!(purge().await, 0);
    app.advance(1);
    assert_eq!(purge().await, 1, "only alice's entry");
    assert_eq!(count().await, 1);
    app.advance(day);
    assert_eq!(purge().await, 1, "bob's follows a day later");
    assert_eq!(count().await, 0);
}
