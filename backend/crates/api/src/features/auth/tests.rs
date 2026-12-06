//! SECURITY §2 integration tests: registration, login, rotation and reuse, logout, codes,
//! throttling.

use axum::http::{Method, StatusCode, header};
use db::email_codes::Purpose;
use serde_json::json;

use crate::test_support::{IP, PASSWORD, TestApp, config, email, relaxed};

const MIGRATOR: &sqlx::migrate::Migrator = &db::MIGRATOR;

// ---------- register ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn register_returns_tokens_and_sends_a_code(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app.register("alice").await;
    assert_eq!(r.body["token_type"], "Bearer");
    let me = app.get("/v1/me", &r.token("access_token")).await;
    me.assert(StatusCode::OK);
    assert_eq!(me.body["username"], "alice");
    assert_eq!(me.body["email_verified"], false);
    let code = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    assert_eq!(code.len(), 6);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn register_rejects_duplicates_case_insensitively(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("alice").await;
    app.post(
        "/v1/auth/register",
        json!({ "username": "ALICE", "email": "other@example.com", "password": PASSWORD }),
        None,
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "username_taken");
    app.post(
        "/v1/auth/register",
        json!({ "username": "bob", "email": "Alice@Example.com", "password": PASSWORD }),
        None,
    )
    .await
    .assert_problem(StatusCode::CONFLICT, "email_taken");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn register_validates_input(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let cases = [
        ("ab", "a@example.com", PASSWORD, "invalid_username"),
        ("a@b", "a@example.com", PASSWORD, "invalid_username"),
        ("admin", "a@example.com", PASSWORD, "reserved_username"),
        ("carol", "not-an-email", PASSWORD, "invalid_email"),
        ("carol", "c@example.com", "short", "weak_password"),
        ("carol", "c@example.com", "password123", "weak_password"),
    ];
    for (username, email, password, code) in cases {
        app.post(
            "/v1/auth/register",
            json!({ "username": username, "email": email, "password": password }),
            None,
        )
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, code);
    }
    // Malformed bodies are problems too.
    app.post("/v1/auth/register", json!({ "username": "x" }), None)
        .await
        .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "invalid_body");
}

// ---------- login ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn login_with_email_or_username(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("alice").await;
    app.login("alice", PASSWORD).await.assert(StatusCode::OK);
    app.login("ALICE", PASSWORD).await.assert(StatusCode::OK);
    app.login("Alice@Example.com", PASSWORD)
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn wrong_password_and_unknown_user_look_the_same(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("alice").await;
    let wrong = app.login("alice", "wrong password!!").await;
    let unknown = app.login("nobody", PASSWORD).await;
    let unknown_email = app.login("nobody@example.com", PASSWORD).await;
    for r in [&wrong, &unknown, &unknown_email] {
        r.assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
        assert_eq!(r.body["title"], wrong.body["title"]);
        assert!(r.body.get("detail").is_none());
    }
}

// ---------- refresh rotation and reuse ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn refresh_rotates_the_pair(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let first = app.register("alice").await;
    let second = app
        .post(
            "/v1/auth/refresh",
            json!({ "refresh_token": first.token("refresh_token") }),
            None,
        )
        .await;
    second.assert(StatusCode::OK);
    assert_ne!(second.token("access_token"), first.token("access_token"));
    // The old access token died with the rotation; the new one works.
    app.get("/v1/me", &first.token("access_token"))
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
    app.get("/v1/me", &second.token("access_token"))
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reusing_a_rotated_refresh_token_revokes_the_family(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let first = app.register("alice").await;
    let other_device = app.login("alice", PASSWORD).await;
    let second = app
        .post(
            "/v1/auth/refresh",
            json!({ "refresh_token": first.token("refresh_token") }),
            None,
        )
        .await;
    second.assert(StatusCode::OK);
    // An attacker replays the stolen, already-rotated token.
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": first.token("refresh_token") }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNAUTHORIZED, "refresh_reused");
    // The whole family is dead: the legitimate new pair too.
    app.get("/v1/me", &second.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": second.token("refresh_token") }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNAUTHORIZED, "refresh_invalid");
    // Other families (other logins) survive.
    app.get("/v1/me", &other_device.token("access_token"))
        .await
        .assert(StatusCode::OK);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'session.refresh_reused'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn parallel_refreshes_of_one_token_yield_one_pair(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let refresh = app.register("alice").await.token("refresh_token");
    let body = json!({ "refresh_token": refresh });
    let (a, b) = tokio::join!(
        app.post("/v1/auth/refresh", body.clone(), None),
        app.post("/v1/auth/refresh", body, None)
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::UNAUTHORIZED]);
    let loser = if a.status == StatusCode::OK { &b } else { &a };
    assert_eq!(loser.code(), "refresh_reused");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn expired_and_unknown_tokens_are_rejected(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app.register("alice").await;
    app.advance(auth::token::ACCESS_TTL_SECS);
    app.get("/v1/me", &r.token("access_token"))
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
    app.advance(auth::token::REFRESH_TTL_SECS);
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": r.token("refresh_token") }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNAUTHORIZED, "refresh_invalid");
    app.post("/v1/auth/refresh", json!({ "refresh_token": "nope" }), None)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "refresh_invalid");
    app.get("/v1/me", "nope")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    let fresh = app.login("alice", PASSWORD).await.token("access_token");
    let lower = format!("bearer {fresh}");
    app.call(
        Method::GET,
        "/v1/me",
        None,
        None,
        IP,
        &[("authorization", &lower)],
    )
    .await
    .assert(StatusCode::OK);
    let no_header = app.call(Method::GET, "/v1/me", None, None, IP, &[]).await;
    no_header.assert_problem(StatusCode::UNAUTHORIZED, "unauthorized");
}

// ---------- logout ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn logout_revokes_only_the_current_session(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let a = app.register("alice").await;
    let b = app.login("alice", PASSWORD).await;
    app.post_empty("/v1/auth/logout", &a.token("access_token"))
        .await
        .assert(StatusCode::NO_CONTENT);
    app.get("/v1/me", &a.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": a.token("refresh_token") }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNAUTHORIZED, "refresh_invalid");
    app.get("/v1/me", &b.token("access_token"))
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn logout_all_revokes_every_session(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let a = app.register("alice").await;
    let b = app.login("alice", PASSWORD).await;
    let bob = app.register("bob").await;
    app.post_empty("/v1/auth/logout-all", &a.token("access_token"))
        .await
        .assert(StatusCode::NO_CONTENT);
    app.get("/v1/me", &a.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.get("/v1/me", &b.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.post(
        "/v1/auth/refresh",
        json!({ "refresh_token": b.token("refresh_token") }),
        None,
    )
    .await
    .assert(StatusCode::UNAUTHORIZED);
    app.get("/v1/me", &bob.token("access_token"))
        .await
        .assert(StatusCode::OK);
}

// ---------- email verification codes ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn verify_email_with_the_code_once(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app.register("alice").await;
    let token = r.token("access_token");
    let code = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": code }),
        Some(&token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(app.get("/v1/me", &token).await.body["email_verified"], true);
    // Idempotent once verified; resend is refused.
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": "000000" }),
        Some(&token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    app.post_empty("/v1/auth/verify-email/resend", &token)
        .await
        .assert_problem(StatusCode::CONFLICT, "already_verified");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn codes_die_after_five_wrong_attempts(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let code = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..auth::code::MAX_ATTEMPTS {
        app.post(
            "/v1/auth/verify-email",
            json!({ "code": wrong }),
            Some(&token),
        )
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    }
    // The right code no longer works.
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": code }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    // A fresh code does (after the resend interval).
    app.advance(auth::code::RESEND_INTERVAL_SECS);
    app.post_empty("/v1/auth/verify-email/resend", &token)
        .await
        .assert(StatusCode::ACCEPTED);
    let fresh = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": fresh }),
        Some(&token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn codes_expire_and_only_the_newest_works(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let first = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    app.advance(auth::code::CODE_TTL_SECS);
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": first }),
        Some(&token),
    )
    .await
    .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    // The access token expired with the code; refresh first.
    let r = app.login("alice", PASSWORD).await;
    let token = r.token("access_token");
    app.post_empty("/v1/auth/verify-email/resend", &token)
        .await
        .assert(StatusCode::ACCEPTED);
    let second = app
        .mailer
        .last_code(&email("alice"), Purpose::VerifyEmail)
        .unwrap();
    if first != second {
        app.post(
            "/v1/auth/verify-email",
            json!({ "code": first }),
            Some(&token),
        )
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    }
    app.post(
        "/v1/auth/verify-email",
        json!({ "code": second }),
        Some(&token),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn resend_is_rate_limited(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let token = app.register("alice").await.token("access_token");
    let r = app.post_empty("/v1/auth/verify-email/resend", &token).await;
    r.assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert!(r.headers.get(header::RETRY_AFTER).is_some());
    // Register sent #1; four more fit in the hour, one per minute.
    for _ in 0..4 {
        app.advance(auth::code::RESEND_INTERVAL_SECS);
        app.post_empty("/v1/auth/verify-email/resend", &token)
            .await
            .assert(StatusCode::ACCEPTED);
    }
    app.advance(auth::code::RESEND_INTERVAL_SECS);
    app.post_empty("/v1/auth/verify-email/resend", &token)
        .await
        .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert_eq!(app.mailer.sent().len(), 5);
}

// ---------- password reset ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn forgot_password_never_reveals_accounts(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("alice").await;
    let known = app
        .post(
            "/v1/auth/password/forgot",
            json!({ "email": email("alice") }),
            None,
        )
        .await;
    let unknown = app
        .post(
            "/v1/auth/password/forgot",
            json!({ "email": "ghost@example.com" }),
            None,
        )
        .await;
    // Too soon for another code: still 202, silently not sent.
    let throttled = app
        .post(
            "/v1/auth/password/forgot",
            json!({ "email": email("alice") }),
            None,
        )
        .await;
    for r in [&known, &unknown, &throttled] {
        r.assert(StatusCode::ACCEPTED);
        assert_eq!(r.body, known.body);
    }
    let resets: Vec<_> = app
        .mailer
        .sent()
        .into_iter()
        .filter(|m| m.purpose == Purpose::PasswordReset)
        .collect();
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].to, email("alice"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reset_password_revokes_sessions_and_verifies_email(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let session = app.register("alice").await;
    app.post(
        "/v1/auth/password/forgot",
        json!({ "email": email("alice") }),
        None,
    )
    .await
    .assert(StatusCode::ACCEPTED);
    let code = app
        .mailer
        .last_code(&email("alice"), Purpose::PasswordReset)
        .unwrap();
    let new_password = "a brand new passphrase";
    let reset = json!({ "email": email("alice"), "code": code, "new_password": new_password });
    // Weak password is refused before the code is spent.
    app.post(
        "/v1/auth/password/reset",
        json!({ "email": email("alice"), "code": code, "new_password": "short" }),
        None,
    )
    .await
    .assert_problem(StatusCode::UNPROCESSABLE_ENTITY, "weak_password");
    app.post("/v1/auth/password/reset", reset.clone(), None)
        .await
        .assert(StatusCode::NO_CONTENT);
    // Single use.
    app.post("/v1/auth/password/reset", reset, None)
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    app.get("/v1/me", &session.token("access_token"))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.login("alice", PASSWORD)
        .await
        .assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
    let r = app.login("alice", new_password).await;
    r.assert(StatusCode::OK);
    assert_eq!(
        app.get("/v1/me", &r.token("access_token")).await.body["email_verified"],
        true
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reset_with_a_wrong_or_foreign_code_fails(pool: db::PgPool) {
    let app = TestApp::new(pool);
    app.register("alice").await;
    app.register("bob").await;
    app.post(
        "/v1/auth/password/forgot",
        json!({ "email": email("bob") }),
        None,
    )
    .await
    .assert(StatusCode::ACCEPTED);
    let bobs = app
        .mailer
        .last_code(&email("bob"), Purpose::PasswordReset)
        .unwrap();
    for (who, code) in [
        ("alice", bobs.as_str()),
        ("ghost", bobs.as_str()),
        ("bob", "12345x"),
    ] {
        app.post(
            "/v1/auth/password/reset",
            json!({ "email": email(who), "code": code, "new_password": "a brand new passphrase" }),
            None,
        )
        .await
        .assert_problem(StatusCode::BAD_REQUEST, "invalid_code");
    }
}

// ---------- throttling ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn auth_endpoints_are_limited_per_ip(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        auth_per_ip_per_min: 10,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, ""));
    for _ in 0..10 {
        app.login("nobody", PASSWORD)
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    let r = app.login("nobody", PASSWORD).await;
    r.assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    let retry: u64 = r.headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=60).contains(&retry));
    // Another IP is unaffected; the window resets.
    let other = app
        .call(
            Method::POST,
            "/v1/auth/login",
            Some(json!({ "identifier": "nobody", "password": PASSWORD })),
            None,
            "198.51.100.1",
            &[],
        )
        .await;
    other.assert(StatusCode::UNAUTHORIZED);
    app.advance(60);
    app.login("nobody", PASSWORD)
        .await
        .assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn forwarded_for_is_only_trusted_from_proxies(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        auth_per_ip_per_min: 1,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, "10.0.0.1"));
    let via = |peer: &'static str, xff: &'static str| {
        let app = &app;
        async move {
            app.call(
                Method::POST,
                "/v1/auth/login",
                Some(json!({ "identifier": "nobody", "password": PASSWORD })),
                None,
                peer,
                &[("x-forwarded-for", xff)],
            )
            .await
            .status
        }
    };
    // Through the proxy, each forwarded client has its own bucket.
    assert_eq!(via("10.0.0.1", "1.1.1.1").await, StatusCode::UNAUTHORIZED);
    assert_eq!(via("10.0.0.1", "2.2.2.2").await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        via("10.0.0.1", "1.1.1.1").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A direct client can't dodge its limit by forging the header.
    assert_eq!(via("3.3.3.3", "4.4.4.4").await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        via("3.3.3.3", "5.5.5.5").await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn login_backs_off_per_identifier(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        login_free_failures: 3,
        login_backoff_base_secs: 2,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, ""));
    app.register("alice").await;
    for _ in 0..4 {
        app.login("alice", "wrong password!!")
            .await
            .assert_problem(StatusCode::UNAUTHORIZED, "invalid_credentials");
    }
    // Locked even with the right password (usernames are keyed case-insensitively).
    let r = app.login("Alice", PASSWORD).await;
    r.assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert_eq!(r.headers[header::RETRY_AFTER], "2");
    // The owner on another IP isn't locked out by someone else's guesses.
    app.call(
        Method::POST,
        "/v1/auth/login",
        Some(json!({ "identifier": "alice", "password": PASSWORD })),
        None,
        "198.51.100.9",
        &[],
    )
    .await
    .assert(StatusCode::OK);
    app.advance(2);
    app.login("alice", PASSWORD).await.assert(StatusCode::OK);
    // Success clears the failures.
    app.login("alice", "wrong password!!")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    app.login("alice", PASSWORD).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn login_is_limited_per_identifier(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        login_per_identifier_per_min: 5,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, ""));
    app.register("alice").await;
    for i in 0..5 {
        let ip = format!("198.51.100.{i}");
        let r = app
            .call(
                Method::POST,
                "/v1/auth/login",
                Some(json!({ "identifier": "alice", "password": PASSWORD })),
                None,
                &ip,
                &[],
            )
            .await;
        r.assert(StatusCode::OK);
    }
    app.login("alice", PASSWORD)
        .await
        .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn signups_are_limited_globally(pool: db::PgPool) {
    let limits = crate::core::config::Limits {
        signups_per_hour: 2,
        ..relaxed()
    };
    let app = TestApp::with(pool, config(limits, ""));
    app.register("alice").await;
    // Failed attempts don't use up the budget.
    for _ in 0..3 {
        app.post(
            "/v1/auth/register",
            json!({ "username": "alice", "email": email("x"), "password": PASSWORD }),
            None,
        )
        .await
        .assert_problem(StatusCode::CONFLICT, "username_taken");
    }
    app.register("bob").await;
    app.post(
        "/v1/auth/register",
        json!({ "username": "carol", "email": email("carol"), "password": PASSWORD }),
        None,
    )
    .await
    .assert_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
}

// ---------- errors ----------

#[sqlx::test(migrator = "MIGRATOR")]
async fn problems_carry_the_request_id(pool: db::PgPool) {
    let app = TestApp::new(pool);
    let r = app
        .call(
            Method::GET,
            "/v1/nope",
            None,
            None,
            IP,
            &[("x-request-id", "client-chosen")],
        )
        .await;
    r.assert_problem(StatusCode::NOT_FOUND, "not_found");
    let id = r.body["request_id"].as_str().unwrap();
    assert_ne!(id, "client-chosen", "request ids are server-generated");
    assert_eq!(r.headers["x-request-id"], id);
    assert_eq!(r.body["type"], "/problems/not_found");
    assert_eq!(r.body["status"], 404);

    let r = app
        .call(Method::GET, "/v1/auth/login", None, None, IP, &[])
        .await;
    r.assert_problem(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");

    let big = "x".repeat(crate::app::BODY_LIMIT + 1);
    let r = app
        .post(
            "/v1/auth/login",
            json!({ "identifier": big, "password": "x" }),
            None,
        )
        .await;
    r.assert_problem(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large");
}
